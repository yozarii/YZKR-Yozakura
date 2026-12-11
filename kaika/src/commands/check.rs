//! Checking what is installed against what is really out there. `brew outdated` only knows what Homebrew recorded and
//! nothing about apps outside it, so every app is read from disk and asked where its releases are: the App Store when
//! it carries a store receipt, the update feed it declares (Sparkle or electron-updater), or the cask that describes
//! it, with the vendor's newest GitHub release where the cask points there. App Store apps listed by `mas` are looked
//! up in the store too, and Rust toolchains through `rustup check`.

use super::adopt::cask_for;
use super::rows::{Row, app_folders};
use super::saved::Update;
use super::{Ctx, KResult};
use crate::html;
use crate::manifest::Manifest;
use crate::net;
use crate::paths::InfoPlist;
use crate::recipe;
use crate::runner::{Runner, argv};
use crate::select::norm;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const NOT_IN_BREW_YET: &str = "Homebrew does not have it yet";
const UPDATES_ITSELF: &str = "updates itself when opened";
const NOT_BY_KAIKA: &str = "kaika cannot install this one yet";
const APP_STORE: &str = "update it in the App Store";

/// What Homebrew knows about one cask.
struct Cask {
    version: String,
    url: String,
    auto_updates: bool,
    /// File names of the apps it installs; empty for a cask that runs an installer package.
    apps: Vec<String>,
}

/// Extract installed `.app` bundle filenames from a Homebrew `--json=v2` cask object.
/// Handles both plain strings (`"Foo.app"`) and renamed pairs (`["Foo.app", { "target": "Bar.app" }]`).
pub(super) fn cask_app_names(cask: &Value) -> Vec<String> {
    let base = |s: &str| {
        Path::new(s)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(s)
            .to_string()
    };
    cask["artifacts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["app"].as_array())
        .flatten()
        .filter_map(|item| {
            if let Some(s) = item.as_str() {
                Some(base(s))
            } else if let Some(pair) = item.as_array() {
                pair.get(1)
                    .and_then(|opts| opts["target"].as_str())
                    .or_else(|| pair.first().and_then(|v| v.as_str()))
                    .map(base)
            } else {
                None
            }
        })
        .collect()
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
                    apps: cask_app_names(c),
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
fn on_disk(plist: &InfoPlist) -> String {
    let short = plist.get("CFBundleShortVersionString");
    let build = plist.get("CFBundleVersion");
    if !short.is_empty() && build.starts_with(&format!("{short}.")) {
        build.to_string()
    } else {
        short.to_string()
    }
}

fn get_text(r: &dyn Runner, url: &str) -> String {
    net::fetch_with_timeout(r, url, 10).unwrap_or_default()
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
pub(super) fn bundles(ctx: &Ctx) -> Vec<PathBuf> {
    app_folders(ctx)
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten())
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "app"))
        .collect()
}

/// Pre-read every installed `.app`'s `Info.plist` once, and collect all non-empty bundle IDs.
fn load_plists(ctx: &Ctx, apps: &[PathBuf]) -> (HashMap<PathBuf, InfoPlist>, HashSet<String>) {
    let mut plists = HashMap::with_capacity(apps.len());
    let mut ids = HashSet::with_capacity(apps.len());
    for p in apps {
        let info = InfoPlist::read(ctx.r, p);
        let id = info.get("CFBundleIdentifier");
        if !id.is_empty() {
            ids.insert(id.to_string());
        }
        plists.insert(p.clone(), info);
    }
    (plists, ids)
}

/// Pre-collect all `.app` bundle IDs once for $O(1)$ `part_of_app_in` checks.
pub(super) fn all_bundle_ids(ctx: &Ctx) -> HashSet<String> {
    let apps = bundles(ctx);
    load_plists(ctx, &apps).1
}

/// Is `id` a helper of another installed app? Shortcuts and web apps are named under their owner's bundle id
/// (`com.example.drive.shortcuts.docs` beside `com.example.drive`), and have no releases of their own.
pub(super) fn part_of_app_in(all_ids: &HashSet<String>, id: &str) -> bool {
    // A plain app id has up to three parts; only longer ones can sit under another.
    if id.split('.').count() <= 3 {
        return false;
    }
    // Check dot-separated prefixes of `id` in O(parts) instead of O(N_apps).
    let mut rest = id;
    while let Some((prefix, _)) = rest.rsplit_once('.') {
        if all_ids.contains(prefix) {
            return true;
        }
        rest = prefix;
    }
    false
}

