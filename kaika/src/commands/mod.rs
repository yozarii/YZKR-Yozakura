//! The command handlers behind `kaika <command>`.
//!
//! [`dispatch`] hands a parsed command to the module that does it. Every command that changes something builds a
//! [`Plan`](crate::plan::Plan) that `run` shows first; every handler returns a [`KResult`], whose error carries the
//! process exit code.
//!
//! | module | commands |
//! |---|---|
//! | `additions` | files added to apps, kept across updates |
//! | `adopt` | `adopt`, `unadopt`: taking in or forgetting what was installed without kaika |
//! | `check` | what is out there: casks, vendor releases, the App Store and Rust toolchains against what is on disk |
//! | `completions` | `completions`: zsh, bash and fish shell completion scripts |
//! | `holds` | `hide`, `pin`, `block` and their opposites |
//! | `news` | what appeared lately, and the notification about it |
//! | `status`, `saved`, `refresh` | `status`; the results the background job keeps ready, and the job itself |
//! | `install` | `install`: resolving a name or URL to a backend or a vendor download |
//! | `uninstall`, `upgrade` | `uninstall`, `upgrade`, `reinstall`, `update` |
//! | `recipes` | `recipe`: list, show, and remove recipes |
//! | `restart` | `restart`: quit running apps politely and open them again |
//! | `query` | `search`, `info`; `rows` (what is installed) backs `list` and the others |
//! | `outdated` | `outdated`, and its `--notify` daily check |
//! | `schedule` | `schedule`: the launchd job that runs that check |
//! | `sync` | `export`, `sync`: TOML snapshots of managed packages and rules |
//! | `housekeeping` | `doctor`, `cleanup`, `config` |
//! | `setup` | `setup`: missing tools, Python, the Gemini key; runs by itself on a Mac without Homebrew |
//! | `run` | the plan: confirm it, then carry it out |

mod additions;
mod addons;
mod adopt;
mod check;
mod completions;
mod holds;
mod housekeeping;
mod install;
mod lock;
mod needs;
mod news;
mod outdated;
mod query;
mod recipes;
mod refresh;
mod rename;
mod restart;
pub use restart::Running;
mod rows;
mod run;
mod saved;
mod schedule;
mod setup;
mod status;
mod store;
mod sync;
mod uninstall;
mod upgrade;

use crate::cli::{Cmd, Hold};
use crate::config::Config;
use crate::decision::Decider;
use crate::net;
use crate::paths::Dirs;
use crate::runner::Runner;

/// Everything a command needs: where kaika keeps things, how to run external tools, the decision layer, and the
/// output flags. Built once in `main`; tests substitute a stub runner and decider.
pub struct Ctx<'a> {
    pub dirs: Dirs,
    pub r: &'a dyn Runner,
    /// Decides between third-party candidates.
    pub decider: &'a dyn Decider,
    pub cfg: Config,
    /// Non-None only when `kaika.toml` failed to parse and a recovery command (`doctor`/`config`) is running.
    pub cfg_err: Option<String>,
    pub json: bool,
    pub quiet: bool,
    pub verbose: bool,
}

/// An error with the exit code it maps to: 1 failure, 2 usage, 3 verification failed, 4 needs confirmation,
/// 69 offline.
#[derive(Debug)]
pub struct KErr {
    pub code: i32,
    pub msg: String,
}

impl KErr {
    /// A failure (exit 1).
    pub fn fail(m: impl Into<String>) -> KErr {
        KErr {
            code: 1,
            msg: m.into(),
        }
    }

    /// A usage error (exit 2): the command line itself was wrong.
    pub fn usage(m: impl Into<String>) -> KErr {
        KErr {
            code: 2,
            msg: m.into(),
        }
    }
}

impl From<anyhow::Error> for KErr {
    fn from(e: anyhow::Error) -> KErr {
        KErr::fail(format!("{e:#}"))
    }
}

/// Something installed without kaika that it has not been asked to take in.
fn not_adopted(name: &str) -> KErr {
    KErr::fail(format!(
        "{name} was installed without kaika; `kaika adopt {name}` takes it in"
    ))
}

/// What every command handler returns.
pub type KResult<T = ()> = Result<T, KErr>;

/// Exit code for "the network is unreachable" (sysexits.h EX_UNAVAILABLE).
pub const EX_UNAVAILABLE: i32 = 69;

