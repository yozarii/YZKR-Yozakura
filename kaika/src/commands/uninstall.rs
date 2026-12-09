//! `kaika uninstall`: remove packages through their own backend, or move a vendor download or browser add-on to the
//! Trash.

use super::addons;
use super::rows::{Scan, find_in_rows, live_rows, rows_from};
use super::run::run_plan;
use super::{Ctx, KErr, KResult, not_adopted};
use crate::backend;
use crate::browser;
use crate::cli::Act;
use crate::manifest::Manifest;
use crate::plan::{Action, Plan};

pub(super) fn uninstall(
    ctx: &Ctx,
    names: &[String],
    zap: bool,
    act: Act,
    scanned: Option<Scan>,
) -> KResult {
    let m = Manifest::load(&ctx.dirs)?;
    let rows = match scanned {
        Some(s) => rows_from(ctx, &s)?,
        None => live_rows(ctx)?,
    };
    let mut plan = Plan {
        title: format!("uninstall {}", names.join(", ")),
        actions: vec![],
        warnings: vec![],
        keep_going: false,
    };
    let effective_zap = zap || ctx.cfg.zap_by_default_enabled();
    let mut addons_found = vec![];
    let mut by_hand = vec![];
    for n in names {
        let row = find_in_rows(&rows, n)?;
        match row.source.as_str() {
            "app" | "tool" => return Err(not_adopted(&row.name)),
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
                if act.force
                    && !entry.path.is_empty()
                    && !std::path::Path::new(&entry.path).exists()
                {
                    plan.warnings.push(format!(
                        "{}: {} is already gone; removing manifest entry only (-f)",
                        entry.name, entry.path
                    ));
                    plan.actions.push(Action::Unrecord {
                        source: "direct".into(),
                        name: entry.name,
                    });
                } else {
                    plan.actions.push(Action::RemoveDirect {
                        entry,
                        zap: effective_zap,
                    });
                }
            }
            src => {
                let b = backend::by_id(src).ok_or_else(|| KErr::fail("unknown backend"))?;
                let argv = backend::pip::adapt_argv(
                    ctx.r,
                    b.uninstall_argv(&row.reference, effective_zap),
                );
                plan.actions.push(Action::Cmd {
                    argv,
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
    let browsers: Vec<&str> = addons_found
        .iter()
        .filter_map(|a| match a {
            Action::RemoveAddon { places, .. } => Some(places),
            _ => None,
        })
        .flatten()
        .map(|p| p.browser)
        .collect();
    addons::plan_around(ctx, &mut plan, &browsers, addons_found);
    if !plan.is_empty() && !run_plan(ctx, plan, act)? && !act.dry_run {
        return Ok(());
    }
    for row in by_hand {
        addons::in_browser(ctx, &row.source, &row.name, &row.reference, act)?;
    }
    Ok(())
}
