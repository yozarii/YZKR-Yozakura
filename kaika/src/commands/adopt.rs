//! Adoption: making apps and tools installed without kaika manageable by it. It happens when asked (`kaika adopt`),
//! or by itself after `kaika config set adopt on`.
//!
//! Only kaika's own records change. Nothing about the app, and nothing in Homebrew, is touched: each outside app gets
//! a `direct` manifest entry (so `uninstall` works) with the best update source found for it, in this order: the
//! recipe of that name, the cask that installs exactly this bundle (handed to Homebrew at the first `upgrade`, in a
//! plan like any other), the app's own Sparkle feed. Packages a backend already manages are only written down, as are
//! programs copied into a `bin` folder. Apple's own apps are recorded as part of macOS; folders without a bundle
//! identifier are left alone. Adopted things that are gone are forgotten.

use super::check::{all_bundle_ids, part_of_app_in};
use super::rows::{Row, Scan, rows_from, scan};
use super::run::run_plan;
use super::{Ctx, KErr, KResult, say, step};
use crate::backend;
use crate::cli::Act;
use crate::manifest::{Entry, Manifest, now};
use crate::paths::InfoPlist;
use crate::plan::{Action, Plan};
use crate::recipe::{self, Recipe};
use crate::rules::{Rules, covers};
use crate::runner::argv;
use crate::select;
use crate::verify::parse_team_id;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// `resolved_by` of an entry kaika did not install.
pub(super) const ADOPTED: &str = "adopted";

