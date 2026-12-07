//! `kaika upgrade` and `kaika update`: refresh the indexes, and upgrade packages through their backend or, for vendor
//! downloads, through the recipe's release feed.

use super::adopt::{ADOPTED, cask_for, cask_updates_itself};
use super::rows::{find_installed, live_rows};
use super::run::run_plan;
use super::{Ctx, KErr, KResult, not_adopted, say};
use crate::asset::norm_version;
use crate::backend::{self, Backend, brew::Brew};
use crate::cli::Act;
use crate::direct::Job;
use crate::manifest::{Entry, Manifest};
use crate::plan::{Action, Plan};
use crate::recipe;
use crate::rules::{Rules, covers};
use crate::runner::argv;

/// Refresh Homebrew's indexes (the only backend with a separate index).
pub(super) fn update(ctx: &Ctx) -> KResult {
    if !ctx.r.exists("brew") {
        say(ctx, "nothing to refresh (no brew)");
        return Ok(());
    }
    let code = ctx.r.run_live(&argv(&["brew", "update"]))?;
    if code != 0 {
        return Err(KErr::fail(format!("`brew update` failed (exit {code})")));
    }
    Ok(())
}

/// The newer download for a vendor-installed app, or `None` when the installed one is current. A team ID recorded
/// at install is carried over, so the upgrade must be signed by the same vendor.
pub(super) fn direct_upgrade_job(ctx: &Ctx, e: &Entry, force: bool) -> KResult<Option<Job>> {
    let Some(rec) = recipe::find(&ctx.dirs, &e.name) else {
        return Err(KErr::fail(format!(
            "no recipe for '{}', so kaika cannot check for updates",
            e.name
        )));
    };
    let asset = recipe::latest(ctx.r, &rec)?;
    let same = if asset.version.is_empty() {
        asset.url == e.reference
    } else {
        norm_version(&asset.version) == norm_version(&e.version)
    };
    if same {
        return Ok(None);
    }
    let team = (!e.team_id.is_empty()).then(|| e.team_id.clone());
    Ok(Some(Job::from_asset(&rec, asset, force, true, team)))
}

/// An upgrade must be signed by the vendor that signed the install. When no Team ID was recorded (the install was
/// forced, or the app carried none) there is nothing to compare, so accepting would mean trusting any validly signed
/// developer: that takes `-f`, the user's explicit say-so.
fn require_known_signer(e: &Entry, job: &Job) -> KResult {
    if job.is_signed_kind() && job.expect_team.is_none() && !job.force {
        return Err(KErr {
            code: 3,
            msg: format!(
                "no signing Team ID was recorded for {}, so kaika cannot tell the new download is from the same vendor; \
             pass -f to accept whoever signed it",
                e.name
            ),
        });
    }
    Ok(())
}

/// An adopted app that no recipe covers: it is upgraded through a cask, or not by kaika at all.
pub(super) fn without_recipe(e: &Entry) -> bool {
    e.resolved_by == ADOPTED && recipe_source(&e.update_source).is_none()
}

fn recipe_source(update_source: &str) -> Option<&str> {
    ["recipe:", "appcast:"]
        .iter()
        .find_map(|p| update_source.strip_prefix(p))
}

/// What there is to do about an adopted app without a recipe.
enum Handover {
    Planned,
    /// Its cask leaves upgrading to the app, so Homebrew would add nothing.
    UpdatesItself,
    /// Homebrew could not take it over before.
    Refused,
    NoCask,
}

/// Plan the hand-over of an adopted app to its cask. A cask that was not found at adoption (kaika may have been
/// offline) is looked for again. An app that updates itself, or that Homebrew failed on before, is only handed over
/// when named: with `-f` for the first.
fn hand_to_homebrew(ctx: &Ctx, plan: &mut Plan, e: &Entry, named: bool, force: bool) -> Handover {
    let refused = e.update_source.strip_prefix("kept:");
    if refused.is_some() && !named {
        return Handover::Refused;
    }
    let token = match refused.or_else(|| e.update_source.strip_prefix("cask:")) {
        Some(t) => t.to_string(),
        None => match cask_for(ctx, &e.name, "") {
            Some(t) => t,
            None => return Handover::NoCask,
        },
    };
    if !(named && force) && cask_updates_itself(ctx, &token) {
        return Handover::UpdatesItself;
    }
    plan.actions.push(Action::HandOver {
        name: e.name.clone(),
        token,
    });
    Handover::Planned
}

