//! What has appeared lately. Everything kaika sees, and the background services that installers leave behind, is
//! written down with the day it first showed up (`~/.kaika/ledger.json`). Whatever was there when the ledger was
//! begun counts as old.

use super::rows::Row;
use super::{Ctx, say};
use crate::backend::app::norm;
use crate::browser;
use crate::manifest::now;
use crate::rules::{Rules, covers};
use crate::runner::argv;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How long something stays new.
pub(super) const DAYS: u64 = 7;

#[derive(Serialize, Deserialize, Clone, Copy)]
struct Seen {
    /// When it first showed up; 0 for what was already there.
    first: u64,
    /// Whether a notification has dealt with it.
    told: bool,
}

type Ledger = BTreeMap<String, Seen>;

/// Launch agents and daemons that are neither Apple's nor kaika's: how installed software keeps itself running.
fn services(ctx: &Ctx) -> Vec<String> {
    [
        ctx.dirs.home.join("Library/LaunchAgents"),
        ctx.dirs.library.join("LaunchAgents"),
        ctx.dirs.library.join("LaunchDaemons"),
    ]
    .iter()
    .flat_map(|d| std::fs::read_dir(d).into_iter().flatten())
    .filter_map(|e| e.ok())
    .map(|e| e.path())
    .filter(|p| p.extension().is_some_and(|x| x == "plist"))
    .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
    .filter(|n| !n.starts_with("com.apple.") && !n.starts_with("io.kaika."))
    .map(|n| format!("service:{n}"))
    .collect()
}

fn keys(ctx: &Ctx, rows: &[Row]) -> Vec<String> {
    let mut v: Vec<String> = rows
        .iter()
        .map(|r| format!("{}:{}", r.source, r.name))
        .chain(services(ctx))
        .collect();
    v.sort();
    v.dedup();
    v
}

fn path(ctx: &Ctx) -> std::path::PathBuf {
    ctx.dirs.root.join("ledger.json")
}

fn save(ctx: &Ctx, ledger: &Ledger) {
    // Without it nothing is reported as new; the next look tries again.
    let new = path(ctx).with_extension(format!("{}.new", std::process::id()));
    if let Ok(text) = serde_json::to_string(ledger) {
        let _ = std::fs::create_dir_all(&ctx.dirs.root)
            .and_then(|()| std::fs::write(&new, text))
            .and_then(|()| std::fs::rename(&new, path(ctx)));
    }
}

fn same_name(a: &str, b: &str) -> bool {
    let name = |k: &str| norm(k.split_once(':').map_or(k, |(_, n)| n));
    name(a) == name(b)
}

/// Write down what is there now, and return the ledger.
fn record(ctx: &Ctx, present: &[String]) -> Ledger {
    let old: Option<Ledger> = std::fs::read_to_string(path(ctx))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let begun = old.is_none();
    let mut ledger = old.unwrap_or_default();
    let before = ledger.len();
    for key in present {
        if ledger.contains_key(key) {
            continue;
        }
        // The same thing under another source, as after adopting it, is as old as it was.
        let moved = ledger
            .iter()
            .find(|(k, _)| !present.contains(k) && same_name(k, key))
            .map(|(_, s)| *s);
        ledger.insert(
            key.clone(),
            moved.unwrap_or(Seen {
                first: if begun { 0 } else { now() },
                told: begun,
            }),
        );
    }
    if begun || ledger.len() != before {
        save(ctx, &ledger);
    }
    ledger
}

/// What showed up in the last [`DAYS`] days and is still there, hidden things left out.
pub(super) fn recent(ctx: &Ctx, rows: &[Row], rules: &Rules) -> Vec<String> {
    let present = keys(ctx, rows);
    let ledger = record(ctx, &present);
    present
        .into_iter()
        .filter(|k| {
            ledger
                .get(k)
                .is_some_and(|s| s.first > 0 && now().saturating_sub(s.first) < DAYS * 86400)
        })
        .filter(|k| {
            let (source, name) = k.split_once(':').unwrap_or(("", k));
            !covers(&rules.hidden, source, name)
        })
        .collect()
}

/// One notification for what turned up without kaika installing it, and for blocked things that are back.
pub(super) fn announce(ctx: &Ctx, rows: &[Row], rules: &Rules) {
    let present = keys(ctx, rows);
    let mut ledger = record(ctx, &present);
    let mut news = vec![];
    let mut dealt = false;
    for key in &present {
        let Some(seen) = ledger.get_mut(key).filter(|s| !s.told) else {
            continue;
        };
        seen.told = true;
        dealt = true;
        let (source, name) = key.split_once(':').unwrap_or(("", key));
        let blocked = covers(&rules.blocked, source, name);
        // What kaika itself installed is no news.
        let by_kaika = rows.iter().any(|r| {
            r.source == source
                && r.name == name
                && r.managed
                && !r.waiting
                && !browser::is_source(&r.source)
        });
        if blocked {
            news.push(format!("{name} (blocked)"));
        } else if !by_kaika && !covers(&rules.hidden, source, name) {
            news.push(name.to_string());
        }
    }
    if dealt {
        save(ctx, &ledger);
    }
    if news.is_empty() {
        return;
    }
    let shown = news.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
    let more = news.len().saturating_sub(4);
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    let text = format!("New on this Mac: {shown}{more}. See: kaika status");
    let _ = ctx
        .r
        .run(&argv(&["osascript", "-e", &super::outdated::banner(&text)]));
    say(ctx, &text);
}
