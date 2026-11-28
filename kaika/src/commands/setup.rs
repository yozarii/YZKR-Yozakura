//! `kaika setup`: put the Gemini API key in the macOS Keychain, typed at a hidden prompt.
//!
//! kaika never sees the key: `security add-generic-password ... -w` (with no value) prompts for it on the terminal
//! without echo, and the Keychain stores it encrypted under the login. kaika afterwards reads it by name when a
//! decision needs it (see `gemini::KeySource`). Nothing is echoed, logged or written to a file.

use super::{Ctx, KErr, KResult, say};
use crate::gemini::{KEYCHAIN_ACCOUNT, KEYCHAIN_SERVICE, KeySource};
use crate::runner::argv;
use std::io::IsTerminal;

pub(super) fn setup(ctx: &Ctx) -> KResult {
    run(
        ctx,
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
    )
}

fn run(ctx: &Ctx, interactive: bool) -> KResult {
    if !interactive {
        return Err(KErr::usage(
            "setup types the key at a hidden prompt, so it needs a terminal. Without one, set GEMINI_API_KEY, or put GEMINI_API_KEY=... in ~/.kaika/.env",
        ));
    }
    say(
        ctx,
        "kaika asks Google's Gemini API (free) to choose between vendor sites and downloads.",
    );
    say(
        ctx,
        "Get a free key at https://aistudio.google.com/api-keys, then paste it below. Nothing is shown as you type,",
    );
    say(
        ctx,
        "and kaika stores it in your macOS Keychain, never in a file.\n",
    );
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
            "the key was not stored (cancelled, or the Keychain refused); nothing changed",
        ));
    }
    // Read it back by name (never printed) to prove it is there before remembering that it is.
    let src = KeySource::new(&ctx.dirs, None, true);
    match src.resolve(ctx.r) {
        Ok(Some(_)) => {}
        _ => {
            return Err(KErr::fail(
                "the key was stored but could not be read back; nothing changed. If a Keychain dialog appeared, choose \"Always Allow\" and run `kaika setup` again",
            ));
        }
    }
    let mut cfg = ctx.cfg.clone();
    cfg.set("key_store", "keychain")?;
    cfg.save(&ctx.dirs)?;
    say(ctx, "Stored. `kaika doctor` should now say \"Gemini API\".");
    say(
        ctx,
        "(Prefer NordPass? `kaika config set key_command '<command that prints the key>'` instead.)",
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::NoDecider;
    use crate::paths::Dirs;
    use crate::runner::Fake;

    const STORE: &str = "security add-generic-password -U -a kaika -s kaika-gemini-api-key -w";
    const READ: &str = "security find-generic-password -a kaika -s kaika-gemini-api-key -w";

    fn ctx<'a>(r: &'a Fake, d: &'a NoDecider, dirs: Dirs) -> Ctx<'a> {
        Ctx {
            dirs,
            r,
            decider: d,
            cfg: Default::default(),
            json: false,
            quiet: true,
            verbose: false,
        }
    }

    #[test]
    fn it_needs_a_terminal_and_touches_nothing_without_one() {
        let (r, d) = (Fake::default(), NoDecider("x".into()));
        let tmp = tempfile::tempdir().unwrap();
        let dirs =
            Dirs::from_lookup(|k| (k == "KAIKA_HOME").then(|| tmp.path().display().to_string()));
        assert_eq!(run(&ctx(&r, &d, dirs), false).unwrap_err().code, 2);
        assert!(r.log.borrow().is_empty());
    }

    #[test]
    fn a_stored_and_readable_key_is_remembered_and_never_passed_on_a_command_line() {
        if std::env::var("GEMINI_API_KEY").is_ok() || std::env::var("GOOGLE_API_KEY").is_ok() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dirs =
            Dirs::from_lookup(|k| (k == "KAIKA_HOME").then(|| tmp.path().display().to_string()));
        let (r, d) = (
            Fake::default().with(STORE, "").with(READ, "secret\n"),
            NoDecider("x".into()),
        );
        run(&ctx(&r, &d, dirs.clone()), true).unwrap();
        let saved = std::fs::read_to_string(tmp.path().join("kaika.toml")).unwrap();
        assert!(saved.contains("key_store = \"keychain\"") && !saved.contains("secret"));
        assert!(r.log.borrow().iter().all(|c| !c.contains("secret")));
    }

    #[test]
    fn a_cancelled_prompt_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs =
            Dirs::from_lookup(|k| (k == "KAIKA_HOME").then(|| tmp.path().display().to_string()));
        let (r, d) = (Fake::default().failing(STORE), NoDecider("x".into()));
        assert!(run(&ctx(&r, &d, dirs), true).is_err());
        assert!(!tmp.path().join("kaika.toml").exists());
    }
}
