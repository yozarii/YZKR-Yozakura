//! Checking what is installed against what is really out there. `brew outdated` only knows what Homebrew recorded and
//! nothing about apps outside it, so every app is read from disk and asked where its releases are: the App Store when
//! it carries a store receipt, the update feed it declares (Sparkle or electron-updater), or the cask that describes
//! it, with the vendor's newest GitHub release where the cask points there. App Store apps listed by `mas` are looked
//! up in the store too, and Rust toolchains through `rustup check`.

use super::adopt::{cask_for, info};
use super::rows::{Row, app_folders};
use super::saved::Update;
use super::{Ctx, KResult};
use crate::backend::app;
use crate::manifest::Manifest;
use crate::runner::{Runner, argv};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const NOT_IN_BREW_YET: &str = "Homebrew does not have it yet";
const UPDATES_ITSELF: &str = "updates itself when opened";
const NOT_BY_KAIKA: &str = "kaika cannot install this one yet";
const APP_STORE: &str = "update it in the App Store";
const RUSTUP: &str = "`rustup update` installs it";

/// What Homebrew knows about one cask.
struct Cask {
    version: String,
    url: String,
    auto_updates: bool,
    /// File names of the apps it installs; empty for a cask that runs an installer package.
    apps: Vec<String>,
}

fn casks(ctx: &Ctx, tokens: &[String]) -> BTreeMap<String, Cask> {
    if tokens.is_empty() || !ctx.r.exists("brew") {
        return BTreeMap::new();
    }
    let mut a = argv(&["brew", "info", "--cask", "--json=v2"]);
    a.extend(tokens.iter().cloned());
    let out = ctx.r.run(&a).map(|o| o.stdout).unwrap_or_default();
    let v: Value = serde_json::from_str(&out).unwrap_or_default();
    v["casks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let text = |k: &str| c[k].as_str().unwrap_or_default().to_string();
            Some((
                c["token"].as_str()?.to_string(),
                Cask {
                    // A cask version may carry a build or a hash after a comma.
                    version: text("version").split(',').next().unwrap_or_default().into(),
                    url: text("url"),
                    auto_updates: c["auto_updates"] == true,
                    apps: c["artifacts"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x["app"].as_array())
                        .flatten()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect(),
                },
            ))
        })
        .collect()
}

/// The numbers of a version, in order: `1.25.1b` is 1, 25, 1.
fn numbers(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .map(|p| p.parse().unwrap_or(u64::MAX))
        .collect()
}

/// Is `a` a later version than `b`? Missing parts count as zero, so 1.4 is 1.4.0.
fn newer(a: &str, b: &str) -> bool {
    let (mut a, mut b) = (numbers(a), numbers(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

/// The version of an app on disk: what it calls itself, or its build number where that only adds detail
/// (134.0 built as 134.0.1).
fn on_disk(r: &dyn Runner, path: &str) -> String {
    let short = info(r, path, "CFBundleShortVersionString");
    let build = info(r, path, "CFBundleVersion");
    if !short.is_empty() && build.starts_with(&format!("{short}.")) {
        build
    } else {
        short
    }
}

fn get_text(r: &dyn Runner, url: &str) -> String {
    r.run(&argv(&["curl", "-sSfL", "--max-time", "10", url]))
        .ok()
        .filter(|o| o.code == 0)
        .map(|o| o.stdout)
        .unwrap_or_default()
}

fn get_json(r: &dyn Runner, url: &str) -> Value {
    serde_json::from_str(&get_text(r, url)).unwrap_or_default()
}

fn github_release(r: &dyn Runner, owner: &str, repo: &str) -> Option<String> {
    let v = get_json(
        r,
        &format!("https://api.github.com/repos/{owner}/{repo}/releases/latest"),
    );
    Some(v["tag_name"].as_str()?.trim_start_matches('v').to_string())
}

/// The newest release of the GitHub project a download address points into.
fn vendor_release(r: &dyn Runner, url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://github.com/")?;
    let mut parts = rest.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    if parts.next()? != "releases" {
        return None;
    }
    github_release(r, owner, repo)
}

/// The latest version for an app a cask describes: the vendor's, where that is ahead of Homebrew.
fn latest(r: &dyn Runner, cask: &Cask) -> String {
    match vendor_release(r, &cask.url) {
        Some(v) if newer(&v, &cask.version) => v,
        _ => cask.version.clone(),
    }
}

/// Every application bundle in the folders kaika looks at.
fn bundles(ctx: &Ctx) -> Vec<PathBuf> {
    app_folders(ctx)
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten())
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "app"))
        .collect()
}

