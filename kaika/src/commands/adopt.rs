//! Adoption: apps installed without kaika become manageable as soon as kaika sees them.
//!
//! Only kaika's own records change. Nothing about the app, and nothing in Homebrew, is touched: each outside app gets
//! a `direct` manifest entry (so `uninstall` works) with the best update source found for it, in this order: the
//! recipe of that name, the cask that installs exactly this bundle (handed to Homebrew at the first `upgrade`, in a
//! plan like any other), the app's own Sparkle feed. Apple's own apps, and folders without a bundle identifier, are left alone. App Store apps and cask apps are
//! already managed by their backend. `kaika config set adopt off` turns this off.

use super::rows::{Row, live_rows};
use super::{Ctx, KResult, step};
use crate::manifest::{Entry, Manifest, now};
use crate::recipe::{self, Recipe};
use crate::runner::argv;
use crate::verify::parse_team_id;
use std::path::Path;

/// `resolved_by` of an entry kaika did not install.
pub(super) const ADOPTED: &str = "adopted";

/// Record every app nothing manages yet, and forget adopted apps that are gone.
pub(super) fn adopt(ctx: &Ctx) -> KResult {
    if !ctx.cfg.adopt_enabled() {
        return Ok(());
    }
    let mut m = Manifest::load(&ctx.dirs)?;
    let gone: Vec<String> = m
        .packages
        .iter()
        .filter(|e| e.resolved_by == ADOPTED && e.source == "direct")
        .filter(|e| !Path::new(&e.path).exists())
        .map(|e| e.name.clone())
        .collect();
    for name in &gone {
        m.remove("direct", name);
    }
    if !gone.is_empty() {
        m.save()?;
    }
    let rows = live_rows(ctx)?;
    for row in rows.iter().filter(|r| r.source == "app") {
        let Some(entry) = adoptable(ctx, row, &rows) else {
            continue;
        };
        let how = match entry.update_source.split_once(':') {
            Some(("cask", token)) => format!("updates through Homebrew's cask {token}"),
            Some(("appcast", _)) => "updates from its own feed".into(),
            Some(_) => "updates from its recipe".into(),
            None => "no update source known".into(),
        };
        step(ctx, &format!("Adopted {} ({how})", entry.name));
        m.upsert(entry);
        m.save()?;
    }
    Ok(())
}

/// One value of the app's `Info.plist`, empty when it has none.
fn info(ctx: &Ctx, app: &str, key: &str) -> String {
    let plist = format!("{app}/Contents/Info.plist");
    ctx.r
        .run(&argv(&[
            "plutil", "-extract", key, "raw", "-o", "-", &plist,
        ]))
        .ok()
        .filter(|o| o.ok())
        .map(|o| o.stdout.trim().to_string())
        .unwrap_or_default()
}

/// The manifest entry for an unmanaged app, or `None` when it is not ours to take: Apple's, or a cask's already.
fn adoptable(ctx: &Ctx, row: &Row, rows: &[Row]) -> Option<Entry> {
    let path = row.reference.as_str();
    let bundle_id = info(ctx, path, "CFBundleIdentifier");
    // No identifier: not a real app bundle.
    if bundle_id.is_empty()
        || bundle_id.starts_with("com.apple.")
        || bundle_id.contains("url-handler")
    {
        return None;
    }
    let team_id = ctx
        .r
        .run(&argv(&["codesign", "-dv", "--verbose=4", path]))
        .ok()
        .and_then(|o| parse_team_id(&format!("{}\n{}", o.stdout, o.stderr)))
        .unwrap_or_default();
    let update_source = if recipe::find(&ctx.dirs, &row.name).is_some() {
        "recipe:".to_string() + &row.name
    } else if let Some(token) = cask_for(ctx, &row.name, &bundle_id) {
        if rows.iter().any(|r| r.source == "cask" && r.name == token) {
            return None; // its cask is installed under a name that differs from the app's
        }
        format!("cask:{token}")
    } else {
        feed_recipe(ctx, row, path, &team_id).unwrap_or_default()
    };
    Some(Entry {
        name: row.name.clone(),
        source: "direct".into(),
        version: info(ctx, path, "CFBundleShortVersionString"),
        path: path.into(),
        reference: String::new(),
        team_id,
        update_source,
        resolved_by: ADOPTED.into(),
        installed_at: now(),
    })
}

/// The cask that installs exactly this bundle. Guessed names are only accepted when the cask itself lists the app's
/// file name, so a namesake (`gemini` is another company's disk cleaner) never matches.
pub(super) fn cask_for(ctx: &Ctx, name: &str, bundle_id: &str) -> Option<String> {
    if !ctx.r.exists("brew") {
        return None;
    }
    let slug: String = name
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if slug.is_empty() || slug.starts_with('-') {
        return None;
    }
    let mut tokens = vec![slug.clone()];
    if let Some(vendor) = bundle_id.split('.').nth(1).map(str::to_lowercase)
        && !slug.starts_with(&vendor)
        && vendor.chars().all(|c| c.is_ascii_alphanumeric())
    {
        tokens.push(format!("{vendor}-{slug}"));
    }
    let bundle = format!("{name}.app");
    tokens.into_iter().find(|token| {
        let o = ctx
            .r
            .run(&argv(&["brew", "info", "--cask", "--json=v2", token]));
        let Ok(v) =
            serde_json::from_str::<serde_json::Value>(&o.map(|o| o.stdout).unwrap_or_default())
        else {
            return false;
        };
        v["casks"][0]["artifacts"].as_array().is_some_and(|a| {
            a.iter()
                .filter_map(|x| x["app"].as_array())
                .flatten()
                .any(|x| x.as_str() == Some(bundle.as_str()))
        })
    })
}

/// An app with a Sparkle feed gets a recipe for it, so `outdated` and `upgrade` work like for any vendor download.
fn feed_recipe(ctx: &Ctx, row: &Row, path: &str, team_id: &str) -> Option<String> {
    let feed = info(ctx, path, "SUFeedURL");
    if !feed.starts_with("https://") {
        return None;
    }
    let rec = Recipe {
        name: row.name.clone(),
        appcast: Some(feed.clone()),
        app: Some(format!("{}.app", row.name)),
        team_id: (!team_id.is_empty()).then(|| team_id.to_string()),
        ..Default::default()
    };
    recipe::save_learned(&ctx.dirs, &rec).ok()?;
    Some(format!("appcast:{feed}"))
}
