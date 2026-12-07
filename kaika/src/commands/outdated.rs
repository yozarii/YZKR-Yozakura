//! `kaika outdated`, and the daily check behind `outdated --notify`.
//!
//! Like macOS Software Update the daily check only suggests: it refreshes the indexes and, when the set of available
//! updates is new since the last notice, posts one notification ("Run: kaika upgrade --all"). It never installs.

use super::check;
use super::rows::{Row, Scan, live_rows, rows_from};
use super::saved::{self, Update};
use super::upgrade::{direct_upgrade_job_with, update, without_recipe};
use super::{Ctx, KResult, say};
use crate::backend;
use crate::manifest::Manifest;
use crate::paths::write_atomic;
use crate::recipe;
use crate::rules::Rules;
use crate::runner::argv;
use sha2::{Digest, Sha256};

/// Every package with a newer version, and a warning for each vendor-site app whose release feed could not be read
/// (silence there would read as "up to date").
pub(super) fn current_updates(ctx: &Ctx, current: &[Row]) -> KResult<(Vec<Update>, Vec<String>)> {
    let backends = backend::available(ctx.r);
    let r = ctx.r;
    let backend_outdated: Vec<(&'static str, Vec<backend::Pkg>)> = std::thread::scope(|s| {
        let handles: Vec<_> = backends
            .iter()
            .filter(|b| b.reports_outdated())
            .map(|b| s.spawn(move || (b.id(), b.outdated(r))))
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let mut lines = vec![];
    for (id, pkgs) in backend_outdated {
        for p in pkgs {
            let cur = current
                .iter()
                .find(|r| r.source == id && r.name == p.name)
                .map(|r| r.version.clone())
                .unwrap_or_default();
            lines.push(Update {
                package: format!("{id}:{}", p.name),
                recorded: cur.clone(),
                current: cur,
                latest: p.version,
                note: String::new(),
            });
        }
    }
    let m = Manifest::load(&ctx.dirs)?;
    let recipes = recipe::all(&ctx.dirs);
    let mut warnings = vec![];
    for e in m
        .packages
        .iter()
        .filter(|e| e.source == "direct" && !without_recipe(e))
    {
        match direct_upgrade_job_with(ctx, e, false, &recipes) {
            Ok(Some(j)) => lines.push(Update {
                package: format!("direct:{}", e.name),
                recorded: e.version.clone(),
                note: String::new(),
                current: e.version.clone(),
                latest: if j.version.is_empty() {
                    "newer build".into()
                } else {
                    j.version
                },
            }),
            Ok(None) => {}
            Err(err) => warnings.push(format!(
                "{}: could not check for updates ({})",
                e.name, err.msg
            )),
        }
    }
    check::apps(ctx, current, &mut lines, &mut warnings)?;
    check::app_store(ctx, current, &mut lines);
    check::rust(ctx, &mut lines);
    lines.sort_by(|a, b| a.package.cmp(&b.package));
    Ok((lines, warnings))
}

/// One update as a line.
pub(super) fn update_line(u: &Update) -> String {
    let current = if u.current.is_empty() {
        "?"
    } else {
        &u.current
    };
    let note = if u.note.is_empty() {
        String::new()
    } else {
        format!("  ({})", u.note)
    };
    format!("{}  {current} -> {}{note}", u.package, u.latest)
}

pub(super) fn outdated(
    ctx: &Ctx,
    notify: bool,
    fresh: bool,
    saved_seen: Option<saved::Seen>,
    saved_updates: Option<saved::Updates>,
    scanned: Option<Scan>,
) -> KResult {
    if notify {
        return outdated_notify(ctx, scanned);
    }
    // While watching (unless --fresh or --json), answer from what was saved.
    let kept = if ctx.json || fresh {
        None
    } else {
        saved_updates.zip(saved_seen)
    };
    let (lines, warnings, as_of) = match kept {
        Some((u, seen)) => {
            saved::refresh_later(ctx);
            let rows = rows_from(ctx, &seen.scan)?;
            (u.still(&rows), u.warnings.clone(), Some(u.at))
        }
        None => {
            let rows = match scanned {
                Some(s) => rows_from(ctx, &s)?,
                None => live_rows(ctx)?,
            };
            let (lines, warnings) = current_updates(ctx, &rows)?;
            saved::keep_updates(ctx, &lines, &warnings);
            (lines, warnings, None)
        }
    };
    let lines = offered(ctx, lines)?;
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string(&lines).map_err(anyhow::Error::from)?
        );
    } else if lines.is_empty() {
        say(ctx, "everything is up to date");
    } else {
        for u in &lines {
            say(ctx, &update_line(u));
        }
    }
    if let Some(at) = as_of {
        say(ctx, &saved::as_of(at));
    }
    Ok(())
}