pub(super) fn upgrade(ctx: &Ctx, names: &[String], all: bool, act: Act) -> KResult {
    if names.is_empty() && !all {
        return Err(KErr::usage("name the packages to upgrade, or pass --all"));
    }
    let mut plan = Plan {
        title: if all {
            "upgrade everything".into()
        } else {
            format!("upgrade {}", names.join(", "))
        },
        actions: vec![],
        warnings: vec![],
        keep_going: all,
    };
    if all {
        plan_everything(ctx, &mut plan, act)?;
    } else {
        for n in names {
            plan_one(ctx, &mut plan, n, act)?;
        }
    }
    // Updates replace whole apps, so what was added to one is noted before and put back after, failed steps or not.
    if !act.dry_run {
        super::additions::keep_up(ctx);
    }
    let ran = run_plan(ctx, plan, act);
    if !act.dry_run {
        super::additions::keep_up(ctx);
    }
    ran?;
    Ok(())
}

/// Every backend's own upgrade-all, then every vendor download whose feed has something newer.
fn plan_everything(ctx: &Ctx, plan: &mut Plan, act: Act) -> KResult {
    let m = Manifest::load(&ctx.dirs)?;
    let rules = Rules::load(&ctx.dirs)?;
    let rows = live_rows(ctx)?;
    let mut brew_casks = vec![];
    if ctx.r.exists("brew") {
        brew_casks = (Brew { cask: true }).outdated(ctx.r);
        brew_casks.retain(|p| !rules.held("cask", &p.name));
        if !brew_casks.is_empty() {
            let named: Vec<String> = brew_casks
                .iter()
                .map(|p| {
                    let now = rows
                        .iter()
                        .find(|r| r.source == "cask" && r.name == p.name)
                        .map(|r| r.version.as_str())
                        .unwrap_or("?");
                    format!("{} {now} -> {}", p.name, p.version)
                })
                .collect();
            plan.warnings.push(format!(
                "casks to upgrade: {}. Homebrew quits a running app while it upgrades it",
                named.join(", ")
            ));
        }
    }
    for b in backend::available(ctx.r) {
        if b.upgrade_argv(None).is_empty() {
            continue;
        }
        let held_rows: Vec<&str> = rows
            .iter()
            .filter(|r| r.source == b.id() && rules.held(&r.source, &r.name))
            .map(|r| r.name.as_str())
            .collect();
        if !b.reports_outdated() {
            // It cannot say what is outdated: ask for everything, unless something is held back.
            if held_rows.is_empty() {
                plan.actions.push(Action::Cmd {
                    argv: b.upgrade_argv(None),
                    admin: b.needs_admin(),
                });
            } else {
                plan.warnings.push(format!(
                    "{}: nothing is upgraded in bulk while {} is held back",
                    b.id(),
                    held_rows.join(", ")
                ));
            }
            continue;
        }
        let (held_back, wanted): (Vec<_>, Vec<_>) = b
            .outdated(ctx.r)
            .into_iter()
            .partition(|p| rules.held(b.id(), &p.name));
        if !held_back.is_empty() {
            plan.warnings.push(format!(
                "{}: {} stays as it is (held back)",
                b.id(),
                held_back
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        // Nothing outdated: no command, so no administrator prompt and no noise from a backend with nothing to do.
        if wanted.is_empty() {
            continue;
        }
        // A bulk upgrade would take the held ones along, so then the others are named one by one.
        if held_rows.is_empty() {
            plan.actions.push(Action::Cmd {
                argv: b.upgrade_argv(None),
                admin: b.needs_admin(),
            });
        } else {
            for p in wanted {
                plan.actions.push(Action::Cmd {
                    argv: b.upgrade_argv(Some(&p.reference)),
                    admin: b.needs_admin(),
                });
            }
        }
    }
    // Homebrew's record can run ahead of the disk (an upgrade that was interrupted, or an app that was put back by
    // hand): `brew upgrade` then sees nothing to do, and only a reinstall brings the app up to what it records.
    let (mut seen, mut ignored) = (vec![], vec![]);
    super::check::apps(ctx, &rows, &mut seen, &mut ignored)?;
    for u in seen.iter().filter(|u| u.note.is_empty()) {
        let Some(token) = u.package.strip_prefix("cask:") else {
            continue;
        };
        if rules.held("cask", token) || brew_casks.iter().any(|p| p.name == token) {
            continue;
        }
        plan.warnings.push(format!(
            "{token}: the app is {} but Homebrew has {} recorded, so it is reinstalled; Homebrew quits it if it is running",
            u.current, u.latest
        ));
        plan.actions.push(Action::Cmd {
            argv: argv(&["brew", "reinstall", "--cask", token]),
            admin: false,
        });
    }
    // Rust toolchains are upgraded by rustup itself.
    let mut toolchains = vec![];
    super::check::rust(ctx, &mut toolchains);
    toolchains.retain(|u| rules.offers(&u.package));
    if !toolchains.is_empty() {
        plan.actions.push(Action::Cmd {
            argv: argv(&["rustup", "update"]),
            admin: false,
        });
    }
    for e in m
        .packages
        .iter()
        .filter(|e| e.source == "direct" && !rules.held("direct", &e.name))
    {
        if without_recipe(e) {
            hand_to_homebrew(ctx, plan, e, false, act.force);
            continue;
        }
        match direct_upgrade_job(ctx, e, act.force) {
            Ok(Some(j)) => match require_known_signer(e, &j) {
                Ok(()) => plan.actions.push(Action::Direct(Box::new(j))),
                Err(err) => plan.warnings.push(format!("{}: {}", e.name, err.msg)),
            },
            Ok(None) => {}
            Err(err) => plan.warnings.push(format!("{}: {}", e.name, err.msg)),
        }
    }
    Ok(())
}

fn plan_one(ctx: &Ctx, plan: &mut Plan, raw: &str, act: Act) -> KResult {
    let row = find_installed(ctx, raw)?;
    let rules = Rules::load(&ctx.dirs)?;
    if !act.force {
        for (list, state, lift) in [
            (&rules.blocked, "blocked", "unblock"),
            (&rules.pinned, "pinned", "unpin"),
        ] {
            if covers(list, &row.source, &row.name) {
                return Err(KErr::fail(format!(
                    "{0} is {state}; `kaika {lift} {0}` lifts that (-f upgrades it anyway)",
                    row.name
                )));
            }
        }
    }
    match row.source.as_str() {
        s if crate::browser::is_source(s) => {
            say(
                ctx,
                &format!("{} is updated by the browser itself", row.name),
            );
            Ok(())
        }
        "system" => {
            say(
                ctx,
                &format!(
                    "{} is updated with macOS or the app it belongs to",
                    row.name
                ),
            );
            Ok(())
        }
        "app" | "tool" => Err(not_adopted(&row.name)),
        "direct" => {
            let m = Manifest::load(&ctx.dirs)?;
            let e = m
                .get("direct", &row.name)
                .cloned()
                .ok_or_else(|| KErr::fail("manifest entry missing"))?;
            if without_recipe(&e) {
                match hand_to_homebrew(ctx, plan, &e, true, act.force) {
                    Handover::Planned | Handover::Refused => {}
                    Handover::UpdatesItself => say(
                        ctx,
                        &format!(
                            "{} updates itself, so kaika leaves that to it (-f hands it to Homebrew anyway)",
                            e.name
                        ),
                    ),
                    Handover::NoCask => say(
                        ctx,
                        &format!(
                            "{}: no update source is known (it may update itself); kaika can still uninstall it",
                            e.name
                        ),
                    ),
                }
                return Ok(());
            }
            match direct_upgrade_job(ctx, &e, act.force)? {
                Some(j) => {
                    require_known_signer(&e, &j)?;
                    plan.actions.push(Action::Direct(Box::new(j)));
                }
                None => say(ctx, &format!("{} is up to date", e.name)),
            }
            Ok(())
        }
        src => {
            if src == "cask" {
                plan.warnings
                    .push(format!("Homebrew quits {} if it is running", row.name));
            }
            let b = backend::by_id(src).ok_or_else(|| KErr::fail("unknown backend"))?;
            plan.actions.push(Action::Cmd {
                argv: b.upgrade_argv(Some(&row.reference)),
                admin: b.needs_admin(),
            });
            Ok(())
        }
    }
}
