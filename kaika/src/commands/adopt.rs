//! Adoption: making apps and tools installed without kaika manageable by it. It happens when asked (`kaika adopt`),
//! or by itself after `kaika config set adopt on`.
//!
//! Only kaika's own records change. Nothing about the app, and nothing in Homebrew, is touched: each outside app gets
//! a `direct` manifest entry (so `uninstall` works) with the best update source found for it, in this order: the
//! recipe of that name, the cask that installs this bundle (handed to Homebrew at the first `upgrade`, in a plan like
//! any other), the app's Sparkle feed, or its Electron `app-update.yml`. Packages a backend already manages and browser
//! extensions are only written down, as are standalone programs in a `bin` folder. Apple's own apps are recorded as
//! part of macOS; folders without a bundle identifier are left alone. Adopted things that are gone are forgotten.

use super::check::{
    ElectronUpdate, all_bundle_ids, cask_app_names, electron_update, is_system_or_subapp,
};
use super::rows::{Row, Scan, rows_from, rows_from_with, scan};
use super::run::run_plan;
use super::{Ctx, KErr, KResult, say, step};
use crate::asset::glob_match;
use crate::backend;
use crate::browser;
use crate::cli::Act;
use crate::decision::Outcome;
use crate::discovery;
use crate::manifest::{Entry, Manifest, now};
use crate::net;
use crate::paths::InfoPlist;
use crate::plan::{Action, Plan};
use crate::recipe::{self, Recipe};
use crate::rules::{Rules, covers};
use crate::runner::argv;
use crate::select;
use crate::verify::parse_team_id;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// `resolved_by` of an entry kaika did not install.
pub(super) const ADOPTED: &str = "adopted";

/// A manifest entry ready to be adopted, plus an optional learned recipe to persist when adoption runs.
struct Adopted {
    entry: Entry,
    recipe: Option<Recipe>,
}

fn is_backend_or_browser(source: &str) -> bool {
    backend::by_id(source).is_some() || browser::is_source(source)
}

/// Forget adopted things that are gone and, if the user asked for that (`config set adopt on`), record everything
/// kaika has not recorded yet. Returns the scan of the package managers it made, for a command that goes on to list
/// them.
pub(super) fn adopt(ctx: &Ctx) -> KResult<Scan> {
    let mut m = Manifest::load(&ctx.dirs)?;
    let mut dirty = follow_disk(ctx, &mut m);
    let scanned = scan(ctx);
    let (rows, unreadable_browsers) = rows_from_with(ctx, &scanned)?;
    // Adopted things that are gone: a file that was deleted, or a package/add-on its backend/browser no longer reports.
    let gone: Vec<(String, String)> = m
        .packages
        .iter()
        .filter(|e| e.resolved_by == ADOPTED)
        .filter(|e| {
            if !e.path.is_empty() {
                !Path::new(&e.path).exists()
            } else if browser::is_source(&e.source) {
                !unreadable_browsers.contains(e.source.as_str())
                    && !rows.iter().any(|r| {
                        r.source == e.source
                            && (r.name == e.name
                                || (!e.reference.is_empty() && r.reference == e.reference))
                    })
            } else {
                backend::by_id(&e.source).is_some_and(|b| ctx.r.exists(b.tool()))
                    && !rows
                        .iter()
                        .any(|r| r.source == e.source && r.name == e.name)
            }
        })
        .map(|e| (e.source.clone(), e.name.clone()))
        .collect();
    for (source, name) in &gone {
        m.remove(source, name);
        dirty = true;
    }
    if ctx.cfg.adopt_enabled() {
        let loose: Vec<&Row> = rows.iter().filter(|r| !r.managed).collect();
        let mut packages = 0;
        let mut loose_other = vec![];
        for row in loose {
            if is_backend_or_browser(&row.source) {
                m.upsert(package(row));
                packages += 1;
                dirty = true;
            } else {
                loose_other.push(row);
            }
        }
        if packages > 0 {
            step(ctx, &format!("Adopted {packages} packages"));
        }
        if !loose_other.is_empty() {
            let bundle_ids = all_bundle_ids(ctx);
            let recipes = recipe::all(&ctx.dirs);
            let mut cask_cache = HashMap::new();
            for row in loose_other {
                // A cask's app under another name needs no record of its own.
                let Some(adopted) = entry_for(
                    ctx,
                    row,
                    &rows,
                    &bundle_ids,
                    &recipes,
                    &mut cask_cache,
                    false,
                ) else {
                    continue;
                };
                if let Some(rec) = &adopted.recipe {
                    let _ = recipe::save_learned(&ctx.dirs, rec);
                }
                if adopted.entry.source != "system" {
                    step(
                        ctx,
                        &format!("Adopted {} ({})", adopted.entry.name, how(&adopted.entry)),
                    );
                }
                m.upsert(adopted.entry);
                dirty = true;
            }
        }
    }
    if dirty {
        m.save()?;
    }
    Ok(scanned)
}

