//! `kaika status`: how much is installed, what has updates, and what kaika has not adopted yet.

use super::check::{all_bundle_ids, is_system_or_subapp};
use super::news;
use super::outdated::{current_updates, update_line};
use super::rows::{Known, Row};
use super::saved::{self, Update};
use super::{Ctx, KResult, say, step};
use crate::backend::editor;
use crate::browser;
use crate::manifest::Manifest;
use crate::net;
use crate::paths::InfoPlist;
use crate::rules::{Rules, covers};
use serde_json::{Value, json};
use std::path::Path;

/// The updates, their warnings and when they were checked; or why there is nothing to say about them.
type Found = Result<(Vec<Update>, Vec<String>, Option<u64>), &'static str>;

/// Apps, command-line tools and add-ons among `rows`.
fn counts(rows: &[Row]) -> (usize, usize, usize) {
    let addons = rows
        .iter()
        .filter(|r| browser::is_source(&r.source) || editor::is_editor(&r.source))
        .count();
    let apps = rows.iter().filter(|r| r.is_app()).count();
    (apps, rows.len() - apps - addons, addons)
}

/// What is installed, sorted by what there is to say about it.
struct View<'a> {
    waiting: Vec<&'a Row>,
    hidden: usize,
    pinned: Vec<&'a Row>,
    blocked: Vec<&'a Row>,
    new: Vec<String>,
    no_update_source: Vec<String>,
}

fn view<'a>(ctx: &Ctx, rows: &'a [Row], rules: &Rules) -> View<'a> {
    let hidden = |r: &Row| covers(&rules.hidden, &r.source, &r.name);
    let shown = || rows.iter().filter(|r| !hidden(r));
    let blocked = |r: &Row| covers(&rules.blocked, &r.source, &r.name);
    let candidates: Vec<(String, String)> = Manifest::load(&ctx.dirs)
        .map(|m| {
            m.packages
                .into_iter()
                .filter(|e| {
                    e.source == "direct"
                        && e.path.ends_with(".app")
                        && e.update_source.is_empty()
                        && !covers(&rules.hidden, "direct", &e.name)
                })
                .map(|e| (e.name, e.path))
                .collect()
        })
        .unwrap_or_default();
    let mut no_update_source: Vec<String> = if candidates.is_empty() {
        vec![]
    } else {
        let all_ids = all_bundle_ids(ctx);
        candidates
            .into_iter()
            .filter(|(_, path)| {
                let p = Path::new(path);
                if !p.exists() {
                    return true;
                }
                let plist = InfoPlist::read(ctx.r, p);
                !is_system_or_subapp(&all_ids, plist.get("CFBundleIdentifier"))
            })
            .map(|(name, _)| format!("direct:{name}"))
            .collect()
    };
    no_update_source.sort();
    View {
        waiting: shown().filter(|r| r.waiting && !blocked(r)).collect(),
        hidden: rows.iter().filter(|r| hidden(r)).count(),
        pinned: shown()
            .filter(|r| covers(&rules.pinned, &r.source, &r.name))
            .collect(),
        blocked: shown().filter(|r| blocked(r)).collect(),
        new: news::recent(ctx, rows, rules),
        no_update_source,
    }
}

fn ids(rows: &[&Row]) -> Vec<String> {
    rows.iter()
        .map(|r| format!("{}:{}", r.source, r.name))
        .collect()
}

/// The status for programs: what `status --json` prints, and what `refresh` keeps in `~/.kaika/status.json`. Other
/// programs (the terminal header) read it, so keys are only ever added.
fn report(
    rows: &[Row],
    view: &View,
    rules: &Rules,
    updates: Option<(&[Update], Option<u64>)>,
) -> Value {
    let (apps, tools, addons) = counts(rows);
    let offered = updates.map(|u| {
        u.0.iter()
            .filter(|u| rules.offers(&u.package))
            .collect::<Vec<_>>()
    });
    json!({
        "installed": { "total": rows.len(), "apps": apps, "tools": tools, "addons": addons },
        "updates": offered,
        "needs_adopting": ids(&view.waiting),
        "no_update_source": view.no_update_source,
        "checked_at": updates.and_then(|u| u.1),
        "new": view.new,
        "hidden": view.hidden,
        "pinned": ids(&view.pinned),
        "blocked": ids(&view.blocked),
    })
}

