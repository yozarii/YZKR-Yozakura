//! What is installed, from every source: the rows behind `list`, `info`, `uninstall` and `upgrade`.

use super::{Ctx, KErr, KResult, lock, say, step};
use crate::backend::{self, Pkg, app};
use crate::browser;
use crate::groups;
use crate::manifest::Manifest;
use crate::runner::argv;
use crate::select;
use crate::ui;
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// One installed package, as `kaika list` shows it.
#[derive(Serialize, Clone, Debug)]
pub(super) struct Row {
    /// Backend id (`brew`, `cask`, `npm`, `uv`, `mas`), `direct` for vendor downloads, or `app` for an app nobody manages.
    pub source: String,
    pub name: String,
    pub version: String,
    /// What the backend wants to be told to act on it (an App Store id, otherwise the name).
    pub reference: String,
    /// Whether kaika's manifest knows it.
    pub managed: bool,
}

/// Every backend's installed packages, kaika's vendor downloads, and the apps in the applications folder that
/// nothing above owns, sorted by source and name.
pub(super) fn live_rows(ctx: &Ctx) -> KResult<Vec<Row>> {
    rows_from(ctx, &scan(ctx))
}

/// What each available backend reports as installed, by backend id. This is the slow part of listing.
pub(super) type Scan = Vec<(&'static str, Vec<Pkg>)>;

/// Ask every available package manager what is installed, all at the same time.
pub(super) fn scan(ctx: &Ctx) -> Scan {
    let r = ctx.r;
    let backends = backend::available(r);
    std::thread::scope(|s| {
        let asked: Vec<_> = backends
            .iter()
            .map(|b| s.spawn(move || (b.id(), b.installed(r))))
            .collect();
        asked
            .into_iter()
            .map(|t| t.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    })
}

/// `live_rows` from a scan already made. The records are read now, so what was adopted since the scan counts.
pub(super) fn rows_from(ctx: &Ctx, scan: &Scan) -> KResult<Vec<Row>> {
    let m = Manifest::load(&ctx.dirs)?;
    let mut rows = vec![];
    let mut owned: HashSet<String> = HashSet::new();
    for (id, packages) in scan {
        for p in packages {
            if *id == "cask" {
                owned.insert(app::norm(&p.name));
            }
            rows.push(Row {
                source: (*id).into(),
                managed: m.get(id, &p.name).is_some(),
                name: p.name.clone(),
                version: p.version.clone(),
                reference: p.reference.clone(),
            });
        }
    }
    for e in m
        .packages
        .iter()
        .filter(|e| e.source == "direct" || e.source == "system")
    {
        owned.insert(app::norm(&e.name));
        if let Some(stem) = Path::new(&e.path).file_stem() {
            owned.insert(app::norm(&stem.to_string_lossy()));
        }
        rows.push(Row {
            source: e.source.clone(),
            name: e.name.clone(),
            version: e.version.clone(),
            reference: e.reference.clone(),
            managed: true,
        });
    }
    let from_store = rows.iter().any(|r| r.source == "mas");
    for dir in app_folders(ctx) {
        for a in app::unowned(&dir, &owned) {
            let path = dir.join(format!("{a}.app"));
            // An App Store app is already listed under `mas`, often with a longer name.
            if from_store && path.join("Contents/_MASReceipt/receipt").exists() {
                continue;
            }
            rows.push(Row {
                source: "app".into(),
                name: a,
                version: String::new(),
                reference: path.to_string_lossy().into_owned(),
                managed: false,
            });
        }
    }
    for a in browser::addons(&ctx.dirs.home) {
        rows.push(Row {
            source: a.source.into(),
            name: a.name,
            version: a.version,
            reference: a.id,
            managed: true,
        });
    }
    rows.sort_by(|a, b| {
        (&a.source, a.name.to_lowercase()).cmp(&(&b.source, b.name.to_lowercase()))
    });
    Ok(rows)
}

/// The applications folders and the folders directly inside them, where people sort their apps.
pub(super) fn app_folders(ctx: &Ctx) -> Vec<PathBuf> {
    let mut v = vec![];
    for top in [ctx.dirs.apps.clone(), ctx.dirs.home.join("Applications")] {
        let mut inside: Vec<PathBuf> = std::fs::read_dir(&top)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.extension().is_none_or(|x| x != "app"))
            .collect();
        inside.sort();
        v.push(top);
        v.append(&mut inside);
    }
    v
}

/// On a terminal the list is grouped and laid out in columns; in a pipe it stays one table row per package.
pub(super) fn list(ctx: &Ctx, wanted: &[String], all: bool, scanned: Option<Scan>) -> KResult {
    let rows = rows_from(ctx, &scanned.unwrap_or_else(|| scan(ctx)))?;
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string(&rows).map_err(anyhow::Error::from)?
        );
        return Ok(());
    }
    let width = ui::width();
    if width.is_none() && wanted.is_empty() {
        table(&rows.iter().collect::<Vec<_>>(), None);
        return Ok(());
    }
    grouped(ctx, &rows, &wanted.join(" "), all, width.unwrap_or(80))
}

