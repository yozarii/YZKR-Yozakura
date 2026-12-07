//! `kaika setup`: get a Mac ready. One plan and one confirmation for the missing tools (Homebrew, Node, `mas`, `uv`),
//! then, at a terminal, two questions of their own: Python, and a free Gemini key.
//!
//! kaika never sees the key: `security add-generic-password ... -w` (with no value) prompts for it on the terminal
//! without echo, and the Keychain stores it encrypted under the login. kaika afterwards reads it by name when a
//! decision needs it (see `gemini::KeySource`). Nothing is echoed, logged or written to a file.

use super::adopt::ADOPTED;
use super::run::{ask, run_plan, tty};
use super::{Ctx, KErr, KResult, say, step};
use crate::cli::Act;
use crate::gemini::{GeminiDecider, KEYCHAIN_ACCOUNT, KEYCHAIN_SERVICE, KeySource};
use crate::manifest::Manifest;
use crate::plan::{Action, Plan};
use crate::runner::argv;

const KEYS_PAGE: &str = "https://aistudio.google.com/api-keys";

/// Homebrew's own install command, as its home page gives it; a failed download fails the step.
const INSTALL_HOMEBREW: &str = "s=$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh) && /bin/bash -c \"$s\"";

pub(super) fn setup(ctx: &Ctx, act: Act) -> KResult {
    let plan = tool_plan(ctx);
    if plan.is_empty() {
        step(ctx, "Tools: all present");
    } else if !run_plan(ctx, plan, act)? {
        return Ok(()); // -n
    }
    if act.dry_run {
        return Ok(());
    }
    let interactive = tty() && !ctx.json;
    if interactive {
        offer_python(ctx)?;
    }
    gemini_key(ctx, interactive, act.force)
}

/// Before the first install on a Mac that has no Homebrew and no kaika folder yet: run setup, asking even with `-y`,
/// because Homebrew's installer goes well beyond the thing that was named.
pub(super) fn first_run(ctx: &Ctx, act: Act) -> KResult {
    // kaika's folder alone says nothing: adopting what is already there creates it too.
    let used = ctx.dirs.root.join("kaika.toml").exists()
        || Manifest::load(&ctx.dirs)?
            .packages
            .iter()
            .any(|e| e.resolved_by != ADOPTED);
    if ctx.r.exists("brew") || used {
        return Ok(());
    }
    step(ctx, "First run: setting up this Mac");
    setup(
        ctx,
        Act {
            yes: false,
            force: false,
            ..act
        },
    )
}

pub(super) const HOMEBREW_WARNING: &str = "this is Homebrew's installer script; it asks for your password and also installs Apple's Command Line Tools";

/// The step that installs Homebrew.
pub(super) fn homebrew_installer() -> Action {
    Action::Cmd {
        argv: argv(&["bash", "-c", INSTALL_HOMEBREW]),
        admin: true,
    }
}

/// What is missing. Python is not here: it is a question of its own.
fn tool_plan(ctx: &Ctx) -> Plan {
    let mut plan = Plan {
        title: "set up this Mac".into(),
        actions: vec![],
        warnings: vec![],
        keep_going: false,
    };
    let brew = ctx.r.exists("brew");
    let command_line_tools = ctx
        .r
        .run(&argv(&["xcode-select", "-p"]))
        .is_ok_and(|o| o.ok());
    if !brew {
        plan.actions.push(homebrew_installer());
        plan.warnings.push(HOMEBREW_WARNING.into());
    } else if !command_line_tools {
        plan.actions.push(Action::Cmd {
            argv: argv(&["xcode-select", "--install"]),
            admin: false,
        });
        plan.warnings
            .push("Apple shows its own dialog: click Install there".into());
    }
    let missing: Vec<&str> = ["node", "mas", "uv"]
        .into_iter()
        .filter(|t| !ctx.r.exists(t))
        .collect();
    if !missing.is_empty() {
        let mut install = argv(&["brew", "install"]);
        install.extend(missing.iter().map(|t| t.to_string()));
        plan.actions.push(Action::Cmd {
            argv: install,
            admin: false,
        });
        plan.actions.extend(missing.iter().map(|t| Action::Record {
            source: "brew".into(),
            name: t.to_string(),
            reference: t.to_string(),
            resolved_by: "setup".into(),
        }));
    }
    plan
}