fn bundle_id(r: &dyn Runner, path: &Path) -> String {
    info(r, &path.to_string_lossy(), "CFBundleIdentifier")
}

/// Is `id` a helper of another installed app? Shortcuts and web apps are named under their owner's bundle id
/// (`com.example.drive.shortcuts.docs` beside `com.example.drive`), and have no releases of their own.
pub(super) fn part_of_app(ctx: &Ctx, id: &str) -> bool {
    // A plain app id has up to three parts; only longer ones can sit under another.
    if id.split('.').count() <= 3 {
        return false;
    }
    bundles(ctx).iter().any(|p| {
        let owner = bundle_id(ctx.r, p);
        !owner.is_empty() && id.starts_with(&format!("{owner}."))
    })
}

/// What an app says itself about where its releases are.
enum Declared {
    Nothing,
    /// It names a source, which did not answer.
    Silent,
    /// The version installed and the latest one, numbered the way that source numbers them.
    Found {
        current: String,
        latest: String,
        store: bool,
    },
}

fn found(current: String, latest: Option<String>, store: bool) -> Declared {
    match latest {
        // It comes from outside and goes to the terminal.
        Some(latest) => Declared::Found {
            current,
            latest: latest.chars().filter(|c| !c.is_control()).collect(),
            store,
        },
        None => Declared::Silent,
    }
}

fn country(r: &dyn Runner) -> String {
    // The store differs by country: `de_AT` shops in `at`.
    let locale = r
        .run(&argv(&["defaults", "read", "-g", "AppleLocale"]))
        .map(|o| o.stdout)
        .unwrap_or_default();
    locale
        .trim()
        .split(['_', '-'])
        .nth(1)
        .map(|c| c.chars().take(2).collect::<String>().to_lowercase())
        .filter(|c| c.len() == 2)
        .unwrap_or_else(|| "us".into())
}

fn store_version(r: &dyn Runner, key: &str, value: &str) -> Option<String> {
    let v = get_json(
        r,
        &format!(
            "https://itunes.apple.com/lookup?{key}={value}&country={}&entity=macSoftware",
            country(r)
        ),
    );
    v["results"][0]["version"].as_str().map(String::from)
}

/// The value of `name` in an appcast item, written as an element or as an attribute.
fn tagged(item: &str, name: &str) -> Option<String> {
    let between = |open: &str, close: char| {
        let rest = &item[item.find(open)? + open.len()..];
        Some(rest[..rest.find(close)?].trim().to_string())
    };
    between(&format!("<{name}>"), '<').or_else(|| between(&format!("{name}=\""), '"'))
}

/// The newest release of a Sparkle feed outside its test channels, by version name or else by build number.
fn from_appcast(r: &dyn Runner, path: &str, feed: &str) -> Declared {
    let xml = get_text(r, feed);
    let items: Vec<&str> = xml
        .split("<item")
        .skip(1)
        .filter(|i| !i.contains("sparkle:channel"))
        .collect();
    let best = |name: &str| {
        items
            .iter()
            .filter_map(|i| tagged(i, name))
            .reduce(|a, b| if newer(&b, &a) { b } else { a })
    };
    match best("sparkle:shortVersionString") {
        Some(v) => found(on_disk(r, path), Some(v), false),
        None => found(
            info(r, path, "CFBundleVersion"),
            best("sparkle:version"),
            false,
        ),
    }
}