/// Apps update themselves; the record of a vendor-installed one follows the app that is really there.
/// Also reclassifies adopted `direct` `.app` entries without an update source that belong to macOS or
/// another installed app (e.g. helper shortcuts like `com.google.drivefs.shortcuts.docs`) to `system`.
/// Returns true if any entry changed.
fn follow_disk(ctx: &Ctx, m: &mut Manifest) -> bool {
    let check_subapps = m.packages.iter().any(|e| {
        e.source == "direct"
            && e.resolved_by == ADOPTED
            && e.update_source.is_empty()
            && e.path.ends_with(".app")
            && Path::new(&e.path).exists()
    });
    let all_ids = if check_subapps {
        all_bundle_ids(ctx)
    } else {
        HashSet::new()
    };
    let mut updates: Vec<Entry> = vec![];
    let mut reclassify: Vec<(String, Entry)> = vec![];
    for e in m.packages.iter().filter(|e| {
        (e.source == "direct" || e.source == "system")
            && e.path.ends_with(".app")
            && Path::new(&e.path).exists()
    }) {
        let plist = InfoPlist::read(ctx.r, Path::new(&e.path));
        let disk_ver = plist.get("CFBundleShortVersionString");
        let version = if !disk_ver.is_empty() {
            disk_ver.to_string()
        } else {
            e.version.clone()
        };
        if e.source == "direct"
            && e.resolved_by == ADOPTED
            && e.update_source.is_empty()
            && is_system_or_subapp(&all_ids, plist.get("CFBundleIdentifier"))
        {
            reclassify.push((
                e.name.clone(),
                Entry {
                    source: "system".into(),
                    team_id: String::new(),
                    version,
                    ..e.clone()
                },
            ));
        } else if version != e.version {
            updates.push(Entry {
                version,
                ..e.clone()
            });
        }
    }
    if updates.is_empty() && reclassify.is_empty() {
        return false;
    }
    for e in updates {
        m.upsert(e);
    }
    for (old_name, e) in reclassify {
        m.remove("direct", &old_name);
        m.upsert(e);
    }
    true
}

