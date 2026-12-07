//! The command handlers behind `kaika <command>`.
//!
//! [`dispatch`] hands a parsed command to the module that does it. Every command that changes something builds a
//! [`Plan`](crate::plan::Plan) that `run` shows first; every handler returns a [`KResult`], whose error carries the
//! process exit code.
//!
//! | module | commands |
//! |---|---|
//! | `additions` | files added to apps, kept across updates |
//! | `adopt` | `adopt`: taking in what was installed without kaika; forgetting what is gone |
//! | `check` | what is out there: casks, vendor releases, the App Store and Rust toolchains against what is on disk |
//! | `holds` | `hide`, `pin`, `block` and their opposites |
//! | `news` | what appeared lately, and the notification about it |
//! | `status`, `saved`, `refresh` | `status`; the results the background job keeps ready, and the job itself |
//! | `install` | `install`: resolving a name or URL to a backend or a vendor download |
//! | `uninstall`, `upgrade` | `uninstall`, `upgrade`, `update` |
//! | `restart` | `restart`: quit running apps politely and open them again |
//! | `query` | `search`, `info`; `rows` (what is installed) backs `list` and the others |
//! | `outdated` | `outdated`, and its `--notify` daily check |
//! | `schedule` | `schedule`: the launchd job that runs that check |
//! | `housekeeping` | `doctor`, `cleanup`, `config` |
//! | `setup` | `setup`: missing tools, Python, the Gemini key; runs by itself on a Mac without Homebrew |
//! | `run` | the plan: confirm it, then carry it out |

mod additions;
mod addons;
mod adopt;
mod check;
mod holds;
mod housekeeping;
mod install;
mod lock;
mod needs;
mod news;
mod outdated;
mod query;
mod refresh;
mod restart;
pub use restart::Running;
mod rows;
mod run;
mod saved;
mod schedule;
mod setup;
mod status;
mod store;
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
    /// Decides between third-party candidates. Loads its model lazily, only when discovery asks.
    pub decider: &'a dyn Decider,
    pub cfg: Config,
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

/// Commands that cannot work without a network fail in about two seconds, before any solver or model starts.
fn needs_network(cmd: &Cmd) -> bool {
    matches!(
        cmd,
        Cmd::Install { .. }
            | Cmd::Upgrade { .. }
            | Cmd::Update
            | Cmd::Outdated { .. }
            | Cmd::Search { .. }
    )
}

/// Run one parsed command. Offline, the commands that need the network exit 69 before anything starts; `outdated`
/// does not need it while it can answer from what was saved.
pub fn dispatch(ctx: &Ctx, cmd: Cmd) -> KResult {
    let from_saved = !ctx.json
        && matches!(
            cmd,
            Cmd::List { .. } | Cmd::Status | Cmd::Outdated { notify: false }
        )
        && saved::scan(ctx).is_some();
    let saved_updates = from_saved && saved::updates(ctx).is_some();
    let offline_is_fine = matches!(cmd, Cmd::Outdated { .. }) && saved_updates;
    if needs_network(&cmd) && !offline_is_fine && !net::online(ctx.r) {
        return Err(KErr {
            code: EX_UNAVAILABLE,
            msg: format!(
                "offline: could not reach {} within 2 s, so nothing was started or changed. list, status, info, uninstall, cleanup, doctor and config still work offline",
                net::PROBE
            ),
        });
    }
    // Most commands first forget what is gone (and adopt, if the user asked for that by itself); not under -n, not
    // `doctor` or `config`, which must work when kaika's records are broken, and not an answer from what was saved,
    // which must not wait. What changes things holds the lock for as long as it runs; what only reads skips this
    // while someone else holds it.
    let (tidies, changes) = match &cmd {
        Cmd::Uninstall { act, .. } | Cmd::Upgrade { act, .. } => (!act.dry_run, !act.dry_run),
        Cmd::Adopt { act, .. } => (false, !act.dry_run),
        Cmd::List { .. } | Cmd::Status | Cmd::Outdated { .. } => (!from_saved, false),
        Cmd::Info { .. } | Cmd::Search { .. } | Cmd::Update => (true, false),
        Cmd::Cleanup { dry_run } => (!dry_run, false),
        // These do it on their own: after the first-run setup, or in the background.
        Cmd::Install { .. } | Cmd::Setup { .. } | Cmd::Doctor | Cmd::Config { .. } => {
            (false, false)
        }
        Cmd::Schedule { .. } | Cmd::Refresh | Cmd::Restart { .. } => (false, false),
        Cmd::Hide { names } | Cmd::Pin { names } | Cmd::Block { names } => {
            (false, !names.is_empty())
        }
        Cmd::Unhide { .. } | Cmd::Unpin { .. } | Cmd::Unblock { .. } => (false, true),
    };
    let changing =
        changes || matches!(&cmd, Cmd::Install { act, .. } | Cmd::Setup { act } if !act.dry_run);
    let held = if changes {
        Some(lock::wait(ctx)?)
    } else {
        None
    };
    let mut scanned = None;
    if tidies {
        if changes {
            adopt::adopt(ctx)?;
        } else if let Some(_free) = lock::free(ctx)? {
            scanned = Some(adopt::adopt(ctx)?);
        }
    }
    let result = run(ctx, cmd, from_saved, scanned);
    drop(held);
    // Even a command that failed may have changed something.
    if changing {
        saved::changed(ctx);
    }
    result
}

/// Hand the command to its module; `from_saved` and `scanned` say where `list` and `status` get what is installed.
fn run(ctx: &Ctx, cmd: Cmd, from_saved: bool, scanned: Option<rows::Scan>) -> KResult {
    match cmd {
        Cmd::Install { names, act } => {
            setup::first_run(ctx, act)?;
            let _held = if act.dry_run {
                None
            } else {
                let held = lock::wait(ctx)?;
                adopt::adopt(ctx)?;
                Some(held)
            };
            install::install(ctx, &names, act)
        }
        Cmd::Uninstall { names, zap, act } => uninstall::uninstall(ctx, &names, zap, act),
        Cmd::Upgrade { names, all, act } => upgrade::upgrade(ctx, &names, all, act),
        Cmd::Restart { names, all, act } => restart::restart(ctx, &names, all, act),
        Cmd::Adopt { names, all, act } => adopt::command(ctx, &names, all, act),
        Cmd::Update => upgrade::update(ctx),
        Cmd::Hide { names } => holds::add(ctx, Hold::Hide, &names),
        Cmd::Unhide { names } => holds::remove(ctx, Hold::Hide, &names),
        Cmd::Pin { names } => holds::add(ctx, Hold::Pin, &names),
        Cmd::Unpin { names } => holds::remove(ctx, Hold::Pin, &names),
        Cmd::Block { names } => holds::add(ctx, Hold::Block, &names),
        Cmd::Unblock { names } => holds::remove(ctx, Hold::Block, &names),
        Cmd::List { group, all } => {
            rows::list(ctx, &group, all, rows::known(ctx, from_saved, scanned)?)
        }
        Cmd::Status => status::status(ctx, rows::known(ctx, from_saved, scanned)?),
        Cmd::Refresh => refresh::refresh(ctx),
        Cmd::Search { query } => query::search(ctx, &query),
        Cmd::Info { name } => query::info(ctx, &name),
        Cmd::Outdated { notify } => outdated::outdated(ctx, notify),
        Cmd::Doctor => housekeeping::doctor(ctx),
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

/// Print a line of normal output (silenced by `-q`).
fn say(ctx: &Ctx, msg: &str) {
    if !ctx.quiet {
        println!("{}", crate::ui::fit(msg));
    }
}