/// electron-updater leaves `app-update.yml` in the app: a download folder, or a GitHub project.
fn from_electron(r: &dyn Runner, path: &str, yml: &str) -> Declared {
    let field = |text: &str, name: &str| {
        text.lines().find_map(|l| {
            l.strip_prefix(name)?
                .strip_prefix(':')
                .map(|v| v.trim().trim_matches(['\'', '"']).to_string())
        })
    };
    let latest = match field(yml, "provider").as_deref() {
        Some("generic") => field(yml, "url")
            .filter(|url| url.starts_with("https://"))
            .and_then(|url| {
                let channel = field(yml, "channel").unwrap_or_else(|| "latest".into());
                let url = url.trim_end_matches('/');
                // Apple silicon builds are announced beside the Intel ones, or in the only file there is.
                let arm = cfg!(target_arch = "aarch64").then(|| format!("{channel}-arm64-mac.yml"));
                arm.into_iter()
                    .chain([format!("{channel}-mac.yml")])
                    .find_map(|f| field(&get_text(r, &format!("{url}/{f}")), "version"))
            }),
        Some("github") => field(yml, "owner")
            .zip(field(yml, "repo"))
            .and_then(|(owner, repo)| github_release(r, &owner, &repo)),
        _ => return Declared::Nothing,
    };
    found(on_disk(r, path), latest, false)
}

fn declared(r: &dyn Runner, path: &Path, id: &str) -> Declared {
    let text = path.to_string_lossy();
    if path.join("Contents/_MASReceipt").exists() {
        return found(on_disk(r, &text), store_version(r, "bundleId", id), true);
    }
    let feed = info(r, &text, "SUFeedURL");
    if feed.starts_with("https://") {
        return from_appcast(r, &text, &feed);
    }
    match std::fs::read_to_string(path.join("Contents/Resources/app-update.yml")) {
        Ok(yml) => from_electron(r, &text, &yml),
        Err(_) => Declared::Nothing,
    }
}

fn updates_itself(r: &dyn Runner, path: &Path) -> bool {
    let frameworks = path.join("Contents/Frameworks");
    frameworks.join("Sparkle.framework").exists()
        || frameworks.join("Squirrel.framework").exists()
        || path.join("Contents/Resources/app-update.yml").exists()
        || !info(r, &path.to_string_lossy(), "SUFeedURL").is_empty()
        || !info(r, &path.to_string_lossy(), "KSUpdateURL").is_empty()
}

/// One installed application to be checked.
struct App {
    package: String,
    name: String,
    path: PathBuf,
    recorded: String,
    token: Option<String>,
    /// Installed by Homebrew, so `upgrade` can move it as far as the cask goes.
    brewed: bool,
    /// A recipe or feed of kaika's own already asks for it.
    has_recipe: bool,
}

/// What asking about one app came to.
#[derive(Default)]
struct Checked {
    update: Option<Update>,
    /// Some source of versions answered.
    answered: bool,
    silent: bool,
}

fn check(r: &dyn Runner, app: &App, cask: Option<&Cask>) -> Checked {
    let id = bundle_id(r, &app.path);
    let said = declared(r, &app.path, &id);
    let mut result = Checked::default();
    let (current, latest, store) = match (said, cask.filter(|c| c.version != "latest")) {
        (
            Declared::Found {
                current,
                latest,
                store,
            },
            _,
        ) => (current, latest, store),
        (_, Some(c)) => (on_disk(r, &app.path.to_string_lossy()), latest(r, c), false),
        (said, None) => {
            result.silent = matches!(said, Declared::Silent);
            return result;
        }
    };
    result.answered = true;
    if current.is_empty() || !newer(&latest, &current) {
        return result;
    }
    let note = if store {
        APP_STORE
    } else if app.brewed {
        if cask.is_some_and(|c| newer(&latest, &c.version)) {
            NOT_IN_BREW_YET
        } else {
            ""
        }
    } else if cask.is_some_and(|c| c.auto_updates) || updates_itself(r, &app.path) {
        UPDATES_ITSELF
    } else {
        NOT_BY_KAIKA
    };
    result.update = Some(Update {
        package: app.package.clone(),
        current,
        latest,
        recorded: app.recorded.clone(),
        note: note.into(),
    });
    result
}

