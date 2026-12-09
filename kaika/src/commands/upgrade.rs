//! `kaika upgrade`, `kaika reinstall`, and `kaika update`: refresh the indexes, upgrade or reinstall packages
//! through their backend or, for vendor downloads, through the recipe's release feed.

use super::adopt::{ADOPTED, cask_for, cask_updates_itself};
use super::check::{ElectronUpdate, electron_update};
use super::rows::{Row, Scan, find_in_rows, live_rows, rows_from};
use super::run::run_plan_around;
use super::{Ctx, KErr, KResult, not_adopted, restart, say};
use crate::asset::norm_version;
use crate::backend::{self, Pkg};
use crate::cli::Act;
use crate::direct::Job;
use crate::manifest::{Entry, Manifest};
use crate::paths::InfoPlist;
use crate::plan::{Action, Plan};
use crate::recipe::{self, Asset, Recipe};
use crate::rules::{Rules, covers};
use crate::runner::argv;
use crate::select::norm;
use std::collections::HashMap;
use std::path::Path;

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
pub(super) fn direct_upgrade_job_with(
    ctx: &Ctx,
    e: &Entry,
    force: bool,
    recipes: &[Recipe],
) -> KResult<Option<Job>> {
    let Some(rec) = recipes
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(&e.name))
    else {
        return Err(KErr::fail(format!(
            "no recipe for '{}', so kaika cannot check for updates",
            e.name
        )));
    };
    // A recipe that is only a fixed download link cannot learn of a newer build; the app's own declared feed can.
    let declared = rec
        .is_fixed_url()
        .then(|| declared_recipe(ctx, e, rec))
        .flatten();
    let rec = declared.as_ref().unwrap_or(rec);
    let asset = recipe::latest(ctx.r, rec)?;
    let same = if asset.version.is_empty() {
        asset.url == e.reference
    } else {
        norm_version(&asset.version) == norm_version(&e.version)
    };
    if same {
        return Ok(None);
    }
    let team = (!e.team_id.is_empty()).then(|| e.team_id.clone());
    Ok(Some(Job::from_asset(rec, asset, force, true, team)))
}