/// True when an `.app` bundle belongs to macOS or another installed app (Apple apps, URL handlers,
/// or sub-app shortcuts) and therefore has no independent release lifecycle.
pub(super) fn is_system_or_subapp(all_ids: &HashSet<String>, id: &str) -> bool {
    id.starts_with("com.apple.") || id.contains("url-handler") || part_of_app_in(all_ids, id)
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
    // The store differs by country: `de_AT` shops in `at`, and macOS records a region override
    // when UI language != region as `en_US@rg=atzzzz`.
    let locale = r
        .run(&argv(&["defaults", "read", "-g", "AppleLocale"]))
        .map(|o| o.stdout)
        .unwrap_or_default();
    let trimmed = locale.trim();
    let two_alpha = |s: &str| {
        let code: String = s.chars().take(2).collect();
        (code.len() == 2 && code.bytes().all(|b| b.is_ascii_alphabetic()))
            .then(|| code.to_lowercase())
    };
    let (base, ext) = trimmed
        .split_once('@')
        .map_or((trimmed, ""), |(b, e)| (b, e));
    ext.split(';')
        .find_map(|kv| kv.strip_prefix("rg=").and_then(two_alpha))
        .or_else(|| base.split(['_', '-']).nth(1).and_then(two_alpha))
        .unwrap_or_else(|| "us".into())
}

/// Query the Mac App Store catalog via iTunes lookup.
/// Uses `entity=desktopSoftware` rather than `macSoftware`: Apple's `/lookup` ignores `macSoftware`
/// for Universal Purchase / Mac Catalyst apps and returns the iOS record instead.
fn store_lookup(r: &dyn Runner, key: &str, values: &[&str], cc: &str) -> Value {
    let encoded: String = values
        .iter()
        .map(|v| html::url_encode(v))
        .collect::<Vec<_>>()
        .join(",");
    get_json(
        r,
        &format!(
            "https://itunes.apple.com/lookup?{key}={encoded}&country={cc}&entity=desktopSoftware"
        ),
    )
}

fn store_version_cc(r: &dyn Runner, key: &str, value: &str, cc: &str) -> Option<String> {
    store_lookup(r, key, &[value], cc)["results"][0]["version"]
        .as_str()
        .map(String::from)
}

/// The newest release of a Sparkle feed outside its test channels, by version name or else by build number.
fn from_appcast(r: &dyn Runner, plist: &InfoPlist, feed: &str) -> Declared {
    let xml = get_text(r, feed);
    let items = recipe::parse_appcast_items(&xml);
    let best_short = items
        .iter()
        .filter_map(|i| i.short_version.as_deref())
        .reduce(|a, b| if newer(b, a) { b } else { a })
        .map(String::from);
    match best_short {
        Some(v) => found(on_disk(plist), Some(v), false),
        None => {
            let best_ver = items
                .iter()
                .filter_map(|i| i.version.as_deref())
                .reduce(|a, b| if newer(b, a) { b } else { a })
                .map(String::from);
            found(plist.get("CFBundleVersion").to_string(), best_ver, false)
        }
    }
}

/// Parsed `Contents/Resources/app-update.yml` from an electron-updater app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ElectronUpdate {
    GitHub { owner: String, repo: String },
    Generic { url: String, channel: String },
}

/// Read a single top-level `key: value` scalar from a simple YAML file like `app-update.yml` or `latest-mac.yml`.
pub(super) fn yaml_field(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        l.trim_start()
            .strip_prefix(name)?
            .strip_prefix(':')
            .map(|v| v.trim().trim_matches(['\'', '"']).to_string())
            .filter(|v| !v.is_empty())
    })
}