/// The cask that describes an app installed without Homebrew, if one does.
fn cask_of(ctx: &Ctx, path: &Path, source: &str) -> Option<String> {
    if let Some(token) = ["cask:", "kept:"]
        .iter()
        .find_map(|p| source.strip_prefix(p))
    {
        return Some(token.into());
    }
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    cask_for(ctx, &stem, &bundle_id(ctx.r, path))
}

/// Apps that are not Homebrew's: vendor downloads kaika recorded, and ones nobody recorded yet.
fn outside_brew(ctx: &Ctx, rows: &[Row]) -> KResult<Vec<App>> {
    let m = Manifest::load(&ctx.dirs)?;
    let recorded = m
        .packages
        .iter()
        .filter(|e| e.source == "direct" && e.path.ends_with(".app"))
        .map(|e| {
            (
                format!("direct:{}", e.name),
                e.name.clone(),
                PathBuf::from(&e.path),
                e.version.clone(),
                e.update_source.clone(),
            )
        });
    let unknown = rows.iter().filter(|r| r.source == "app").map(|r| {
        (
            format!("app:{}", r.name),
            r.name.clone(),
            PathBuf::from(&r.reference),
            r.version.clone(),
            String::new(),
        )
    });
    Ok(recorded
        .chain(unknown)
        .filter(|(_, _, path, _, _)| path.exists())
        .filter(|(_, _, path, _, _)| {
            let id = bundle_id(ctx.r, path);
            // Apple's own come with macOS.
            !id.starts_with("com.apple.") && !id.contains("url-handler") && !part_of_app(ctx, &id)
        })
        .map(|(package, name, path, recorded, source)| App {
            token: cask_of(ctx, &path, &source),
            has_recipe: ["recipe:", "appcast:"]
                .iter()
                .any(|p| source.starts_with(p)),
            brewed: false,
            package,
            name,
            path,
            recorded,
        })
        .collect())
}

/// Correct and complete what the package managers said (`updates`, `warnings`) from what is on disk and online.
pub(super) fn apps(
    ctx: &Ctx,
    rows: &[Row],
    updates: &mut Vec<Update>,
    warnings: &mut Vec<String>,
) -> KResult {
    let mut apps = outside_brew(ctx, rows)?;
    let mut tokens: Vec<String> = rows
        .iter()
        .filter(|r| r.source == "cask")
        .map(|r| r.name.clone())
        .chain(apps.iter().filter_map(|a| a.token.clone()))
        .collect();
    tokens.sort();
    tokens.dedup();
    let known = casks(ctx, &tokens);

    let installed = bundles(ctx);
    let file = |p: &Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string()
    };
    for row in rows.iter().filter(|r| r.source == "cask") {
        let Some(cask) = known.get(&row.name) else {
            continue;
        };
        let package = format!("cask:{}", row.name);
        // An installer package names no app; the app is usually called like the cask.
        let path = installed.iter().find(|p| {
            let f = file(p);
            if cask.apps.is_empty() {
                app::norm(f.trim_end_matches(".app")) == app::norm(&row.name)
            } else {
                cask.apps.contains(&f)
            }
        });
        match path {
            Some(path) => apps.push(App {
                package,
                name: row.name.clone(),
                path: path.clone(),
                recorded: row.version.clone(),
                token: Some(row.name.clone()),
                brewed: true,
                has_recipe: false,
            }),
            None if !cask.apps.is_empty() => {
                updates.retain(|u| u.package != package);
                warnings.push(format!(
                    "{0}: Homebrew has it recorded, but {1} is gone (`kaika uninstall {0}` clears that)",
                    row.name, cask.apps[0]
                ));
            }
            // Without an app to read, Homebrew's word stands.
            None => {}
        }
    }

    // Each app asks the network on its own, so they ask at the same time.
    let r = ctx.r;
    let results: Vec<Checked> = std::thread::scope(|s| {
        let asking: Vec<_> = apps
            .iter()
            .map(|a| {
                let cask = a.token.as_ref().and_then(|t| known.get(t));
                s.spawn(move || check(r, a, cask))
            })
            .collect();
        asking
            .into_iter()
            .map(|t| t.join().unwrap_or_default())
            .collect()
    });

    let mut unchecked = vec![];
    for (a, r) in apps.iter().zip(results) {
        if r.answered {
            warnings.retain(|w| !w.starts_with(&format!("{}: could not check", a.name)));
            if a.brewed {
                // What is on disk outranks what Homebrew recorded: apps update themselves.
                updates.retain(|u| u.package != a.package);
            }
            if let Some(u) = r.update
                && !updates.iter().any(|x| x.package == u.package)
            {
                updates.push(u);
            }
        } else if !a.brewed && !a.has_recipe {
            if r.silent {
                warnings.push(format!(
                    "{}: could not check for updates (its update feed did not answer)",
                    a.name
                ));
            } else {
                unchecked.push(a.name.clone());
            }
        }
    }
    if !unchecked.is_empty() {
        unchecked.sort();
        warnings.push(format!(
            "cannot be checked, no source of versions is known: {}",
            unchecked.join(", ")
        ));
    }
    Ok(())
}