/// `kaika adopt`: record the named things, or everything, as a plan like any other change.
pub(super) fn command(ctx: &Ctx, names: &[String], all: bool, act: Act) -> KResult {
    let rules = Rules::load(&ctx.dirs)?;
    if names.is_empty() && !all {
        return Err(KErr::usage(
            "name what to adopt, or pass --all (`kaika status` shows what is waiting)",
        ));
    }
    let rows = rows_from(ctx, &scan(ctx))?;
    let m = Manifest::load(&ctx.dirs)?;
    let loose: Vec<&Row> = rows
        .iter()
        .filter(|r| {
            r.waiting
                && (act.force
                    || (!covers(&rules.hidden, &r.source, &r.name)
                        && !covers(&rules.blocked, &r.source, &r.name)))
        })
        .collect();
    // `(row, reprobe)`: `reprobe` is true for an already-adopted direct `.app` with no update source.
    let mut wanted: Vec<(Row, bool)> = vec![];
    if all {
        wanted = loose.into_iter().map(|r| (r.clone(), false)).collect();
    } else {
        for raw in names {
            let t = select::parse_target(raw).map_err(KErr::usage)?;
            let found: Vec<&&Row> = loose
                .iter()
                .filter(|r| {
                    r.name.eq_ignore_ascii_case(&t.name)
                        && t.source.as_deref().is_none_or(|s| s == r.source)
                })
                .collect();
            if !found.is_empty() {
                wanted.extend(found.into_iter().map(|r| ((*r).clone(), false)));
                continue;
            }
            // Allow `kaika adopt <name>` to re-probe an already-adopted direct `.app` whose update source is unknown.
            if let Some(e) = m.packages.iter().find(|e| {
                e.source == "direct"
                    && e.path.ends_with(".app")
                    && e.update_source.is_empty()
                    && Path::new(&e.path).exists()
                    && e.name.eq_ignore_ascii_case(&t.name)
                    && t.source.as_deref().is_none_or(|s| s == "direct")
            }) {
                wanted.push((
                    Row {
                        source: "app".into(),
                        name: e.name.clone(),
                        version: e.version.clone(),
                        reference: e.path.clone(),
                        managed: false,
                        waiting: true,
                        app: true,
                    },
                    true,
                ));
                continue;
            }
            return Err(KErr::fail(format!(
                "nothing called '{}' is waiting to be adopted (see `kaika status`)",
                t.name
            )));
        }
    }
    if wanted.is_empty() {
        if ctx.json {
            println!(
                "{}",
                json!({ "title": "adopt", "actions": [], "warnings": [], "done": [], "ok": true })
            );
        } else {
            say(ctx, "nothing to adopt");
        }
        return Ok(());
    }
    let needs_app_scan = wanted
        .iter()
        .any(|(r, _)| !is_backend_or_browser(&r.source));
    let bundle_ids = if needs_app_scan {
        all_bundle_ids(ctx)
    } else {
        HashSet::new()
    };
    let recipes = if needs_app_scan {
        recipe::all(&ctx.dirs)
    } else {
        vec![]
    };
    let mut cask_cache = HashMap::new();
    let mut with_updates = 0usize;
    let mut no_update_source: Vec<String> = vec![];
    let mut actions: Vec<Action> = vec![];
    for (row, reprobe) in wanted {
        // Already recorded: what is left is for Homebrew to take it over.
        if row.managed
            && let Some(token) = m.get("direct", &row.name).and_then(Entry::cask_token)
        {
            with_updates += 1;
            actions.push(Action::HandOver {
                name: row.name.clone(),
                token: token.into(),
            });
            continue;
        }
        let adopted = if is_backend_or_browser(&row.source) {
            Adopted {
                entry: package(&row),
                recipe: None,
            }
        } else {
            // Asked for by name, a cask's app under another name is recorded as part of that.
            entry_for(
                ctx,
                &row,
                &rows,
                &bundle_ids,
                &recipes,
                &mut cask_cache,
                true,
            )
            .unwrap_or_else(|| Adopted {
                entry: part_of_another(ctx, &row),
                recipe: None,
            })
        };
        if reprobe && adopted.entry.source == "direct" && adopted.entry.update_source.is_empty() {
            return Err(KErr::fail(format!(
                "no update source found for '{}' (reinstall via `kaika install <url>`, add a recipe in ~/.kaika/recipes/, or `kaika hide {}`)",
                row.name, row.name
            )));
        }
        if adopted.entry.source == "direct" && adopted.entry.path.ends_with(".app") {
            if adopted.entry.update_source.is_empty() {
                no_update_source.push(adopted.entry.name.clone());
            } else {
                with_updates += 1;
            }
        } else if adopted.entry.source != "system" && adopted.entry.source != "direct" {
            with_updates += 1;
        }
        actions.push(Action::Adopt {
            how: how(&adopted.entry),
            entry: Box::new(adopted.entry),
            recipe: adopted.recipe.map(Box::new),
        });
    }
    let total = actions.len();
    let plan = Plan {
        title: if all {
            "adopt everything".into()
        } else {
            format!("adopt {}", names.join(", "))
        },
        actions,
        warnings: vec![],
        keep_going: false,
    };
    let ran = run_plan(ctx, plan, act)?;
    if ran && !ctx.json {
        report_adoption_summary(ctx, total, with_updates, &mut no_update_source);
    }
    Ok(())
}