/// Keep the status file current with `rows` and the saved updates.
pub(super) fn keep(ctx: &Ctx, rows: &[Row]) -> KResult {
    let rules = Rules::load(&ctx.dirs)?;
    let saved = saved::updates(ctx).map(|u| (u.still(rows), u.at));
    let report = report(
        rows,
        &view(ctx, rows, &rules),
        &rules,
        saved.as_ref().map(|(items, at)| (&items[..], Some(*at))),
    );
    saved::keep_status(ctx, &report);
    Ok(())
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

pub(super) fn status(
    ctx: &Ctx,
    known: Known,
    fresh: bool,
    saved_updates: Option<saved::Updates>,
) -> KResult {
    let rows = &known.rows;
    // While watching (unless --fresh), use what was saved; otherwise look now, if there is a network to look over.
    let found: Found = if !fresh && saved::watching(ctx) {
        match saved_updates {
            Some(u) => Ok((u.still(rows), u.warnings.clone(), Some(u.at))),
            None => Err("being checked in the background; ask again in a moment"),
        }
    } else if net::online_with_check(ctx.r, ctx.cfg.offline_check_enabled()) {
        let (items, warnings) = current_updates(ctx, rows)?;
        if fresh {
            saved::keep_updates(ctx, &items, &warnings);
        }
        Ok((items, warnings, None))
    } else {
        Err("not checked: offline")
    };
    if !fresh && saved::watching(ctx) && known.as_of.is_none() {
        saved::refresh_later(ctx);
    }
    let (apps, tools, addons) = counts(rows);
    let rules = Rules::load(&ctx.dirs)?;
    let view = view(ctx, rows, &rules);
    if ctx.json {
        let updates = found.as_ref().ok().map(|(items, _, at)| (&items[..], *at));
        println!("{}", report(rows, &view, &rules, updates));
        return Ok(());
    }
    step(ctx, &format!("Installed ({})", rows.len()));
    let mut parts = vec![plural(apps, "app"), plural(tools, "command-line tool")];
    if addons > 0 {
        parts.push(plural(addons, "add-on"));
    }
    say(ctx, &format!("    {}", parts.join(", ")));
    let mut checked_at = known.as_of;
    match &found {
        Ok((items, warnings, at)) => {
            let offered: Vec<&Update> = items.iter().filter(|u| rules.offers(&u.package)).collect();
            step(ctx, &format!("Updates ({})", offered.len()));
            for u in &offered {
                say(ctx, &format!("    {}", update_line(u)));
            }
            if !offered.is_empty() {
                say(
                    ctx,
                    "    `kaika upgrade --all` installs those without a note.",
                );
            }
            for w in warnings {
                say(ctx, &format!("    warning: {w}"));
            }
            checked_at = (*at).or(checked_at);
        }
        Err(why) => {
            step(ctx, "Updates");
            say(ctx, &format!("    {why}"));
        }
    }
    step(ctx, &format!("Needs adopting ({})", view.waiting.len()));
    for id in ids(&view.waiting) {
        say(ctx, &format!("    {id}"));
    }
    if !view.waiting.is_empty() {
        say(
            ctx,
            "    `kaika adopt <name>` or `kaika adopt --all` takes them in.",
        );
    }
    if !view.no_update_source.is_empty() {
        step(
            ctx,
            &format!("No update source ({})", view.no_update_source.len()),
        );
        for id in &view.no_update_source {
            say(ctx, &format!("    {id}"));
        }
        say(
            ctx,
            "    `kaika adopt <name>` searches for an update source, or reinstall via `kaika install <url>` / add a recipe in ~/.kaika/recipes/.",
        );
    }
    if !view.new.is_empty() {
        step(
            ctx,
            &format!("New in the last {} days ({})", news::DAYS, view.new.len()),
        );
        for id in &view.new {
            say(ctx, &format!("    {id}"));
        }
    }
    if !view.pinned.is_empty() {
        step(ctx, &format!("Pinned ({})", view.pinned.len()));
        for id in ids(&view.pinned) {
            let update = found
                .as_ref()
                .ok()
                .and_then(|(items, _, _)| items.iter().find(|u| u.package == id));
            say(
                ctx,
                &format!("    {}", update.map_or(id.clone(), update_line)),
            );
        }
    }
    if !view.blocked.is_empty() {
        step(
            ctx,
            &format!("Blocked but installed ({})", view.blocked.len()),
        );
        for id in ids(&view.blocked) {
            say(ctx, &format!("    {id}"));
        }
        say(
            ctx,
            "    `kaika uninstall <name>` removes one (adopt it first if kaika did not install it).",
        );
    }
    if view.hidden > 0 {
        step(ctx, &format!("Hidden ({})", view.hidden));
        say(ctx, "    `kaika hide` lists what you hid.");
    }
    if let Some(at) = checked_at {
        say(ctx, &saved::as_of(at));
    }
    if !saved::watching(ctx) {
        say(
            ctx,
            "`kaika schedule on` keeps this ready, so it answers at once.",
        );
    }
    Ok(())
}