/// Commands that cannot work without a network fail in about two seconds, before anything slow starts.
fn needs_network(cmd: &Cmd) -> bool {
    matches!(
        cmd,
        Cmd::Install { .. }
            | Cmd::Upgrade { .. }
            | Cmd::Reinstall { .. }
            | Cmd::Sync { .. }
            | Cmd::Update
            | Cmd::Outdated { .. }
            | Cmd::Search { .. }
    )
}

/// Run one parsed command. Offline, the commands that need the network exit 69 before anything starts; `outdated`
/// does not need it while it can answer from what was saved (unless `--fresh`).
pub fn dispatch(ctx: &Ctx, cmd: Cmd) -> KResult {
    let want_saved = !ctx.json
        && match &cmd {
            Cmd::List { fresh, .. } | Cmd::Status { fresh } => !fresh,
            Cmd::Outdated {
                notify: false,
                fresh,
            } => !fresh,
            _ => false,
        };
    let saved_seen = if want_saved { saved::scan(ctx) } else { None };
    let from_saved = saved_seen.is_some();
    let saved_updates = if matches!(
        cmd,
        Cmd::Status { fresh: false }
            | Cmd::Outdated {
                notify: false,
                fresh: false,
            }
    ) {
        saved::updates(ctx)
    } else {
        None
    };
    let offline_is_fine = matches!(
        cmd,
        Cmd::Outdated {
            notify: false,
            fresh: false
        }
    ) && from_saved
        && saved_updates.is_some();
    if needs_network(&cmd)
        && !offline_is_fine
        && !net::online_with_check(ctx.r, ctx.cfg.offline_check_enabled())
    {
        return Err(KErr {
            code: EX_UNAVAILABLE,
            msg: format!(
                "offline: could not reach {} within 2 s, so nothing was started or changed. list, status, info, uninstall, cleanup, doctor and config still work offline",
                net::PROBE
            ),
        });
    }
    // Most commands first forget what is gone (and adopt, if the user asked for that by itself); not under -n, not
    // `doctor` or `config`, which must work when kaika's records are broken, not `search`/`update` which don't need an
    // installed scan, and not an answer from what was saved, which must not wait.
    // The exclusive lock is never held across interactive prompts or slow discovery: it is held only during adopt
    // bookkeeping and plan execution.
    let (tidies, wait_lock, invalidates_scan, updates_rules_only) = match &cmd {
        Cmd::Uninstall { act, .. }
        | Cmd::Upgrade { act, .. }
        | Cmd::Reinstall { act, .. }
        | Cmd::Sync { act, .. } => (!act.dry_run, !act.dry_run, !act.dry_run, false),
        Cmd::Adopt { act, .. } => (false, false, !act.dry_run, false),
        Cmd::Unadopt { .. } | Cmd::Rename { .. } => (false, false, true, false),
        Cmd::Install { act, .. } | Cmd::Setup { act } => (false, false, !act.dry_run, false),
        Cmd::List { .. } | Cmd::Status { .. } | Cmd::Outdated { .. } => {
            (!from_saved, false, false, false)
        }
        Cmd::Info { .. } => (true, false, false, false),
        Cmd::Cleanup { dry_run } => (!dry_run, false, false, false),
        Cmd::Hide { names } | Cmd::Pin { names } | Cmd::Block { names } => {
            (false, false, false, !names.is_empty())
        }
        Cmd::Unhide { .. } | Cmd::Unpin { .. } | Cmd::Unblock { .. } => (false, false, false, true),
        Cmd::Search { .. }
        | Cmd::Update
        | Cmd::Doctor { .. }
        | Cmd::Config { .. }
        | Cmd::Schedule { .. }
        | Cmd::Refresh
        | Cmd::Restart { .. }
        | Cmd::Recipe { .. }
        | Cmd::Export { .. }
        | Cmd::Completions { .. } => (false, false, false, false),
    };
    let mut scanned = None;
    if tidies {
        if wait_lock {
            let _held = lock::wait(ctx)?;
            scanned = Some(adopt::adopt(ctx)?);
        } else if let Some(_free) = lock::free(ctx)? {
            scanned = Some(adopt::adopt(ctx)?);
        }
    }
    let result = run(ctx, cmd, saved_seen, saved_updates, scanned);
    // Even a command that failed may have changed installed packages.
    if invalidates_scan {
        saved::changed(ctx);
    } else if updates_rules_only && result.is_ok() && saved::watching(ctx) {
        // Only rules.toml changed: keep seen.json intact and refresh status.json in place.
        if let Some(seen) = saved::scan(ctx)
            && let Ok(rows) = rows::rows_from(ctx, &seen.scan)
        {
            let _ = status::keep(ctx, &rows);
        }
    }
    result
}