/// Python through uv, only on a yes; skipped when uv already manages one.
fn offer_python(ctx: &Ctx) -> KResult {
    if !ctx.r.exists("uv") {
        return Ok(());
    }
    let managed = ctx.r.run(&argv(&[
        "uv",
        "python",
        "list",
        "--only-installed",
        "--managed-python",
    ]))?;
    if !managed.stdout.trim().is_empty() {
        return Ok(());
    }
    if !ask("Also install Python (through uv; the system Python is left alone)? [y/n] ") {
        return Ok(());
    }
    step(ctx, "Running uv python install");
    match ctx.r.run_live(&argv(&["uv", "python", "install"]))? {
        0 => Ok(()),
        code => Err(KErr::fail(format!(
            "`uv python install` failed (exit {code})"
        ))),
    }
}

fn key_source(ctx: &Ctx, keychain: bool) -> KeySource {
    KeySource::new(&ctx.dirs, ctx.cfg.key_command.as_deref(), keychain)
}

/// The guided, free Gemini key: open the page, take the key at a hidden prompt, make one test call.
fn gemini_key(ctx: &Ctx, interactive: bool, force: bool) -> KResult {
    let stored = ctx.cfg.key_store.as_deref() == Some("keychain");
    if key_source(ctx, stored).configured() && !force {
        step(ctx, "Gemini key: already set up (-f enters a new one)");
        return Ok(());
    }
    if !interactive {
        step(
            ctx,
            "Gemini key: not set up. Run `kaika setup` in a terminal, set GEMINI_API_KEY, or put GEMINI_API_KEY=... in ~/.kaika/.env",
        );
        return Ok(());
    }
    step(ctx, "Gemini key (free)");
    say(
        ctx,
        "    kaika asks Google's Gemini API to choose between vendor sites and downloads. Free-tier requests may be used by Google to improve its products.",
    );
    if !ask("Set up a key now? [y/n] ") {
        say(ctx, "    Skipped. `kaika setup` asks again.");
        return Ok(());
    }
    say(
        ctx,
        &format!(
            "    Opening {KEYS_PAGE}\n    Sign in with Google, click \"Create API key\" (top right), copy the key, then paste it below.\n    Nothing is shown as you type; it goes into your macOS Keychain, never into a file."
        ),
    );
    let _ = ctx.r.run(&argv(&["open", KEYS_PAGE])); // the address is printed above if no browser opens
    let code = ctx.r.run_live(&argv(&[
        "security",
        "add-generic-password",
        "-U",
        "-a",
        KEYCHAIN_ACCOUNT,
        "-s",
        KEYCHAIN_SERVICE,
        "-w",
    ]))?;
    if code != 0 {
        return Err(KErr::fail(
            "the key was not stored (cancelled, or the Keychain refused); the key setup changed nothing",
        ));
    }
    // Read it back by name (never printed) to prove it is there before remembering that it is.
    if !matches!(key_source(ctx, true).resolve(ctx.r), Ok(Some(_))) {
        return Err(KErr::fail(
            "the key was stored but could not be read back. If a Keychain dialog appeared, choose \"Always Allow\" and run `kaika setup` again",
        ));
    }
    let mut cfg = ctx.cfg.clone();
    cfg.set("key_store", "keychain")?;
    cfg.save(&ctx.dirs)?;
    match GeminiDecider::new(ctx.r, key_source(ctx, true), true).check() {
        Ok(()) => {
            step(ctx, "Gemini key: ready");
            Ok(())
        }
        Err(why) => Err(KErr::fail(format!(
            "the key is stored, but the test call failed: {why}. `kaika setup -f` enters another"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::NoDecider;
    use crate::paths::Dirs;
    use crate::runner::Fake;

    fn ctx<'a>(r: &'a Fake, d: &'a NoDecider, dirs: Dirs) -> Ctx<'a> {
        Ctx {
            dirs,
            r,
            decider: d,
            cfg: Default::default(),
            cfg_err: None,
            json: false,
            quiet: true,
            verbose: false,
        }
    }

    fn dirs(root: &std::path::Path) -> Dirs {
        Dirs::from_lookup(|k| (k == "KAIKA_HOME").then(|| root.display().to_string()))
    }

    #[test]
    fn without_a_terminal_the_key_step_touches_nothing() {
        let (r, d) = (Fake::default(), NoDecider("x".into()));
        let tmp = tempfile::tempdir().unwrap();
        gemini_key(&ctx(&r, &d, dirs(tmp.path())), false, false).unwrap();
        assert!(r.log.borrow().is_empty());
    }

    #[test]
    fn a_configured_key_is_not_asked_for_again() {
        let (r, d) = (Fake::default(), NoDecider("x".into()));
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(".env"), "GEMINI_API_KEY=abc\n").unwrap();
        gemini_key(&ctx(&r, &d, dirs(tmp.path())), true, false).unwrap();
        assert!(r.log.borrow().is_empty());
    }
}