/// The recipe the installed app itself declares: its Sparkle appcast, or its electron-updater feed. Carries over the
/// name, bundle name and signer pinned by `base`.
fn declared_recipe(ctx: &Ctx, e: &Entry, base: &Recipe) -> Option<Recipe> {
    let path = Path::new(&e.path);
    let plist = InfoPlist::read(ctx.r, path);
    let mut rec = Recipe {
        name: base.name.clone(),
        app: base.app.clone(),
        team_id: base.team_id.clone(),
        asset_pattern: base.asset_pattern.clone(),
        ..Default::default()
    };
    let feed = plist.get("SUFeedURL");
    if feed.starts_with("https://") {
        rec.appcast = Some(feed.to_string());
        return Some(rec);
    }
    match electron_update(path)? {
        ElectronUpdate::GitHub { owner, repo } => rec.github = Some(format!("{owner}/{repo}")),
        ElectronUpdate::Generic { url, channel } => {
            rec.electron = Some(url);
            rec.channel = Some(channel);
        }
    }
    Some(rec)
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
    e.resolved_by == ADOPTED && !e.has_recipe_source()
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
/// when named (`force_self_updating` overrides the self-updating check).
fn hand_to_homebrew(
    ctx: &Ctx,
    plan: &mut Plan,
    e: &Entry,
    named: bool,
    force_self_updating: bool,
) -> Handover {
    let refused = e.update_source.strip_prefix("kept:");
    if refused.is_some() && !named {
        return Handover::Refused;
    }
    let token = match e.cask_token() {
        Some(t) => t.to_string(),
        None => match cask_for(ctx, &e.name, "") {
            Some(t) => t,
            None => return Handover::NoCask,
        },
    };
    if !force_self_updating && cask_updates_itself(ctx, &token) {
        return Handover::UpdatesItself;
    }
    plan.actions.push(Action::HandOver {
        name: e.name.clone(),
        token,
    });
    Handover::Planned
}

/// Whether the plan upgrades any macOS `.app` bundles (casks, App Store, direct apps, or cask handovers).
fn plan_touches_apps(plan: &Plan) -> bool {
    plan.actions.iter().any(|a| match a {
        Action::HandOver { .. } => true,
        Action::Direct(j) => j.is_signed_kind(),
        Action::Cmd { argv, .. } => {
            let is_cask = argv.first().map(String::as_str) == Some("brew")
                && argv.iter().any(|x| x == "--cask");
            let is_mas = backend::mas::is_mas(argv);
            is_cask || is_mas
        }
        _ => false,
    })
}

pub(super) fn upgrade(
    ctx: &Ctx,
    names: &[String],
    all: bool,
    act: Act,
    scanned: Option<Scan>,
) -> KResult {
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
    let rows = match scanned {
        Some(s) => rows_from(ctx, &s)?,
        None => live_rows(ctx)?,
    };
    let m = Manifest::load(&ctx.dirs)?;
    let rules = Rules::load(&ctx.dirs)?;
    let recipes = recipe::all(&ctx.dirs);
    let mut upgraded_apps: Vec<String> = vec![];
    if all {
        plan_everything(
            ctx,
            &mut plan,
            act,
            &rows,
            &m,
            &rules,
            &recipes,
            &mut upgraded_apps,
        )?;
    } else {
        for n in names {
            plan_one(
                ctx,
                &mut plan,
                n,
                act,
                &rows,
                &m,
                &rules,
                &recipes,
                &mut upgraded_apps,
            )?;
        }
    }
    let touches_apps = plan_touches_apps(&plan);
    let ran = run_plan_around(
        ctx,
        plan,
        act,
        || {
            if touches_apps {
                super::additions::keep_up(ctx);
            }
        },
        || {
            if touches_apps {
                super::additions::keep_up(ctx);
            }
        },
    )?;
    if ran && all && !upgraded_apps.is_empty() && !ctx.json {
        hint_running_apps(ctx, &upgraded_apps);
    }
    Ok(())
}

/// After `upgrade --all`, check whether any upgraded GUI apps are currently running and suggest `kaika restart`.
fn hint_running_apps(ctx: &Ctx, upgraded_apps: &[String]) {
    let running = restart::running_apps(ctx);
    if running.is_empty() {
        return;
    }
    let norm_upgraded: Vec<String> = upgraded_apps.iter().map(|n| norm(n)).collect();
    let mut matching: Vec<String> = running
        .into_iter()
        .filter(|a| {
            let n = norm(&a.name);
            norm_upgraded
                .iter()
                .any(|u| !u.is_empty() && (u == &n || u.contains(&n) || n.contains(u)))
        })
        .map(|a| a.name)
        .collect();
    matching.sort();
    matching.dedup();
    if !matching.is_empty() {
        let args = matching
            .iter()
            .map(|n| {
                if n.contains(' ') {
                    format!("'{n}'")
                } else {
                    n.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        say(
            ctx,
            &format!(
                "Running apps were upgraded: {}. Restart them with: kaika restart {args}",
                matching.join(", ")
            ),
        );
    }
}

/// Every backend's own upgrade-all, then every vendor download whose feed has something newer.
#[allow(clippy::too_many_arguments)]
fn plan_everything(
    ctx: &Ctx,
    plan: &mut Plan,
    act: Act,
    rows: &[Row],
    m: &Manifest,
    rules: &Rules,
    recipes: &[Recipe],
    upgraded_apps: &mut Vec<String>,
) -> KResult {
    let backends = backend::available(ctx.r);
    let r = ctx.r;
    // Query every outdated-capable backend once, in parallel (eliminating the duplicate cask outdated call).
    let outdated_by_id: HashMap<&'static str, Vec<Pkg>> = std::thread::scope(|s| {
        let handles: Vec<_> = backends
            .iter()
            .filter(|b| b.reports_outdated() && !b.upgrade_argv(None).is_empty())
            .map(|b| s.spawn(move || (b.id(), b.outdated(r))))
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });

    let mut brew_casks: Vec<Pkg> = outdated_by_id.get("cask").cloned().unwrap_or_default();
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
        upgraded_apps.extend(brew_casks.iter().map(|p| p.name.clone()));
    }

    for b in &backends {
        if b.upgrade_argv(None).is_empty() {
            continue;
        }
        let installed_count = rows.iter().filter(|r| r.source == b.id()).count();
        let held_rows: Vec<&str> = rows
            .iter()
            .filter(|r| r.source == b.id() && rules.held(&r.source, &r.name))
            .map(|r| r.name.as_str())
            .collect();
        if !b.reports_outdated() {
            // Skip `uv tool upgrade --all` when 0 `uv` tools are installed.
            if b.id() == "uv" && installed_count == 0 {
                continue;
            }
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
        let outdated = outdated_by_id.get(b.id()).cloned().unwrap_or_default();
        let (held_back, wanted): (Vec<_>, Vec<_>) = outdated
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
        if b.id() == "mas" {
            upgraded_apps.extend(wanted.iter().map(|p| p.name.clone()));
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
    for (token, current, latest) in super::check::stale_casks(ctx, rows) {
        if rules.held("cask", &token) || brew_casks.iter().any(|p| p.name == token) {
            continue;
        }
        upgraded_apps.push(token.clone());
        plan.warnings.push(format!(
            "{token}: the app is {current} but Homebrew has {latest} recorded, so it is reinstalled; Homebrew quits it if it is running"
        ));
        plan.actions.push(Action::Cmd {
            argv: argv(&["brew", "reinstall", "--cask", &token]),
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
            if matches!(
                hand_to_homebrew(ctx, plan, e, false, false),
                Handover::Planned
            ) {
                upgraded_apps.push(e.name.clone());
            }
            continue;
        }
        match direct_upgrade_job_with(ctx, e, act.force, recipes) {
            Ok(Some(j)) => match require_known_signer(e, &j) {
                Ok(()) => {
                    if e.path.ends_with(".app") {
                        upgraded_apps.push(e.name.clone());
                    }
                    plan.actions.push(Action::Direct(Box::new(j)));
                }
                Err(err) => plan.warnings.push(format!("{}: {}", e.name, err.msg)),
            },
            Ok(None) => {}
            Err(err) => plan.warnings.push(format!("{}: {}", e.name, err.msg)),
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn plan_one(
    ctx: &Ctx,
    plan: &mut Plan,
    raw: &str,
    act: Act,
    rows: &[Row],
    m: &Manifest,
    rules: &Rules,
    recipes: &[Recipe],
    upgraded_apps: &mut Vec<String>,
) -> KResult {
    let row = find_in_rows(rows, raw)?;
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
            let e = m
                .get("direct", &row.name)
                .cloned()
                .ok_or_else(|| KErr::fail("manifest entry missing"))?;
            if without_recipe(&e) {
                match hand_to_homebrew(ctx, plan, &e, true, act.force) {
                    Handover::Planned => {
                        upgraded_apps.push(e.name.clone());
                    }
                    Handover::Refused => {}
                    Handover::UpdatesItself => say(
                        ctx,
                        &format!(
                            "{} updates itself, so kaika leaves that to it (-f hands it to Homebrew anyway)",
                            e.name
                        ),
                    ),
                    Handover::NoCask if e.update_source.starts_with("electron:") => say(
                        ctx,
                        &format!(
                            "{} updates itself from its own feed; kaika can still uninstall it",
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
            match direct_upgrade_job_with(ctx, &e, act.force, recipes)? {
                Some(j) => {
                    require_known_signer(&e, &j)?;
                    if e.path.ends_with(".app") {
                        upgraded_apps.push(e.name.clone());
                    }
                    plan.actions.push(Action::Direct(Box::new(j)));
                }
                None => say(ctx, &format!("{} is up to date", e.name)),
            }
            Ok(())
        }
        src => {
            if src == "cask" {
                upgraded_apps.push(row.name.clone());
                plan.warnings
                    .push(format!("Homebrew quits {} if it is running", row.name));
            }
            let b = backend::by_id(src).ok_or_else(|| KErr::fail("unknown backend"))?;
            let argv = backend::pip::adapt_argv(ctx.r, b.upgrade_argv(Some(&row.reference)));
            plan.actions.push(Action::Cmd {
                argv,
                admin: b.needs_admin(),
            });
            Ok(())
        }
    }
}

/// `kaika reinstall <names...>`: reinstall managed packages via their backend or direct source.
pub(super) fn reinstall(ctx: &Ctx, names: &[String], act: Act, scanned: Option<Scan>) -> KResult {
    let rows = match scanned {
        Some(s) => rows_from(ctx, &s)?,
        None => live_rows(ctx)?,
    };
    let m = Manifest::load(&ctx.dirs)?;
    let recipes = recipe::all(&ctx.dirs);
    let mut plan = Plan {
        title: format!("reinstall {}", names.join(", ")),
        actions: vec![],
        warnings: vec![],
        keep_going: false,
    };
    for raw in names {
        let row = find_in_rows(&rows, raw)?;
        match row.source.as_str() {
            "app" | "tool" => return Err(not_adopted(&row.name)),
            "system" => {
                return Err(KErr::fail(format!(
                    "{} is part of macOS or of another app and cannot be reinstalled by kaika",
                    row.name
                )));
            }
            s if crate::browser::is_source(s) => {
                return Err(KErr::fail(format!(
                    "{} is a browser add-on; uninstall and install it again to reinstall",
                    row.name
                )));
            }
            "direct" => {
                let e = m
                    .get("direct", &row.name)
                    .cloned()
                    .ok_or_else(|| KErr::fail("manifest entry missing"))?;
                let job = if let Some(rec) = recipes
                    .iter()
                    .find(|r| r.name.eq_ignore_ascii_case(&e.name))
                {
                    let asset = recipe::latest(ctx.r, rec)?;
                    let team = (!e.team_id.is_empty()).then(|| e.team_id.clone());
                    let j = Job::from_asset(rec, asset, act.force, true, team);
                    require_known_signer(&e, &j)?;
                    j
                } else if e.reference.starts_with("https://") {
                    let rec = Recipe {
                        name: e.name.clone(),
                        url: Some(e.reference.clone()),
                        ..Default::default()
                    };
                    let asset = Asset {
                        name: crate::asset::file_name(&e.reference),
                        url: e.reference.clone(),
                        version: e.version.clone(),
                        sha256: None,
                    };
                    let team = (!e.team_id.is_empty()).then(|| e.team_id.clone());
                    let j = Job::from_asset(&rec, asset, act.force, true, team);
                    require_known_signer(&e, &j)?;
                    j
                } else {
                    return Err(KErr::fail(format!(
                        "no recipe or download URL recorded for '{}', so kaika cannot reinstall it",
                        e.name
                    )));
                };
                plan.actions.push(Action::Direct(Box::new(job)));
            }
            src => {
                let b = backend::by_id(src).ok_or_else(|| KErr::fail("unknown backend"))?;
                let cmd_argv = match src {
                    "brew" => argv(&["brew", "reinstall", &row.reference]),
                    "cask" => {
                        plan.warnings
                            .push(format!("Homebrew quits {} if it is running", row.name));
                        argv(&["brew", "reinstall", "--cask", &row.reference])
                    }
                    "uv" => argv(&["uv", "tool", "install", "--reinstall", &row.reference]),
                    "cargo" => argv(&["cargo", "install", "--force", &row.reference]),
                    "pip" => backend::pip::adapt_argv(
                        ctx.r,
                        argv(&[
                            "pip3",
                            "install",
                            "--force-reinstall",
                            "--break-system-packages",
                            &row.reference,
                        ]),
                    ),
                    _ if crate::backend::editor::is_editor(src) => {
                        argv(&[b.tool(), "--install-extension", &row.reference, "--force"])
                    }
                    _ => b.install_argv(&row.reference),
                };
                plan.actions.push(Action::Cmd {
                    argv: cmd_argv,
                    admin: b.needs_admin(),
                });
                plan.actions.push(Action::Record {
                    source: src.into(),
                    name: row.name.clone(),
                    reference: row.reference.clone(),
                    resolved_by: "reinstalled".into(),
                });
            }
        }
    }
    let touches_apps = plan_touches_apps(&plan);
    run_plan_around(
        ctx,
        plan,
        act,
        || {
            if touches_apps {
                super::additions::keep_up(ctx);
            }
        },
        || {
            if touches_apps {
                super::additions::keep_up(ctx);
            }
        },
    )?;
    Ok(())
}