/// Columns as wide as their contents need; at a known terminal width a long name is cut short to keep the row on
/// one line.
fn table(rows: &[&Row], width: Option<usize>) {
    let longest =
        |f: fn(&Row) -> &str| rows.iter().map(|r| f(r).chars().count()).max().unwrap_or(0);
    let version = (longest(|r| &r.version) + 2).max(16);
    let mut name = (longest(|r| &r.name) + 2).max(34);
    if let Some(w) = width {
        // 8 for the source, 5 for the last column.
        let fitted = (longest(|r| &r.version) + 2).max(9);
        if 8 + name + version + 5 > w {
            name = name.min(w.saturating_sub(8 + fitted + 5)).max(16);
            return lines(rows, name, fitted);
        }
    }
    lines(rows, name, version);
}

fn lines(rows: &[&Row], name: usize, version: usize) {
    println!(
        "{:<8}{:<name$}{:<version$}KAIKA",
        "SOURCE", "NAME", "VERSION"
    );
    for r in rows {
        let mut n = r.name.clone();
        if n.chars().count() + 1 > name {
            n = n.chars().take(name - 2).collect::<String>() + "…";
        }
        let line = format!(
            "{:<8}{n:<name$}{:<version$}{}",
            r.source,
            r.version,
            if r.managed { "yes" } else { "" }
        );
        println!("{}", line.trim_end());
    }
}

fn grouped(ctx: &Ctx, rows: &[Row], wanted: &str, all: bool, width: usize) -> KResult {
    let items = items(rows);
    let decider = ctx.cfg.models_enabled().then_some(ctx.decider);
    let assigned = groups::assign(&ctx.dirs, decider, &items);
    let of = assigned.groups;
    if assigned.pending > 0 {
        group_in_background(ctx);
    }
    let members = |g: &str| -> Vec<&Row> {
        let mut v: Vec<&Row> = rows
            .iter()
            .zip(&of)
            .filter(|(_, of)| **of == g)
            .map(|(r, _)| r)
            .collect();
        v.sort_by_key(|r| r.name.to_lowercase());
        v
    };
    if !wanted.is_empty() {
        let w = crate::select::norm(wanted);
        let found: Vec<&str> = groups::order()
            .into_iter()
            .filter(|g| crate::select::norm(g).contains(&w) && !members(g).is_empty())
            .collect();
        if found.is_empty() {
            let hint = if assigned.pending > 0 {
                "new items are still being grouped; try again in a moment"
            } else {
                "see `kaika list`"
            };
            return Err(KErr::fail(format!("no group called '{wanted}' ({hint})")));
        }
        for g in found {
            step(ctx, g);
            table(&members(g), Some(width));
        }
        return Ok(());
    }
    let mut folded = vec![];
    for g in groups::order() {
        let m = members(g);
        if m.is_empty() {
            continue;
        }
        if groups::folded(g) && !all {
            folded.push(format!("{g} ({})", m.len()));
            continue;
        }
        let names: Vec<String> = m
            .iter()
            .map(|r| {
                if m.iter().filter(|o| o.name == r.name).count() > 1 {
                    format!("{} ({})", r.name, r.source)
                } else {
                    r.name.clone()
                }
            })
            .collect();
        step(ctx, &format!("{g} ({})", m.len()));
        print!("{}", ui::columns(&names, width));
    }
    if !folded.is_empty() {
        step(ctx, "Folded");
        print!("{}", ui::columns(&folded, width));
    }
    say(
        ctx,
        "\n`kaika list <group>` shows versions and sources, `kaika list --all` opens every group.",
    );
    if let Some(why) = assigned.why {
        say(ctx, &format!("Grouped by source only: {why}"));
    } else if assigned.pending > 0 {
        let items = match assigned.pending {
            1 => "1 new item in the background; it moves".into(),
            n => format!("{n} new items in the background; they move"),
        };
        say(ctx, &format!("Grouping {items} into place next time."));
    }
    Ok(())
}

/// Start `kaika regroup` and leave it running: Gemini may take half a minute, and the list does not wait.
fn group_in_background(ctx: &Ctx) {
    if let Ok(me) = std::env::current_exe() {
        // Without it the list is still complete; the next one tries again.
        let _ = ctx.r.start(&argv(&[&me.to_string_lossy(), "regroup"]));
    }
}

/// `kaika regroup`: ask for the groups of what has none yet. One at a time is enough.
pub(super) fn regroup(ctx: &Ctx) -> KResult {
    if !ctx.cfg.models_enabled() {
        return Ok(());
    }
    let Some(_alone) = lock::grouping(ctx)? else {
        return Ok(());
    };
    let items = items(&live_rows(ctx)?);
    groups::learn(&ctx.dirs, ctx.decider, &items);
    Ok(())
}

/// The rows as grouping knows them: source and name.
fn items(rows: &[Row]) -> Vec<(String, String)> {
    rows.iter()
        .map(|r| (r.source.clone(), r.name.clone()))
        .collect()
}

/// The one installed package that `raw` (`name` or `source:name`) names; an error when none or several do.
pub(super) fn find_installed(ctx: &Ctx, raw: &str) -> KResult<Row> {
    let t = select::parse_target(raw).map_err(KErr::usage)?;
    let mut found: Vec<Row> = live_rows(ctx)?
        .into_iter()
        .filter(|r| {
            r.name.eq_ignore_ascii_case(&t.name)
                && t.source.as_deref().is_none_or(|s| s == r.source)
        })
        .collect();
    match found.len() {
        0 => Err(KErr::fail(format!(
            "'{}' is not installed (see `kaika list`)",
            t.name
        ))),
        1 => Ok(found.remove(0)),
        _ => Err(KErr::usage(format!(
            "'{}' is installed from several sources ({}); use source:name",
            t.name,
            found
                .iter()
                .map(|r| r.source.clone())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}
