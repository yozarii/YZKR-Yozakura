//! `kaika uninstall`: remove packages through their own backend, or move a vendor download or browser add-on to the
//! Trash.

use super::addons;
use super::rows::find_installed;
use super::run::run_plan;
use super::{Ctx, KErr, KResult};
use crate::backend;
use crate::browser;
use crate::cli::Act;
use crate::manifest::Manifest;
use crate::plan::{Action, Plan};

pub(super) fn uninstall(ctx: &Ctx, names: &[String], zap: bool, act: Act) -> KResult {
    let m = Manifest::load(&ctx.dirs)?;
    let mut plan = Plan {
        title: format!("uninstall {}", names.join(", ")),
        actions: vec![],
        warnings: vec![],
    };
    let mut addons_found = vec![];
    let mut by_hand = vec![];
    for n in names {
        let row = find_installed(ctx, n)?;
        match row.source.as_str() {
            "app" => {
                return Err(KErr::fail(format!(
                    "{} is managed by hand; kaika only lists it",
                    row.name
                )));
            }
            "system" => {
                return Err(KErr::fail(format!(
                    "{} is part of macOS or of another app and is not removed on its own",
                    row.name
                )));
            }
            src if browser::is_source(src) => {
                let places = browser::places(&ctx.dirs.home, src, &row.reference);
                if places.is_empty() {
                    by_hand.push(row);
                } else {
                    addons_found.push(Action::RemoveAddon {
                        source: src.into(),
                        id: row.reference,
                        name: row.name,
                        places,
                    });
                }
            }
            "direct" => {
                let entry = m
                    .get("direct", &row.name)
                    .cloned()
                    .ok_or_else(|| KErr::fail("manifest entry missing"))?;
                plan.actions.push(Action::RemoveDirect { entry, zap });
            }
            src => {
                let b = backend::by_id(src).ok_or_else(|| KErr::fail("unknown backend"))?;
                plan.actions.push(Action::Cmd {
                    argv: b.uninstall_argv(&row.reference, zap),
                    admin: b.needs_admin(),
                });
                plan.actions.push(Action::Unrecord {
                    source: src.into(),
                    name: row.name.clone(),
                });
                if zap && src != "cask" {
                    plan.warnings.push(format!(
                        "--zap only applies to casks and direct installs; ignored for {src}:{}",
                        row.name
                    ));
                }
            }
        }
    }
    add_addons(ctx, &mut plan, addons_found);
    if !plan.is_empty() && !run_plan(ctx, plan, act)? && !act.dry_run {
        return Ok(());
    }
    for row in by_hand {
        addons::in_browser(ctx, &row.source, &row.name, &row.reference, act)?;
    }
    Ok(())
}

/// Browser add-ons go into the plan between quitting whichever browsers are open and opening them again.
fn add_addons(ctx: &Ctx, plan: &mut Plan, found: Vec<Action>) {
    let mut open: Vec<&'static str> = vec![];
    for a in &found {
        if let Action::RemoveAddon { places, .. } = a {
            for p in places {
                if !open.contains(&p.browser) && addons::running(ctx, p.browser) {
                    open.push(p.browser);
                }
            }
        }
    }
    plan.actions
        .extend(open.iter().map(|browser| Action::Quit { browser }));
    plan.actions.extend(found);
    plan.actions
        .extend(open.iter().map(|browser| Action::Reopen { browser }));
}