/// Parse an electron-updater `app-update.yml` payload.
pub(super) fn parse_electron_yml(yml: &str) -> Option<ElectronUpdate> {
    match yaml_field(yml, "provider").as_deref() {
        Some("github") => {
            let owner = yaml_field(yml, "owner")?;
            let repo = yaml_field(yml, "repo")?;
            let valid = |s: &str| {
                !s.is_empty()
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
            };
            (valid(&owner) && valid(&repo)).then_some(ElectronUpdate::GitHub { owner, repo })
        }
        Some("generic") => {
            let url = yaml_field(yml, "url").filter(|u| u.starts_with("https://"))?;
            let channel = yaml_field(yml, "channel").unwrap_or_else(|| "latest".into());
            Some(ElectronUpdate::Generic { url, channel })
        }
        _ => None,
    }
}

/// Read and parse `Contents/Resources/app-update.yml` inside an `.app` bundle, if present and supported.
pub(super) fn electron_update(app_path: &Path) -> Option<ElectronUpdate> {
    let yml = std::fs::read_to_string(app_path.join("Contents/Resources/app-update.yml")).ok()?;
    parse_electron_yml(&yml)
}

/// electron-updater leaves `app-update.yml` in the app: a download folder, or a GitHub project.
fn from_electron(r: &dyn Runner, plist: &InfoPlist, update: ElectronUpdate) -> Declared {
    let latest = match update {
        ElectronUpdate::Generic { url, channel } => {
            let url = url.trim_end_matches('/');
            // Apple silicon builds are announced beside the Intel ones, or in the only file there is.
            let arm = cfg!(target_arch = "aarch64").then(|| format!("{channel}-arm64-mac.yml"));
            arm.into_iter()
                .chain([format!("{channel}-mac.yml")])
                .find_map(|f| yaml_field(&get_text(r, &format!("{url}/{f}")), "version"))
        }
        ElectronUpdate::GitHub { owner, repo } => github_release(r, &owner, &repo),
    };
    found(on_disk(plist), latest, false)
}

fn declared(r: &dyn Runner, path: &Path, plist: &InfoPlist, cc: &str) -> Declared {
    let id = plist.get("CFBundleIdentifier");
    if path.join("Contents/_MASReceipt").exists() {
        return found(
            on_disk(plist),
            store_version_cc(r, "bundleId", id, cc),
            true,
        );
    }
    let feed = plist.get("SUFeedURL");
    if feed.starts_with("https://") {
        return from_appcast(r, plist, feed);
    }
    match electron_update(path) {
        Some(update) => from_electron(r, plist, update),
        None => Declared::Nothing,
    }
}

fn updates_itself(path: &Path, plist: &InfoPlist) -> bool {
    let frameworks = path.join("Contents/Frameworks");
    frameworks.join("Sparkle.framework").exists()
        || frameworks.join("Squirrel.framework").exists()
        || path.join("Contents/Resources/app-update.yml").exists()
        || !plist.get("SUFeedURL").is_empty()
        || !plist.get("KSUpdateURL").is_empty()
}

/// One installed application to be checked.
struct App {
    package: String,
    name: String,
    path: PathBuf,
    plist: InfoPlist,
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

fn check(r: &dyn Runner, app: &App, cask: Option<&Cask>, cc: &str) -> Checked {
    let said = declared(r, &app.path, &app.plist, cc);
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
        (_, Some(c)) => (on_disk(&app.plist), latest(r, c), false),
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
    } else if cask.is_some_and(|c| c.auto_updates) || updates_itself(&app.path, &app.plist) {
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
fn cask_of(ctx: &Ctx, path: &Path, plist: &InfoPlist, source: &str) -> Option<String> {
    if let Some(token) = ["cask:", "kept:"]
        .iter()
        .find_map(|p| source.strip_prefix(p))
    {
        return Some(token.into());
    }
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    cask_for(ctx, &stem, plist.get("CFBundleIdentifier"))
}

/// Apps that are not Homebrew's: vendor downloads kaika recorded, and ones nobody recorded yet.
fn outside_brew(
    ctx: &Ctx,
    rows: &[Row],
    plists: &HashMap<PathBuf, InfoPlist>,
    all_ids: &HashSet<String>,
) -> KResult<Vec<App>> {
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
        .filter_map(|(package, name, path, recorded, source)| {
            let plist = plists
                .get(&path)
                .cloned()
                .unwrap_or_else(|| InfoPlist::read(ctx.r, &path));
            let id = plist.get("CFBundleIdentifier");
            // Apple's own come with macOS; sub-apps and URL handlers belong to their host app.
            if is_system_or_subapp(all_ids, id) {
                return None;
            }
            let token = cask_of(ctx, &path, &plist, &source);
            let has_recipe = ["recipe:", "appcast:"]
                .iter()
                .any(|p| source.starts_with(p));
            Some(App {
                token,
                has_recipe,
                brewed: false,
                package,
                name,
                path,
                plist,
                recorded,
            })
        })
        .collect())
}

fn find_cask_bundle<'a>(
    installed: &'a [PathBuf],
    row_name: &str,
    cask: &Cask,
) -> Option<&'a PathBuf> {
    installed.iter().find(|p| {
        let f = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if cask.apps.is_empty() {
            norm(f.trim_end_matches(".app")) == norm(row_name)
        } else {
            cask.apps.iter().any(|a| a == f)
        }
    })
}

