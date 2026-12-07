//! `kaika hide`, `pin` and `block`, and their opposites: what the user does not want listed, upgraded or installed.

use super::rows::{Row, live_rows};
use super::{Ctx, KErr, KResult, say};
use crate::cli::Hold;
use crate::rules::{Rules, names};
use crate::runner::argv;
use serde_json::json;

fn list_of(rules: &mut Rules, hold: Hold) -> &mut std::collections::BTreeSet<String> {
    match hold {
        Hold::Hide => &mut rules.hidden,
        Hold::Pin => &mut rules.pinned,
        Hold::Block => &mut rules.blocked,
    }
}

fn word(hold: Hold) -> &'static str {
    match hold {
        Hold::Hide => "hidden",
        Hold::Pin => "pinned",
        Hold::Block => "blocked",
    }
}

/// With names, put them on the list; without, show it.
pub(super) fn add(ctx: &Ctx, hold: Hold, wanted: &[String]) -> KResult {
    let mut rules = Rules::load(&ctx.dirs)?;
    if wanted.is_empty() {
        let list = list_of(&mut rules, hold);
        if ctx.json {
            let items: Vec<&String> = list.iter().collect();
            println!("{}", json!({ word(hold): items }));
            return Ok(());
        }
        if list.is_empty() {
            say(ctx, &format!("nothing is {}", word(hold)));
        }
        for e in list.iter() {
            say(ctx, e);
        }
        return Ok(());
    }
    let _held = super::lock::wait(ctx)?;
    let mut rules = Rules::load(&ctx.dirs)?;
    let rows = live_rows(ctx)?;
    let mut found = vec![];
    for name in wanted {
        let here: Vec<&Row> = rows
            .iter()
            .filter(|r| names(name, &r.source, &r.name))
            .collect();
        // What is not installed can still be blocked, and a Rust toolchain is not a row.
        if here.is_empty() && hold != Hold::Block && !name.starts_with("rustup:") {
            return Err(KErr::fail(format!(
                "'{name}' is not installed (see `kaika list --all`)"
            )));
        }
        found.push((name, here));
    }
    for (name, _) in &found {
        list_of(&mut rules, hold).insert((*name).clone());
    }
    rules.save(&ctx.dirs)?;
    for (name, here) in found {
        match hold {
            Hold::Hide => say(
                ctx,
                &format!("{name} is hidden; `kaika unhide {name}` shows it again"),
            ),
            Hold::Pin => {
                homebrew(ctx, "pin", &here)?;
                say(
                    ctx,
                    &format!(
                        "{name} is pinned: kaika offers and runs no updates for it (an app that updates itself still can)"
                    ),
                );
            }
            Hold::Block => {
                say(
                    ctx,
                    &format!(
                        "{name} is blocked: kaika will not install or upgrade it, and tells you if it appears. This does not stop an app from being opened"
                    ),
                );
                if !here.is_empty() {
                    say(
                        ctx,
                        &format!("{name} is installed; `kaika uninstall {name}` removes it"),
                    );
                }
            }
        }
    }
    if ctx.json {
        println!("{}", json!({ "added": wanted, "hold": word(hold) }));
    }
    Ok(())
}

pub(super) fn remove(ctx: &Ctx, hold: Hold, wanted: &[String]) -> KResult {
    let _held = super::lock::wait(ctx)?;
    let mut rules = Rules::load(&ctx.dirs)?;
    for name in wanted {
        let list = list_of(&mut rules, hold);
        let before = list.len();
        list.retain(|e| !e.eq_ignore_ascii_case(name));
        if list.len() == before {
            return Err(KErr::fail(format!("'{name}' is not {}", word(hold))));
        }
    }
    rules.save(&ctx.dirs)?;
    let rows = if hold == Hold::Pin {
        Some(live_rows(ctx)?)
    } else {
        None
    };
    for name in wanted {
        if let Some(rows) = &rows {
            let here: Vec<&Row> = rows
                .iter()
                .filter(|r| names(name, &r.source, &r.name))
                .collect();
            homebrew(ctx, "unpin", &here)?;
        }
        say(ctx, &format!("{name} is no longer {}", word(hold)));
    }
    if ctx.json {
        println!("{}", json!({ "removed": wanted, "hold": word(hold) }));
    }
    Ok(())
}

/// Homebrew keeps pins of its own, which also hold when `brew upgrade` is run by hand.
fn homebrew(ctx: &Ctx, verb: &str, rows: &[&Row]) -> KResult {
    for r in rows {
        let kind = match r.source.as_str() {
            "brew" => "--formula",
            "cask" => "--cask",
            _ => continue,
        };
        let code = ctx.r.run_live(&argv(&["brew", verb, kind, &r.name]))?;
        if code != 0 {
            say(
                ctx,
                &format!(
                    "warning: `brew {verb} {kind} {}` failed (exit {code})",
                    r.name
                ),
            );
        }
    }
    Ok(())
}
