//! `kaika status`: how much is installed, what has updates, and what kaika has not adopted yet.

use super::outdated::{current_updates, update_line};
use super::rows::{Known, Row};
use super::saved::{self, Update};
use super::{Ctx, KResult, say, step};
use crate::browser;
use crate::net;

const EDITORS: [&str; 3] = ["vscode", "cursor", "windsurf"];

/// The updates, their warnings and when they were checked; or why there is nothing to say about them.
type Found = Result<(Vec<Update>, Vec<String>, Option<u64>), &'static str>;

/// Apps, command-line tools and add-ons among `rows`.
fn counts(rows: &[Row]) -> (usize, usize, usize) {
    let addons = rows
        .iter()
        .filter(|r| browser::is_source(&r.source) || EDITORS.contains(&r.source.as_str()))
        .count();
    let apps = rows.iter().filter(|r| r.is_app()).count();
    (apps, rows.len() - apps - addons, addons)
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

pub(super) fn status(ctx: &Ctx, known: Known) -> KResult {
    let rows = &known.rows;
    // While watching, only what was saved; otherwise look now, if there is a network to look over.
    let found: Found = if saved::watching(ctx) {
        match saved::updates(ctx) {
            Some(u) => Ok((u.still(rows), u.warnings.clone(), Some(u.at))),
            None => Err("being checked in the background; ask again in a moment"),
        }
    } else if net::online(ctx.r) {
        let (items, warnings) = current_updates(ctx, rows)?;
        Ok((items, warnings, None))
    } else {
        Err("not checked: offline")
    };
    if saved::watching(ctx) && known.as_of.is_none() {
        saved::refresh_later(ctx);
    }
    let (apps, tools, addons) = counts(rows);
    let loose: Vec<&Row> = rows.iter().filter(|r| !r.managed).collect();
    if ctx.json {
        let (updates, checked_at) = match &found {
            Ok((items, _, at)) => (serde_json::json!(items), *at),
            Err(_) => (serde_json::Value::Null, None),
        };
        let v = serde_json::json!({
            "installed": { "total": rows.len(), "apps": apps, "tools": tools, "addons": addons },
            "updates": updates,
            "needs_adopting": loose.iter().map(|r| format!("{}:{}", r.source, r.name)).collect::<Vec<_>>(),
            "checked_at": checked_at,
        });
        println!("{v}");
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
            step(ctx, &format!("Updates ({})", items.len()));
            for u in items {
                say(ctx, &format!("    {}", update_line(u)));
            }
            if !items.is_empty() {
                say(ctx, "    `kaika upgrade --all` installs them.");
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
    step(ctx, &format!("Needs adopting ({})", loose.len()));
    for r in &loose {
        say(ctx, &format!("    {}:{}", r.source, r.name));
    }
    if !loose.is_empty() {
        say(
            ctx,
            "    `kaika adopt <name>` or `kaika adopt --all` takes them in.",
        );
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