/// Fast local check for `upgrade --all`: find Homebrew casks whose installed `.app` on disk is older than the
/// version Homebrew has recorded (zero third-party network calls). Returns `(token, disk_version, cask_version)`.
pub(super) fn stale_casks(ctx: &Ctx, rows: &[Row]) -> Vec<(String, String, String)> {
    let cask_rows: Vec<&Row> = rows.iter().filter(|r| r.source == "cask").collect();
    if cask_rows.is_empty() || !ctx.r.exists("brew") {
        return vec![];
    }
    let mut tokens: Vec<String> = cask_rows.iter().map(|r| r.name.clone()).collect();
    tokens.sort();
    tokens.dedup();
    let known = casks(ctx, &tokens);
    let installed = bundles(ctx);
    let mut out = vec![];
    for row in cask_rows {
        let Some(cask) = known.get(&row.name) else {
            continue;
        };
        if cask.version == "latest" || cask.version.is_empty() {
            continue;
        }
        let Some(path) = find_cask_bundle(&installed, &row.name, cask) else {
            continue;
        };
        let plist = InfoPlist::read(ctx.r, path);
        let disk = on_disk(&plist);
        if !disk.is_empty() && newer(&cask.version, &disk) {
            out.push((row.name.clone(), disk, cask.version.clone()));
        }
    }
    out
}