/// App Store apps the store has a later version of than the one installed.
pub(super) fn app_store(ctx: &Ctx, rows: &[Row], updates: &mut Vec<Update>) {
    let store: Vec<&Row> = rows.iter().filter(|r| r.source == "mas").collect();
    if store.is_empty() {
        return;
    }
    for row in store {
        let package = format!("mas:{}", row.name);
        if updates.iter().any(|u| u.package == package) {
            continue;
        }
        let Some(latest) = store_version(ctx.r, "id", &row.reference) else {
            continue;
        };
        if newer(&latest, &row.version) {
            updates.push(Update {
                package,
                current: row.version.clone(),
                latest,
                recorded: row.version.clone(),
                note: APP_STORE.into(),
            });
        }
    }
}

/// Rust toolchains with a newer release.
pub(super) fn rust(ctx: &Ctx, updates: &mut Vec<Update>) {
    if !ctx.r.exists("rustup") {
        return;
    }
    // Exits non-zero when there is something to update, so only the text counts.
    let out = ctx
        .r
        .run(&argv(&["rustup", "check"]))
        .map(|o| o.stdout)
        .unwrap_or_default();
    for line in out.lines() {
        let Some((name, rest)) = line.split_once(" - ") else {
            continue;
        };
        let Some((from, to)) = rest
            .to_lowercase()
            .strip_prefix("update available")
            .and_then(|r| {
                let (from, to) = r.trim_start_matches([' ', ':']).split_once("->")?;
                let first = |s: &str| s.split_whitespace().next().map(String::from);
                Some((first(from)?, first(to)?))
            })
        else {
            continue;
        };
        updates.push(Update {
            package: format!("rustup:{name}"),
            current: from,
            latest: to,
            recorded: String::new(),
            note: RUSTUP.into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn versions_are_compared_number_by_number() {
        for (a, b) in [
            ("1.25.1b", "1.25b"),
            ("135.0.1", "134.0.1"),
            ("2.38.0", "2.34.0"),
            ("1.153.4.1690", "1.150.3.1601"),
            ("10.17.0", "10.16.0"),
            ("1.10", "1.9"),
        ] {
            assert!(newer(a, b), "{a} > {b}");
            assert!(!newer(b, a), "{b} > {a}");
        }
        for (a, b) in [
            ("1.4", "1.4.0"),
            ("4.4.1", "4.4.1"),
            ("latest", "1.0"),
            ("1.0", ""),
        ] {
            assert!(!newer(a, b), "{a} > {b}");
        }
    }
}
