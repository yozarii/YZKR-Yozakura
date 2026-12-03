//! Adding to and removing from a browser.

use super::run::{ask, tty};
use super::{Ctx, KErr, KResult, say, step};
use crate::browser::{self, Place};
use crate::cli::Act;
use crate::direct::move_to_trash;
use crate::net;
use crate::plan::{Action, Plan};
use crate::runner::argv;
use crate::verify::sha256_file;
use std::path::Path;
use std::time::Duration;

/// Whether the browser is open now.
pub(super) fn running(ctx: &Ctx, browser: &str) -> bool {
    ctx.r
        .run(&argv(&["pgrep", "-ix", browser::app(browser).1]))
        .is_ok_and(|o| o.ok())
}

/// Ask the browser to quit, as its Quit menu would, and wait until it has.
pub(super) fn quit(ctx: &Ctx, browser: &str) -> KResult {
    let app = browser::app(browser).0;
    step(ctx, &format!("Quitting {app}"));
    let script = format!("tell application \"{app}\" to quit");
    ctx.r.run(&argv(&["osascript", "-e", &script]))?;
    let (tries, pause) = if net::test_mode() { (3, 10) } else { (60, 500) };
    for _ in 0..tries {
        if !running(ctx, browser) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(pause));
    }
    Err(KErr::fail(format!(
        "{app} is still open (it may be asking you something); nothing was removed. Quit it and try again"
    )))
}

pub(super) fn open(ctx: &Ctx, browser: &str) -> KResult {
    ctx.r.run(&argv(&["open", "-a", browser::app(browser).0]))?;
    Ok(())
}

/// Put these changes into the plan between quitting whichever of the browsers are open and opening them again.
pub(super) fn plan_around(
    ctx: &Ctx,
    plan: &mut Plan,
    browsers: &[&'static str],
    changes: Vec<Action>,
) {
    let mut open: Vec<&'static str> = vec![];
    for b in browsers {
        if !open.contains(b) && running(ctx, b) {
            open.push(b);
        }
    }
    plan.actions
        .extend(open.iter().map(|browser| Action::Quit { browser }));
    plan.actions.extend(changes);
    plan.actions
        .extend(open.iter().map(|browser| Action::Reopen { browser }));
}

/// Download an extension, and keep it only if it is the file the store described.
pub(super) fn add_file(ctx: &Ctx, url: &str, sha256: &str, dest: &Path) -> KResult {
    net::ensure_https(url)?;
    std::fs::create_dir_all(&ctx.dirs.cache).map_err(anyhow::Error::from)?;
    let part = ctx.dirs.cache.join("extension.xpi");
    let out = ctx.r.run(&argv(&[
        "curl",
        "-fsSL",
        "--proto-redir",
        "=https",
        "--max-time",
        "300",
        "-o",
        &part.display().to_string(),
        url,
    ]))?;
    if !out.ok() {
        return Err(KErr::fail(format!(
            "download failed: {}",
            out.stderr.trim()
        )));
    }
    if !sha256_file(&part)?.eq_ignore_ascii_case(sha256) {
        let _ = std::fs::remove_file(&part);
        return Err(KErr {
            code: 3,
            msg: "the download does not match the store's checksum; nothing was added".into(),
        });
    }
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(anyhow::Error::from)?;
    }
    std::fs::copy(&part, dest).map_err(anyhow::Error::from)?;
    let _ = std::fs::remove_file(&part);
    Ok(())
}

/// Chrome's documented way to have an extension installed from outside.
pub(super) fn add_external(file: &Path) -> KResult {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(anyhow::Error::from)?;
    }
    std::fs::write(
        file,
        "{\"external_update_url\": \"https://clients2.google.com/service/update2/crx\"}\n",
    )
    .map_err(anyhow::Error::from)?;
    Ok(())
}

/// Move each copy to the Trash; a Sine mod also leaves Sine's records.
pub(super) fn remove(ctx: &Ctx, source: &str, id: &str, places: &[Place]) -> KResult {
    for p in places {
        if running(ctx, p.browser) {
            return Err(KErr::fail(format!(
                "{} is open; quit it and try again",
                browser::app(p.browser).0
            )));
        }
        if p.file.exists() {
            move_to_trash(ctx.r, &ctx.dirs, &p.file)?;
        }
        if source == "sine" {
            browser::forget_mod(&p.profile, id)?;
        }
    }
    Ok(())
}

/// A Chromium extension: kaika opens its page, the person clicks Remove.
pub(super) fn in_browser(ctx: &Ctx, source: &str, name: &str, id: &str, act: Act) -> KResult {
    let by_hand = KErr::fail(format!(
        "{name} is removed in the browser: {}",
        browser::how_to_remove(source, id)
    ));
    let Some(page) = browser::page(source, id) else {
        return Err(by_hand);
    };
    let app = browser::app(source).0;
    if act.dry_run {
        say(
            ctx,
            &format!("would open {page} in {app}, where you click Remove"),
        );
        return Ok(());
    }
    if !act.yes {
        if !tty() || ctx.json {
            return Err(by_hand);
        }
        if !ask(&format!(
            "kaika cannot delete {name} itself: {app} would put it back. Open its page so you can click Remove? [y/n] "
        )) {
            return Err(KErr::fail("cancelled; nothing changed"));
        }
    }
    let script =
        format!("tell application \"{app}\"\nactivate\nopen location \"{page}\"\nend tell");
    let out = ctx.r.run(&argv(&["osascript", "-e", &script]))?;
    if !out.ok() {
        return Err(by_hand);
    }
    step(ctx, &format!("Opened {name} in {app}: click Remove there"));
    Ok(())
}