/// Correct and complete what the package managers said (`updates`, `warnings`) from what is on disk and online.
pub(super) fn apps(
    ctx: &Ctx,
    rows: &[Row],
    updates: &mut Vec<Update>,
    warnings: &mut Vec<String>,
) -> KResult {
    let installed = bundles(ctx);
    let (plists, all_ids) = load_plists(ctx, &installed);
    let mut apps = outside_brew(ctx, rows, &plists, &all_ids)?;
    let mut tokens: Vec<String> = rows
        .iter()
        .filter(|r| r.source == "cask")
        .map(|r| r.name.clone())
        .chain(apps.iter().filter_map(|a| a.token.clone()))
        .collect();
    tokens.sort();
    tokens.dedup();
    let known = casks(ctx, &tokens);

    for row in rows.iter().filter(|r| r.source == "cask") {
        let Some(cask) = known.get(&row.name) else {
            continue;
        };
        let package = format!("cask:{}", row.name);
        match find_cask_bundle(&installed, &row.name, cask) {
            Some(path) => apps.push(App {
                package,
                name: row.name.clone(),
                plist: plists
                    .get(path)
                    .cloned()
                    .unwrap_or_else(|| InfoPlist::read(ctx.r, path)),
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

    let cc = if apps
        .iter()
        .any(|a| a.path.join("Contents/_MASReceipt").exists())
    {
        country(ctx.r)
    } else {
        "us".into()
    };

    // Bounded worker pool (up to 8 concurrent network checks).
    let r = ctx.r;
    let next = AtomicUsize::new(0);
    let workers = apps.len().min(8);
    let mut results: Vec<Option<Checked>> = (0..apps.len()).map(|_| None).collect();
    if workers > 0 {
        let indexed: Vec<(usize, Checked)> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    let apps = &apps;
                    let known = &known;
                    let next = &next;
                    let cc = cc.as_str();
                    s.spawn(move || {
                        let mut out = vec![];
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            if i >= apps.len() {
                                break;
                            }
                            let a = &apps[i];
                            let cask = a.token.as_ref().and_then(|t| known.get(t));
                            out.push((i, check(r, a, cask, cc)));
                        }
                        out
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_default())
                .collect()
        });
        for (i, c) in indexed {
            results[i] = Some(c);
        }
    }

    let mut unchecked = vec![];
    for (a, r) in apps
        .iter()
        .zip(results.into_iter().map(Option::unwrap_or_default))
    {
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

/// App Store apps the store has a later version of than the one installed (batched into one iTunes lookup).
pub(super) fn app_store(ctx: &Ctx, rows: &[Row], updates: &mut Vec<Update>) {
    let store: Vec<&Row> = rows
        .iter()
        .filter(|r| {
            r.source == "mas"
                && !updates
                    .iter()
                    .any(|u| u.package == format!("mas:{}", r.name))
        })
        .collect();
    if store.is_empty() {
        return;
    }
    let cc = country(ctx.r);
    let ids: Vec<&str> = store.iter().map(|r| r.reference.as_str()).collect();
    let v = store_lookup(ctx.r, "id", &ids, &cc);
    let results = v["results"].as_array();
    let mut by_id: HashMap<String, String> = HashMap::new();
    for item in results.into_iter().flatten() {
        let Some(ver) = item["version"].as_str() else {
            continue;
        };
        if let Some(tid) = item["trackId"].as_u64() {
            by_id.insert(tid.to_string(), ver.to_string());
        } else if let Some(tid) = item["trackId"].as_str() {
            by_id.insert(tid.to_string(), ver.to_string());
        } else if store.len() == 1 {
            by_id.insert(store[0].reference.clone(), ver.to_string());
        }
    }
    for row in store {
        let Some(latest) = by_id.get(&row.reference) else {
            continue;
        };
        if newer(latest, &row.version) {
            updates.push(Update {
                package: format!("mas:{}", row.name),
                current: row.version.clone(),
                latest: latest.clone(),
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
            note: String::new(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{newer, part_of_app_in};
    use std::collections::HashSet;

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

    #[test]
    fn part_of_app_lookup_is_exact_on_dot_boundaries() {
        let ids: HashSet<String> = ["x.drive".into(), "com.example.app".into()].into();
        assert!(part_of_app_in(&ids, "x.drive.shortcuts.sheets"));
        assert!(!part_of_app_in(&ids, "x.drive"));
        assert!(!part_of_app_in(&ids, "com.other.app.helper"));
    }

    #[test]
    fn electron_yml_parses_github_and_generic_and_rejects_plain_http() {
        assert_eq!(
            super::parse_electron_yml("provider: github\nowner: acme\nrepo: desktop\n"),
            Some(super::ElectronUpdate::GitHub {
                owner: "acme".into(),
                repo: "desktop".into(),
            })
        );
        assert_eq!(
            super::parse_electron_yml(
                "provider: generic\nurl: 'https://dl.acme.test/mac/'\nchannel: stable\n"
            ),
            Some(super::ElectronUpdate::Generic {
                url: "https://dl.acme.test/mac/".into(),
                channel: "stable".into(),
            })
        );
        assert_eq!(
            super::parse_electron_yml("provider: generic\nurl: http://insecure.test/mac/\n"),
            None
        );
    }

    #[test]
    fn cask_app_names_extracts_plain_and_renamed_targets() {
        let v = serde_json::json!({
            "artifacts": [
                {"app": ["Plain.app", ["Source.app", {"target": "/Applications/Renamed.app"}]]}
            ]
        });
        assert_eq!(super::cask_app_names(&v), vec!["Plain.app", "Renamed.app"]);
    }

    #[test]
    fn country_prefers_icu_region_override_over_locale_territory() {
        use crate::runner::Fake;
        for (locale, want) in [
            ("en_US@rg=atzzzz\n", "at"),
            ("en_US@calendar=gregorian;rg=dezzzz\n", "de"),
            ("de_AT\n", "at"),
            ("en-GB\n", "gb"),
            ("en_US\n", "us"),
            ("C\n", "us"),
            ("", "us"),
            ("en_US@rg=12zzzz\n", "us"),
        ] {
            let r = Fake::default().with("defaults read -g AppleLocale", locale);
            assert_eq!(super::country(&r), want, "locale={locale:?}");
        }
    }
}