fn report_adoption_summary(
    ctx: &Ctx,
    total: usize,
    with_updates: usize,
    no_update_source: &mut [String],
) {
    let plural = if total == 1 { "" } else { "s" };
    if !no_update_source.is_empty() {
        no_update_source.sort();
        say(
            ctx,
            &format!(
                "Adopted {total} item{plural}: {with_updates} with update sources, {} with no update source known ({}).",
                no_update_source.len(),
                no_update_source.join(", "),
            ),
        );
        say(
            ctx,
            "Hint: reinstall via `kaika install <url>` or add a recipe in ~/.kaika/recipes/ to enable updates.",
        );
    } else if with_updates > 0 {
        say(
            ctx,
            &format!("Adopted {total} item{plural} ({with_updates} with update sources)."),
        );
    }
}

/// `kaika unadopt <names...>`: remove entries from `manifest.toml` without uninstalling them.
pub(super) fn unadopt(ctx: &Ctx, names: &[String]) -> KResult {
    let _held = super::lock::wait(ctx)?;
    let mut m = Manifest::load(&ctx.dirs)?;
    let mut targets: Vec<(String, String)> = vec![];
    for raw in names {
        let t = select::parse_target(raw).map_err(KErr::usage)?;
        let matches: Vec<(String, String)> = m
            .packages
            .iter()
            .filter(|e| {
                e.name.eq_ignore_ascii_case(&t.name)
                    && t.source.as_deref().is_none_or(|s| s == e.source)
            })
            .map(|e| (e.source.clone(), e.name.clone()))
            .collect();
        match matches.len() {
            0 => {
                return Err(KErr::fail(format!("'{}' is not in kaika's manifest", raw)));
            }
            1 => targets.push(matches[0].clone()),
            _ => {
                return Err(KErr::usage(format!(
                    "'{}' is in the manifest under several sources ({}); use source:name",
                    t.name,
                    matches
                        .iter()
                        .map(|(s, _)| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
        }
    }
    let mut removed = vec![];
    for (src, name) in targets {
        if m.remove(&src, &name) {
            removed.push(format!("{src}:{name}"));
            say(ctx, &format!("unadopted {src}:{name} (left installed)"));
        }
    }
    m.save()?;
    if ctx.json {
        println!("{}", json!({ "unadopted": removed }));
    }
    Ok(())
}

/// A package or browser add-on its backend/browser already manages: only to be written down.
fn package(row: &Row) -> Entry {
    Entry {
        name: row.name.clone(),
        source: row.source.clone(),
        version: row.version.clone(),
        reference: row.reference.clone(),
        resolved_by: ADOPTED.into(),
        installed_at: now(),
        ..Default::default()
    }
}

/// The record for an app or a hand-copied program, or `None` for an app a cask already has.
fn entry_for(
    ctx: &Ctx,
    row: &Row,
    rows: &[Row],
    bundle_ids: &HashSet<String>,
    recipes: &[Recipe],
    cask_cache: &mut HashMap<String, Option<Value>>,
    allow_discover: bool,
) -> Option<Adopted> {
    if row.source == "tool" {
        return Some(Adopted {
            entry: Entry {
                name: row.name.clone(),
                source: "direct".into(),
                path: row.reference.clone(),
                resolved_by: ADOPTED.into(),
                installed_at: now(),
                ..Default::default()
            },
            recipe: None,
        });
    }
    adoptable(
        ctx,
        row,
        rows,
        bundle_ids,
        recipes,
        cask_cache,
        allow_discover,
    )
}

fn part_of_another(ctx: &Ctx, row: &Row) -> Entry {
    let plist = InfoPlist::read(ctx.r, Path::new(&row.reference));
    Entry {
        name: row.name.clone(),
        source: "system".into(),
        version: plist.get("CFBundleShortVersionString").to_string(),
        path: row.reference.clone(),
        resolved_by: ADOPTED.into(),
        installed_at: now(),
        ..Default::default()
    }
}

/// What the record means for the thing, in a few words.
fn how(entry: &Entry) -> String {
    if entry.source == "system" {
        return "part of macOS or of another app".into();
    }
    if browser::is_source(&entry.source) {
        return if entry.source == "sine" {
            "a Sine mod".into()
        } else {
            format!("a {} browser extension", entry.source)
        };
    }
    if entry.source != "direct" {
        return format!("a {} package", entry.source);
    }
    if !entry.path.ends_with(".app") {
        return "a program copied in by hand".into();
    }
    match entry.update_source.split_once(':') {
        Some(("cask" | "kept", token)) => format!("updates through Homebrew's cask {token}"),
        Some(("appcast" | "electron", _)) => "updates from its own feed".into(),
        Some(_) => "updates from its recipe".into(),
        None => "no update source known".into(),
    }
}

/// The manifest entry for an unmanaged app, or `None` when it is not ours to take: Apple's, or a cask's already.
fn adoptable(
    ctx: &Ctx,
    row: &Row,
    rows: &[Row],
    bundle_ids: &HashSet<String>,
    recipes: &[Recipe],
    cask_cache: &mut HashMap<String, Option<Value>>,
    allow_discover: bool,
) -> Option<Adopted> {
    let path = row.reference.as_str();
    let plist = InfoPlist::read(ctx.r, Path::new(path));
    let bundle_id = plist.get("CFBundleIdentifier");
    // No identifier: not a real app bundle.
    if bundle_id.is_empty() {
        return None;
    }
    let version = plist.get("CFBundleShortVersionString").to_string();
    // Apple's own apps, and helpers another program installs for itself, are listed but never removed on their own.
    if is_system_or_subapp(bundle_ids, bundle_id) {
        return Some(Adopted {
            entry: Entry {
                name: row.name.clone(),
                source: "system".into(),
                version,
                path: path.into(),
                resolved_by: ADOPTED.into(),
                installed_at: now(),
                ..Default::default()
            },
            recipe: None,
        });
    }
    let team_id = ctx
        .r
        .run(&argv(&["codesign", "-dv", "--verbose=4", path]))
        .ok()
        .and_then(|o| parse_team_id(&format!("{}\n{}", o.stdout, o.stderr)))
        .unwrap_or_default();
    let (update_source, learned_recipe, reference) = if recipes
        .iter()
        .any(|r| r.name.eq_ignore_ascii_case(&row.name))
    {
        ("recipe:".to_string() + &row.name, None, String::new())
    } else if let Some(token) = cask_for_cached(ctx, &row.name, bundle_id, cask_cache) {
        if rows.iter().any(|r| r.source == "cask" && r.name == token) {
            return None; // its cask is installed under a name that differs from the app's
        }
        (format!("cask:{token}"), None, String::new())
    } else if let Some((src, rec)) = feed_recipe(row, &plist, &team_id)
        .or_else(|| electron_recipe(row, Path::new(path), &team_id))
    {
        (src, rec, String::new())
    } else if allow_discover {
        discover_recipe(ctx, row, bundle_id, &team_id).unwrap_or_default()
    } else {
        Default::default()
    };
    Some(Adopted {
        entry: Entry {
            name: row.name.clone(),
            source: "direct".into(),
            version,
            path: path.into(),
            reference,
            team_id,
            update_source,
            resolved_by: ADOPTED.into(),
            installed_at: now(),
        },
        recipe: learned_recipe,
    })
}

/// Online fallback for an adopted app without a recipe, cask, Sparkle feed, or Electron updater:
/// query discovery (Wikidata -> GitHub -> Gemini Google Search) using the app name and bundle ID,
/// pinning the installed app's Apple Team ID onto the learned recipe.
fn discover_recipe(
    ctx: &Ctx,
    row: &Row,
    bundle_id: &str,
    team_id: &str,
) -> Option<(String, Option<Recipe>, String)> {
    if !net::online_with_check(ctx.r, ctx.cfg.offline_check_enabled()) {
        return None;
    }
    let hint = format!("bundleId={bundle_id}");
    let Outcome::Picked(found) =
        discovery::discover_with_hint(ctx.r, ctx.decider, &row.name, &hint)
    else {
        return None;
    };
    let mut rec = found.recipe(&row.name);
    // A fixed download link cannot announce newer releases on its own.
    if rec.is_fixed_url() {
        return None;
    }
    rec.app = Some(format!("{}.app", row.name));
    rec.team_id = (!team_id.is_empty()).then(|| team_id.to_string());
    let reference = if found.version.is_empty() {
        found.url
    } else {
        String::new()
    };
    Some((format!("recipe:{}", row.name), Some(rec), reference))
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in s.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn push_unique(tokens: &mut Vec<String>, token: String) {
    if !token.is_empty() && !token.starts_with('-') && !tokens.contains(&token) {
        tokens.push(token);
    }
}

fn candidate_cask_tokens(name: &str, bundle_id: &str) -> Vec<String> {
    let slug = slugify(name);
    if slug.is_empty() {
        return vec![];
    }
    let mut tokens = vec![];
    push_unique(&mut tokens, slug.clone());

    let lower = name.trim().to_lowercase();
    let stripped = [" app", " browser", " desktop", " client"]
        .iter()
        .find_map(|sfx| lower.strip_suffix(sfx))
        .map(slugify)
        .filter(|s| !s.is_empty() && s != &slug);
    if let Some(s) = &stripped {
        push_unique(&mut tokens, s.clone());
    }

    let parts: Vec<&str> = bundle_id.split('.').collect();
    let vendor = parts.get(1).map(|p| slugify(p)).filter(|v| !v.is_empty());
    if let Some(v) = &vendor {
        if v != &slug && v.contains(&slug) {
            push_unique(&mut tokens, v.clone());
        }
        if !slug.starts_with(v) {
            push_unique(&mut tokens, format!("{v}-{slug}"));
        }
        if let Some(s) = &stripped
            && !s.starts_with(v)
        {
            push_unique(&mut tokens, format!("{v}-{s}"));
        }
    }

    const GENERIC_SEGMENTS: &[&str] =
        &["app", "mac", "macos", "desktop", "client", "helper", "main"];
    if parts.len() >= 3
        && let Some(last) = parts.last().map(|p| slugify(p))
        && !last.is_empty()
        && !GENERIC_SEGMENTS.contains(&last.as_str())
    {
        push_unique(&mut tokens, last.clone());
        if let Some(v) = &vendor
            && !last.starts_with(v)
        {
            push_unique(&mut tokens, format!("{v}-{last}"));
        }
    }
    tokens
}

fn json_strings(v: &Value) -> Vec<&str> {
    if let Some(s) = v.as_str() {
        vec![s]
    } else if let Some(arr) = v.as_array() {
        arr.iter().filter_map(Value::as_str).collect()
    } else {
        vec![]
    }
}

fn pkgutil_matches(pattern: &str, bundle_id: &str) -> bool {
    if bundle_id.is_empty() || pattern.is_empty() {
        return false;
    }
    let pat = pattern.to_lowercase();
    let id = bundle_id.to_lowercase();
    if pat == id {
        return true;
    }
    // Only allow wildcard patterns that anchor at least one dot-separated prefix (e.g. `com.vendor.*`).
    pat.contains('*')
        && pat
            .split('*')
            .next()
            .is_some_and(|prefix| prefix.contains('.'))
        && glob_match(&pat, &id)
}

fn trash_matches_bundle_id(trash_path: &str, bundle_id: &str) -> bool {
    if bundle_id.is_empty() || !bundle_id.contains('.') {
        return false;
    }
    let Some(file) = Path::new(trash_path).file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let stem = file
        .strip_suffix(".plist")
        .or_else(|| file.strip_suffix(".savedState"))
        .unwrap_or(file);
    stem.eq_ignore_ascii_case(bundle_id)
}

fn cask_matches_bundle(v: &Value, name: &str, bundle_id: &str) -> bool {
    let cask = &v["casks"][0];
    let bundle = format!("{name}.app");
    let app_names = cask_app_names(cask);
    if !app_names.is_empty() {
        return app_names.iter().any(|a| a.eq_ignore_ascii_case(&bundle));
    }
    let Some(artifacts) = cask["artifacts"].as_array() else {
        return false;
    };
    let has_pkg = artifacts.iter().any(|x| x.get("pkg").is_some());
    if !has_pkg {
        return false;
    }
    // Check official cask display names (`name[]`) for exact case-insensitive match.
    if cask["name"].as_array().is_some_and(|arr| {
        arr.iter()
            .any(|n| n.as_str().is_some_and(|s| s.eq_ignore_ascii_case(name)))
    }) {
        return true;
    }
    if bundle_id.is_empty() {
        return false;
    }
    // Check `uninstall` (`pkgutil`, `quit`) and `zap` (`pkgutil`, `trash`) against `bundle_id`.
    for art in artifacts {
        for entry in art["uninstall"].as_array().into_iter().flatten() {
            if json_strings(&entry["pkgutil"])
                .into_iter()
                .any(|p| pkgutil_matches(p, bundle_id))
            {
                return true;
            }
            if json_strings(&entry["quit"])
                .into_iter()
                .any(|q| q.eq_ignore_ascii_case(bundle_id))
            {
                return true;
            }
        }
        for entry in art["zap"].as_array().into_iter().flatten() {
            if json_strings(&entry["pkgutil"])
                .into_iter()
                .any(|p| pkgutil_matches(p, bundle_id))
            {
                return true;
            }
            if json_strings(&entry["trash"])
                .into_iter()
                .any(|t| trash_matches_bundle_id(t, bundle_id))
            {
                return true;
            }
        }
    }
    false
}

fn fetch_cask_json(ctx: &Ctx, token: &str) -> Option<Value> {
    let o = ctx
        .r
        .run(&argv(&["brew", "info", "--cask", "--json=v2", token]))
        .ok()?;
    serde_json::from_str::<Value>(&o.stdout).ok()
}

fn cask_for_cached(
    ctx: &Ctx,
    name: &str,
    bundle_id: &str,
    cache: &mut HashMap<String, Option<Value>>,
) -> Option<String> {
    if !ctx.r.exists("brew") {
        return None;
    }
    let tokens = candidate_cask_tokens(name, bundle_id);
    tokens.into_iter().find(|token| {
        let entry = cache
            .entry(token.clone())
            .or_insert_with(|| fetch_cask_json(ctx, token));
        entry
            .as_ref()
            .is_some_and(|v| cask_matches_bundle(v, name, bundle_id))
    })
}

/// The cask that installs this bundle. Guessed names are only accepted when the cask itself lists the app's
/// file name (or, for `.pkg` casks, matches its `name[]` / `pkgutil` / `quit` / `zap`), so a namesake (`gemini` is
/// another company's disk cleaner) never matches.
pub(super) fn cask_for(ctx: &Ctx, name: &str, bundle_id: &str) -> Option<String> {
    let mut cache = HashMap::new();
    cask_for_cached(ctx, name, bundle_id, &mut cache)
}

/// Whether the cask says its app updates itself: `brew upgrade` then passes it over, so taking it over gains nothing.
pub(super) fn cask_updates_itself(ctx: &Ctx, token: &str) -> bool {
    fetch_cask_json(ctx, token).is_some_and(|v| v["casks"][0]["auto_updates"] == true)
}

/// An app with a Sparkle feed gets a recipe for it, so `outdated` and `upgrade` work like for any vendor download.
fn feed_recipe(row: &Row, plist: &InfoPlist, team_id: &str) -> Option<(String, Option<Recipe>)> {
    let feed = plist.get("SUFeedURL");
    if !feed.starts_with("https://") {
        return None;
    }
    let rec = Recipe {
        name: row.name.clone(),
        appcast: Some(feed.to_string()),
        app: Some(format!("{}.app", row.name)),
        team_id: (!team_id.is_empty()).then(|| team_id.to_string()),
        ..Default::default()
    };
    Some((format!("appcast:{feed}"), Some(rec)))
}

/// An Electron app with `Contents/Resources/app-update.yml`: GitHub provider becomes a learned recipe so both
/// `outdated` and `upgrade` work natively; generic HTTPS provider records its feed URL.
fn electron_recipe(row: &Row, app_path: &Path, team_id: &str) -> Option<(String, Option<Recipe>)> {
    match electron_update(app_path)? {
        ElectronUpdate::GitHub { owner, repo } => {
            let rec = Recipe {
                name: row.name.clone(),
                github: Some(format!("{owner}/{repo}")),
                app: Some(format!("{}.app", row.name)),
                team_id: (!team_id.is_empty()).then(|| team_id.to_string()),
                ..Default::default()
            };
            Some((format!("recipe:{}", row.name), Some(rec)))
        }
        ElectronUpdate::Generic { url, .. } => Some((format!("electron:{url}"), None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_cask_tokens_covers_normalized_variants_and_bundle_id_segments() {
        let zen = candidate_cask_tokens("Zen", "app.zen-browser.zen");
        assert!(zen.contains(&"zen".to_string()), "{zen:?}");
        assert!(zen.contains(&"zen-browser".to_string()), "{zen:?}");

        let desk = candidate_cask_tokens("Docker Desktop", "com.docker.docker");
        assert_eq!(desk[0], "docker-desktop");
        assert!(desk.contains(&"docker".to_string()), "{desk:?}");

        let claude = candidate_cask_tokens("Claude", "com.anthropic.claude");
        assert_eq!(claude[0], "claude");
        assert!(
            claude.contains(&"anthropic-claude".to_string()),
            "{claude:?}"
        );
    }

    #[test]
    fn cask_matches_plain_renamed_and_pkg_casks_without_false_positives() {
        // Plain .app artifact
        let plain = json!({"casks": [{"token": "claude", "artifacts": [{"app": ["Claude.app"]}]}]});
        assert!(cask_matches_bundle(
            &plain,
            "Claude",
            "com.anthropic.claude"
        ));
        assert!(!cask_matches_bundle(&plain, "Other", "com.other.app"));

        // Renamed .app artifact: ["Source.app", { "target": "Target.app" }]
        let renamed = json!({"casks": [{"token": "my-app", "artifacts": [{"app": [["Source.app", {"target": "Target.app"}]]}]}]});
        assert!(cask_matches_bundle(
            &renamed,
            "Target",
            "com.example.target"
        ));
        assert!(!cask_matches_bundle(
            &renamed,
            "Source",
            "com.example.source"
        ));

        // .pkg cask matched via pkgutil / quit / name[]
        let pkg_zoom = json!({"casks": [{
            "token": "zoom",
            "name": ["Zoom Workplace", "Zoom"],
            "artifacts": [
                {"pkg": ["ZoomInstallerIT.pkg"]},
                {"uninstall": [{"pkgutil": "us.zoom.pkg.videomeeting", "quit": "us.zoom.xos"}]}
            ]
        }]});
        assert!(cask_matches_bundle(&pkg_zoom, "zoom.us", "us.zoom.xos"));
        assert!(cask_matches_bundle(&pkg_zoom, "Zoom", "com.unknown.id"));
        assert!(!cask_matches_bundle(
            &pkg_zoom,
            "Gemini",
            "com.google.GeminiMacOS"
        ));

        // .pkg cask with wildcard pkgutil
        let pkg_ms = json!({"casks": [{
            "token": "microsoft-teams",
            "name": ["Microsoft Teams"],
            "artifacts": [
                {"pkg": ["MSTeams.pkg"]},
                {"uninstall": [{"pkgutil": "com.microsoft.teams*"}]}
            ]
        }]});
        assert!(cask_matches_bundle(
            &pkg_ms,
            "Teams",
            "com.microsoft.teams2"
        ));
        assert!(!cask_matches_bundle(
            &pkg_ms,
            "Slack",
            "com.tinyspeck.slackmacgap"
        ));

        // Namesake .app cask must never match wrong bundle even if name[] differs
        let namesake = json!({"casks": [{"token": "gemini", "name": ["Gemini"], "artifacts": [{"app": ["Gemini 2.app"]}]}]});
        assert!(!cask_matches_bundle(
            &namesake,
            "Gemini",
            "com.google.GeminiMacOS"
        ));
    }
}