/// Without what is hidden, pinned or blocked.
fn offered(ctx: &Ctx, mut updates: Vec<Update>) -> KResult<Vec<Update>> {
    let rules = Rules::load(&ctx.dirs)?;
    updates.retain(|u| rules.offers(&u.package));
    Ok(updates)
}

fn outdated_notify(ctx: &Ctx, scanned: Option<Scan>) -> KResult {
    update(ctx)?;
    let rows = match scanned {
        Some(s) => rows_from(ctx, &s)?,
        None => live_rows(ctx)?,
    };
    let (lines, warnings) = current_updates(ctx, &rows)?;
    saved::keep_updates(ctx, &lines, &warnings);
    let lines = offered(ctx, lines)?;
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    let seen = ctx.dirs.root.join("notified");
    let now: Vec<String> = lines
        .iter()
        .map(|u| format!("{}={}", u.package, u.latest))
        .collect();
    let fingerprint = fingerprint(&now);
    if lines.is_empty() {
        let _ = std::fs::remove_file(&seen); // up to date: the next batch of updates is news again
        say(ctx, "everything is up to date");
        return Ok(());
    }
    if std::fs::read_to_string(&seen).is_ok_and(|t| t.trim() == fingerprint) {
        say(
            ctx,
            &format!("{} update(s) available, already notified", lines.len()),
        );
        return Ok(());
    }
    let names: Vec<&str> = lines.iter().map(|u| u.package.as_str()).collect();
    let script = notification_script(&names);
    let _ = ctx.r.run(&argv(&["osascript", "-e", &script]));
    write_atomic(&seen, fingerprint.as_bytes()).map_err(anyhow::Error::from)?;
    say(
        ctx,
        &format!(
            "{} update(s) available; notified. Run: kaika upgrade --all",
            lines.len()
        ),
    );
    Ok(())
}

/// A short stable fingerprint of the set of available updates, so the same set is announced only once.
fn fingerprint(items: &[String]) -> String {
    let mut v: Vec<&String> = items.iter().collect();
    v.sort();
    let mut h = Sha256::new();
    for i in v {
        h.update(i.as_bytes());
        h.update([0]);
    }
    h.finalize()
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn applescript_string(s: &str) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control()).collect();
    format!("\"{}\"", clean.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The AppleScript that posts the banner. Package names come from outside, so they are escaped as data.
fn notification_script(names: &[&str]) -> String {
    let shown: Vec<&str> = names.iter().take(3).copied().collect();
    let more = if names.len() > 3 {
        format!(" and {} more", names.len() - 3)
    } else {
        String::new()
    };
    let body = format!(
        "{} update{} available: {}{more}. Run: kaika upgrade --all",
        names.len(),
        if names.len() == 1 { "" } else { "s" },
        shown.join(", ")
    );
    banner(&body)
}

/// The AppleScript for a notification saying `body`.
pub(super) fn banner(body: &str) -> String {
    format!(
        "display notification {} with title \"kaika\"",
        applescript_string(body)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_updates_have_the_same_fingerprint_in_any_order_and_new_ones_differ() {
        let a = fingerprint(&["brew:jq=1.8".into(), "cask:zen=2".into()]);
        assert_eq!(a, fingerprint(&["cask:zen=2".into(), "brew:jq=1.8".into()]));
        assert_ne!(a, fingerprint(&["brew:jq=1.9".into(), "cask:zen=2".into()]));
    }

    #[test]
    fn the_notification_names_a_few_packages_and_cannot_be_broken_by_a_name() {
        let s = notification_script(&["brew:jq", "cask:zen", "npm:x", "uv:y"]);
        assert!(
            s.starts_with("display notification \"4 updates available: brew:jq, cask:zen, npm:x and 1 more. Run: kaika upgrade --all\" with title"),
            "{s}"
        );
        let s = notification_script(&["evil\" & (do shell script \"x\") & \""]);
        let bare = s
            .char_indices()
            .filter(|(i, c)| *c == '"' && !s[..*i].ends_with('\\'))
            .count();
        assert_eq!(
            bare, 4,
            "only the body's and the title's own quotes are bare: {s}"
        );
        assert!(notification_script(&["a"]).contains("1 update available"));
    }
}