/// Forget adopted things that are gone and, if the user asked for that (`config set adopt on`), record everything
/// kaika has not recorded yet. Returns the scan of the package managers it made, for a command that goes on to list
/// them.
pub(super) fn adopt(ctx: &Ctx) -> KResult<Scan> {
    let mut m = Manifest::load(&ctx.dirs)?;
    let mut dirty = follow_disk(ctx, &mut m);
    let scanned = scan(ctx);
    let rows = rows_from(ctx, &scanned)?;
    // Adopted things that are gone: a file that was deleted, or a package its backend no longer reports.
    let gone: Vec<(String, String)> = m
        .packages
        .iter()
        .filter(|e| e.resolved_by == ADOPTED)
        .filter(|e| {
            if !e.path.is_empty() {
                !Path::new(&e.path).exists()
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
            if backend::by_id(&row.source).is_some() {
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
                let Some(entry) =
                    entry_for(ctx, row, &rows, &bundle_ids, &recipes, &mut cask_cache)
                else {
                    continue;
                };
                if entry.source != "system" {
                    step(ctx, &format!("Adopted {} ({})", entry.name, how(&entry)));
                }
                m.upsert(entry);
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
/// Returns true if any entry changed.
fn follow_disk(ctx: &Ctx, m: &mut Manifest) -> bool {
    let changed: Vec<Entry> = m
        .packages
        .iter()
        .filter(|e| {
            (e.source == "direct" || e.source == "system")
                && e.path.ends_with(".app")
                && Path::new(&e.path).exists()
        })
        .filter_map(|e| {
            let plist = InfoPlist::read(ctx.r, Path::new(&e.path));
            let version = plist.get("CFBundleShortVersionString");
            (!version.is_empty() && version != e.version).then(|| Entry {
                version: version.to_string(),
                ..e.clone()
            })
        })
        .collect();
    if changed.is_empty() {
        return false;
    }
    for e in changed {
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
    let loose: Vec<&Row> = rows
        .iter()
        .filter(|r| {
            r.waiting
                && (act.force
                    || (!covers(&rules.hidden, &r.source, &r.name)
                        && !covers(&rules.blocked, &r.source, &r.name)))
        })
        .collect();
    let mut wanted: Vec<&Row> = vec![];
    if all {
        wanted = loose;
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
            if found.is_empty() {
                return Err(KErr::fail(format!(
                    "nothing called '{}' is waiting to be adopted (see `kaika status`)",
                    t.name
                )));
            }
            wanted.extend(found.into_iter().copied());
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
    let m = Manifest::load(&ctx.dirs)?;
    let needs_app_scan = wanted.iter().any(|r| backend::by_id(&r.source).is_none());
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
    let actions = wanted
        .into_iter()
        .map(|row| {
            // Already recorded: what is left is for Homebrew to take it over.
            if row.managed
                && let Some(token) = m.get("direct", &row.name).and_then(Entry::cask_token)
            {
                return Action::HandOver {
                    name: row.name.clone(),
                    token: token.into(),
                };
            }
            let entry = if backend::by_id(&row.source).is_some() {
                package(row)
            } else {
                // Asked for by name, a cask's app under another name is recorded as part of that.
                entry_for(ctx, row, &rows, &bundle_ids, &recipes, &mut cask_cache)
                    .unwrap_or_else(|| part_of_another(ctx, row))
            };
            Action::Adopt {
                how: how(&entry),
                entry: Box::new(entry),
            }
        })
        .collect();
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
    run_plan(ctx, plan, act)?;
    Ok(())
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

/// A package its backend already manages: only to be written down.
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
    cask_cache: &mut HashMap<String, Option<serde_json::Value>>,
) -> Option<Entry> {
    if row.source == "tool" {
        return Some(Entry {
            name: row.name.clone(),
            source: "direct".into(),
            path: row.reference.clone(),
            resolved_by: ADOPTED.into(),
            installed_at: now(),
            ..Default::default()
        });
    }
    adoptable(ctx, row, rows, bundle_ids, recipes, cask_cache)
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
    if entry.source != "direct" {
        return format!("a {} package", entry.source);
    }
    if !entry.path.ends_with(".app") {
        return "a program copied in by hand".into();
    }
    match entry.update_source.split_once(':') {
        Some(("cask", token)) => format!("updates through Homebrew's cask {token}"),
        Some(("appcast", _)) => "updates from its own feed".into(),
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
    cask_cache: &mut HashMap<String, Option<serde_json::Value>>,
) -> Option<Entry> {
    let path = row.reference.as_str();
    let plist = InfoPlist::read(ctx.r, Path::new(path));
    let bundle_id = plist.get("CFBundleIdentifier");
    // No identifier: not a real app bundle.
    if bundle_id.is_empty() {
        return None;
    }
    let version = plist.get("CFBundleShortVersionString").to_string();
    // Apple's own apps, and helpers another program installs for itself, are listed but never removed on their own.
    if bundle_id.starts_with("com.apple.")
        || bundle_id.contains("url-handler")
        || part_of_app_in(bundle_ids, bundle_id)
    {
        return Some(Entry {
            name: row.name.clone(),
            source: "system".into(),
            version,
            path: path.into(),
            resolved_by: ADOPTED.into(),
            installed_at: now(),
            ..Default::default()
        });
    }
    let team_id = ctx
        .r
        .run(&argv(&["codesign", "-dv", "--verbose=4", path]))
        .ok()
        .and_then(|o| parse_team_id(&format!("{}\n{}", o.stdout, o.stderr)))
        .unwrap_or_default();
    let update_source = if recipes
        .iter()
        .any(|r| r.name.eq_ignore_ascii_case(&row.name))
    {
        "recipe:".to_string() + &row.name
    } else if let Some(token) = cask_for_cached(ctx, &row.name, bundle_id, cask_cache) {
        if rows.iter().any(|r| r.source == "cask" && r.name == token) {
            return None; // its cask is installed under a name that differs from the app's
        }
        format!("cask:{token}")
    } else {
        feed_recipe(ctx, row, &plist, &team_id).unwrap_or_default()
    };
    Some(Entry {
        name: row.name.clone(),
        source: "direct".into(),
        version,
        path: path.into(),
        reference: String::new(),
        team_id,
        update_source,
        resolved_by: ADOPTED.into(),
        installed_at: now(),
    })
}

fn candidate_cask_tokens(name: &str, bundle_id: &str) -> Vec<String> {
    let slug: String = name
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if slug.is_empty() || slug.starts_with('-') {
        return vec![];
    }
    let mut tokens = vec![slug.clone()];
    if let Some(vendor) = bundle_id.split('.').nth(1).map(str::to_lowercase)
        && !slug.starts_with(&vendor)
        && vendor.chars().all(|c| c.is_ascii_alphanumeric())
    {
        tokens.push(format!("{vendor}-{slug}"));
    }
    tokens
}

fn cask_matches_bundle(v: &serde_json::Value, bundle: &str) -> bool {
    v["casks"][0]["artifacts"].as_array().is_some_and(|a| {
        a.iter()
            .filter_map(|x| x["app"].as_array())
            .flatten()
            .any(|x| x.as_str() == Some(bundle))
    })
}

fn fetch_cask_json(ctx: &Ctx, token: &str) -> Option<serde_json::Value> {
    let o = ctx
        .r
        .run(&argv(&["brew", "info", "--cask", "--json=v2", token]))
        .ok()?;
    serde_json::from_str::<serde_json::Value>(&o.stdout).ok()
}

fn cask_for_cached(
    ctx: &Ctx,
    name: &str,
    bundle_id: &str,
    cache: &mut HashMap<String, Option<serde_json::Value>>,
) -> Option<String> {
    if !ctx.r.exists("brew") {
        return None;
    }
    let tokens = candidate_cask_tokens(name, bundle_id);
    let bundle = format!("{name}.app");
    tokens.into_iter().find(|token| {
        let entry = cache
            .entry(token.clone())
            .or_insert_with(|| fetch_cask_json(ctx, token));
        entry
            .as_ref()
            .is_some_and(|v| cask_matches_bundle(v, &bundle))
    })
}

/// The cask that installs exactly this bundle. Guessed names are only accepted when the cask itself lists the app's
/// file name, so a namesake (`gemini` is another company's disk cleaner) never matches.
pub(super) fn cask_for(ctx: &Ctx, name: &str, bundle_id: &str) -> Option<String> {
    let mut cache = HashMap::new();
    cask_for_cached(ctx, name, bundle_id, &mut cache)
}

/// Whether the cask says its app updates itself: `brew upgrade` then passes it over, so taking it over gains nothing.
pub(super) fn cask_updates_itself(ctx: &Ctx, token: &str) -> bool {
    fetch_cask_json(ctx, token).is_some_and(|v| v["casks"][0]["auto_updates"] == true)
}

/// An app with a Sparkle feed gets a recipe for it, so `outdated` and `upgrade` work like for any vendor download.
fn feed_recipe(ctx: &Ctx, row: &Row, plist: &InfoPlist, team_id: &str) -> Option<String> {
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
    recipe::save_learned(&ctx.dirs, &rec).ok()?;
    Some(format!("appcast:{feed}"))
}