/// Hand the command to its module; `saved_seen`, `saved_updates`, and `scanned` avoid redundant scans and reads.
fn run(
    ctx: &Ctx,
    cmd: Cmd,
    saved_seen: Option<saved::Seen>,
    saved_updates: Option<saved::Updates>,
    scanned: Option<rows::Scan>,
) -> KResult {
    match cmd {
        Cmd::Install { names, act } => {
            setup::first_run(ctx, act)?;
            if !act.dry_run {
                let _held = lock::wait(ctx)?;
                adopt::adopt(ctx)?;
            }
            install::install(ctx, &names, act)
        }
        Cmd::Uninstall { names, zap, act } => uninstall::uninstall(ctx, &names, zap, act, scanned),
        Cmd::Upgrade { names, all, act } => upgrade::upgrade(ctx, &names, all, act, scanned),
        Cmd::Reinstall { names, act } => upgrade::reinstall(ctx, &names, act, scanned),
        Cmd::Restart { names, all, act } => restart::restart(ctx, &names, all, act),
        Cmd::Adopt { names, all, act } => adopt::command(ctx, &names, all, act),
        Cmd::Unadopt { names } => adopt::unadopt(ctx, &names),
        Cmd::Rename { old, new } => rename::rename(ctx, &old, &new),
        Cmd::Update => upgrade::update(ctx),
        Cmd::Hide { names } => holds::add(ctx, Hold::Hide, &names),
        Cmd::Unhide { names } => holds::remove(ctx, Hold::Hide, &names),
        Cmd::Pin { names } => holds::add(ctx, Hold::Pin, &names),
        Cmd::Unpin { names } => holds::remove(ctx, Hold::Pin, &names),
        Cmd::Block { names } => holds::add(ctx, Hold::Block, &names),
        Cmd::Unblock { names } => holds::remove(ctx, Hold::Block, &names),
        Cmd::List {
            group,
            all,
            fresh: _,
        } => rows::list(ctx, &group, all, rows::known(ctx, saved_seen, scanned)?),
        Cmd::Status { fresh } => status::status(
            ctx,
            rows::known(ctx, saved_seen, scanned)?,
            fresh,
            saved_updates,
        ),
        Cmd::Refresh => refresh::refresh(ctx),
        Cmd::Search { query } => query::search(ctx, &query),
        Cmd::Info { name } => query::info(ctx, &name, scanned),
        Cmd::Outdated { notify, fresh } => {
            outdated::outdated(ctx, notify, fresh, saved_seen, saved_updates, scanned)
        }
        Cmd::Recipe { action } => recipes::run(ctx, action),
        Cmd::Export { output } => sync::export(ctx, output.as_deref()),
        Cmd::Sync { file, act } => sync::sync(ctx, &file, act, scanned),
        Cmd::Doctor { fix } => housekeeping::doctor(ctx, fix),
        Cmd::Cleanup { dry_run } => housekeeping::cleanup(ctx, dry_run),
        Cmd::Schedule {
            action,
            at,
            dry_run,
        } => schedule::schedule(ctx, &action, &at, dry_run),
        Cmd::Setup { act } => {
            setup::setup(ctx, act)?;
            if !act.dry_run {
                let _held = lock::wait(ctx)?;
                adopt::adopt(ctx)?;
            }
            Ok(())
        }
        Cmd::Config { args } => housekeeping::config(ctx, &args),
        Cmd::Completions { shell } => completions::completions(ctx, &shell),
    }
}

/// Print a `==>` heading for what happens now (silenced by `-q`, and by `--json`, whose output is the plan).
fn step(ctx: &Ctx, msg: &str) {
    if !ctx.quiet && !ctx.json {
        let line = crate::ui::fit(&format!("{} {msg}", crate::plan::ARROW));
        println!(
            "{}",
            line.replacen(crate::plan::ARROW, crate::plan::arrow(), 1)
        );
    }
}

/// Print a line of normal output (silenced by `-q` and `--json`, so `--json` stdout is never corrupted).
fn say(ctx: &Ctx, msg: &str) {
    if !ctx.quiet && !ctx.json {
        println!("{}", crate::ui::fit(msg));
    }
}

/// Print diagnostic details to stderr when `-v` / `--verbose` is set.
pub(super) fn vlog(ctx: &Ctx, msg: &str) {
    if ctx.verbose {
        eprintln!("[kaika] {msg}");
    }
}
