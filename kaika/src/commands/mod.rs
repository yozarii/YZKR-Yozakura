//! The command handlers behind `kaika <command>`.
//!
//! [`dispatch`] hands a parsed command to the module that does it. Every command that changes something builds a
//! [`Plan`](crate::plan::Plan) that `run` shows first; every handler returns a [`KResult`], whose error carries the
//! process exit code.
//!
//! | module | commands |
//! |---|---|
//! | `adopt` | apps installed without kaika, recorded before `list`, `info`, `outdated`, `upgrade`, `uninstall` |
//! | `install` | `install`: resolving a name or URL to a backend or a vendor download |
//! | `uninstall`, `upgrade` | `uninstall`, `upgrade`, `update` |
//! | `query` | `search`, `info`; `rows` (what is installed) backs `list` and the others |
//! | `outdated` | `outdated`, and its `--notify` daily check |
//! | `schedule` | `schedule`: the launchd job that runs that check |
//! | `housekeeping` | `doctor`, `cleanup`, `config` |
//! | `setup` | `setup`: missing tools, Python, the Gemini key; runs by itself on a Mac without Homebrew |
//! | `run` | the plan: confirm it, then carry it out |

mod addons;
mod adopt;
mod housekeeping;
mod install;
mod lock;
mod needs;
mod outdated;
mod query;
mod rows;
mod run;
mod schedule;
mod setup;
mod store;
mod uninstall;
mod upgrade;

use crate::cli::Cmd;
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

/// Run one parsed command. Offline, the commands that need the network exit 69 before anything starts.
pub fn dispatch(ctx: &Ctx, cmd: Cmd) -> KResult {
    if needs_network(&cmd) && !net::online(ctx.r) {
        return Err(KErr {
            code: EX_UNAVAILABLE,
            msg: format!(
                "offline: could not reach {} within 2 s, so nothing was started or changed. list, info, uninstall, cleanup, doctor and config still work offline",
                net::PROBE
            ),
        });
    }
    // Every command first takes in what was installed without kaika; not under -n, and not `doctor` or `config`,
    // which must work when kaika's records are broken. What changes things holds the lock for as long as it runs;
    // what only reads skips adopting while someone else holds it.
    let (adopts, changes) = match &cmd {
        Cmd::Uninstall { act, .. } | Cmd::Upgrade { act, .. } => (!act.dry_run, !act.dry_run),
        Cmd::List { .. }
        | Cmd::Info { .. }
        | Cmd::Outdated { .. }
        | Cmd::Search { .. }
        | Cmd::Update => (true, false),
        Cmd::Cleanup { dry_run } => (!dry_run, false),
        // These adopt on their own, after the first-run setup.
        Cmd::Install { .. } | Cmd::Setup { .. } | Cmd::Doctor | Cmd::Config { .. } => {
            (false, false)
        }
        Cmd::Schedule { .. } | Cmd::Regroup => (false, false),
    };
    let _held = if changes {
        Some(lock::wait(ctx)?)
    } else {
        None
    };
    let mut scanned = None;
    if changes {
        adopt::adopt(ctx)?;
    } else if adopts && let Some(_free) = lock::free(ctx)? {
        scanned = adopt::adopt(ctx)?;
    }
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
        Cmd::Update => upgrade::update(ctx),
        Cmd::List { group, all } => rows::list(ctx, &group, all, scanned),
        Cmd::Regroup => rows::regroup(ctx),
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
