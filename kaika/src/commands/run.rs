//! Showing a plan, getting the go-ahead, and carrying it out.

use super::addons;
use super::{Ctx, KErr, KResult, lock, say, step};
use crate::backend;
use crate::cli::Act;
use crate::direct::{self, DErr, Job};
use crate::manifest::{Entry, Manifest, now};
use crate::plan::{ARROW, Action, Decision, Plan, arrow, decide};
use crate::recipe;
use crate::runner::argv;
use serde_json::json;
use std::io::{BufRead, IsTerminal, Read, Write};

/// Is there a terminal to ask? `KAIKA_ASSUME_TTY=1` makes the prompt readable from stdin (tests).
pub(super) fn tty() -> bool {
    std::env::var("KAIKA_ASSUME_TTY").as_deref() == Ok("1") || std::io::stdin().is_terminal()
}

fn prompt() -> bool {
    ask("Proceed? [y/n] ")
}

/// A yes-or-no question answered by one keypress, as Homebrew asks it: no Return needed.
pub(super) fn ask(question: &str) -> bool {
    print!("{}", crate::ui::fit(question));
    let _ = std::io::stdout().flush();
    let _keys = keys::Immediate::on_stdin();
    read_answer(&mut std::io::stdin().lock(), &mut std::io::stdout())
}

/// `y` is yes; `n`, Escape, Ctrl-C, Ctrl-D and the end of input are no; any other key asks again.
fn read_answer(input: &mut impl Read, out: &mut impl Write) -> bool {
    loop {
        let mut key = [0u8];
        let answer = match input.read(&mut key) {
            Ok(1) => match key[0].to_ascii_lowercase() {
                b'y' => Some(true),
                b'n' | 0x1b | 0x03 | 0x04 => Some(false),
                _ => None,
            },
            _ => Some(false),
        };
        match answer {
            Some(yes) => {
                let _ = writeln!(out, "{}", if yes { "y" } else { "n" });
                return yes;
            }
            None => {
                let _ = writeln!(
                    out,
                    "\nInvalid input. Please press 'y' to proceed, or 'n' to abort."
                );
            }
        }
        let _ = out.flush();
    }
}

mod keys {
    /// While this lives, a terminal on stdin hands over each key as it is pressed, unechoed, and Ctrl-C arrives as a
    /// key (so the terminal is always put back). Does nothing when stdin is not a terminal.
    pub struct Immediate(Option<libc::termios>);

    impl Immediate {
        pub fn on_stdin() -> Immediate {
            // SAFETY: `termios` is plain data that `tcgetattr` fills; both calls only touch file descriptor 0.
            unsafe {
                let mut old: libc::termios = std::mem::zeroed();
                if libc::tcgetattr(0, &mut old) != 0 {
                    return Immediate(None);
                }
                let mut new = old;
                new.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG);
                new.c_cc[libc::VMIN] = 1;
                new.c_cc[libc::VTIME] = 0;
                Immediate((libc::tcsetattr(0, libc::TCSANOW, &new) == 0).then_some(old))
            }
        }
    }

    impl Drop for Immediate {
        fn drop(&mut self) {
            if let Some(old) = &self.0 {
                // SAFETY: restores the settings read from the same descriptor.
                unsafe { libc::tcsetattr(0, libc::TCSANOW, old) };
            }
        }
    }
}

/// Ask the user to pick `1..=count` at a terminal, or cancel with empty/0/`q`.
pub(super) fn pick_number(question: &str, count: usize) -> Option<usize> {
    print!("{}", crate::ui::fit(question));
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let stdin = std::io::stdin();
    let mut locked = stdin.lock();
    if locked.read_line(&mut line).is_err() {
        return None;
    }
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("q") || trimmed == "0" {
        return None;
    }
    trimmed
        .parse::<usize>()
        .ok()
        .filter(|&n| n >= 1 && n <= count)
        .map(|n| n - 1)
}

/// Show the plan, ask for the go-ahead unless `-y`, and run it. `-n` shows it and stops; with no terminal and no
/// `-y` nothing runs and the exit code is 4.
/// Says whether the plan ran.
pub(super) fn run_plan(ctx: &Ctx, plan: Plan, act: Act) -> KResult<bool> {
    run_plan_around(ctx, plan, act, || {}, || {})
}

/// Like [`run_plan`], running `before` right before execution (only after confirmation) and `after` once execution
/// finishes (even if a step failed). Acquires the exclusive lock only for execution, never across interactive prompts.
pub(super) fn run_plan_around(
    ctx: &Ctx,
    plan: Plan,
    act: Act,
    before: impl FnOnce(),
    after: impl FnOnce(),
) -> KResult<bool> {
    let go = confirm(ctx, &plan, act)?;
    if go {
        let _held = lock::wait(ctx)?;
        before();
        let res = execute(ctx, &plan);
        after();
        let done = res?;
        if ctx.json {
            let done_text: Vec<String> = done.iter().map(Done::describe).collect();
            println!(
                "{}",
                json!({
                    "title": plan.title,
                    "actions": plan.actions.iter().map(Action::describe).collect::<Vec<_>>(),
                    "warnings": plan.warnings,
                    "done": done_text,
                    "ok": true,
                })
            );
        }
    }
    Ok(go)
}

/// Whether to run the plan. Prints it when it is shown.
fn confirm(ctx: &Ctx, plan: &Plan, act: Act) -> KResult<bool> {
    if plan.is_empty() {
        if ctx.json {
            println!(
                "{}",
                json!({
                    "title": plan.title,
                    "actions": [],
                    "warnings": plan.warnings,
                    "done": [],
                    "ok": true,
                })
            );
            return Ok(false);
        }
        // What kept something out of the plan still matters (a download from another vendor, a held-back package).
        for w in &plan.warnings {
            say(ctx, &format!("warning: {w}"));
        }
        say(ctx, "nothing to do");
        return Ok(false);
    }
    let show = |ctx: &Ctx| {
        if ctx.json {
            println!("{}", plan.to_json());
        } else {
            print_plan(plan);
        }
    };
    let d = decide(act.dry_run, act.yes, tty(), || {
        if !ctx.json {
            show(ctx);
        }
        prompt()
    });
    match d {
        Decision::DryRun => {
            show(ctx);
            Ok(false)
        }
        Decision::NeedsConfirmation => {
            show(ctx);
            Err(KErr {
                code: 4,
                msg: "confirmation needed but there is no terminal to ask; nothing changed. Re-run with -y to proceed, or -n to only see the plan".into(),
            })
        }
        Decision::Cancelled => Err(KErr::fail("cancelled; nothing changed")),
        Decision::Run => {
            if act.yes && !ctx.quiet && !ctx.json {
                print_plan(plan);
            }
            Ok(true)
        }
    }
}

fn print_plan(plan: &Plan) {
    print!(
        "{}",
        crate::ui::fit(&plan.render()).replacen(ARROW, arrow(), 1)
    );
}

/// What one finished action changed, for the summary.
enum Done {
    Installed {
        name: String,
        undo: bool,
    },
    Upgraded(String),
    Adopted(String),
    Removed(String),
    HandedOver(String),
    /// Homebrew could not take the app over.
    Kept(String),
    /// A browser extension, which the person still has to allow.
    Added(String),
}

impl Done {
    fn describe(&self) -> String {
        match self {
            Done::Installed { name, .. } => format!("installed {name}"),
            Done::Upgraded(name) => format!("upgraded {name}"),
            Done::Adopted(name) => format!("adopted {name}"),
            Done::Removed(name) => format!("removed {name}"),
            Done::HandedOver(name) => format!("handed {name} to Homebrew"),
            Done::Kept(name) => format!("left {name} as it is"),
            Done::Added(name) => format!("added {name} (switched off until you allow it)"),
        }
    }
}

/// What was done, and the command that takes back what was installed.
fn summary(done: &[Done]) -> String {
    let what: Vec<String> = done.iter().map(Done::describe).collect();
    let undo: Vec<&str> = done
        .iter()
        .filter_map(|d| match d {
            Done::Installed { name, undo: true } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let mut s = format!("Summary: {}", what.join(", "));
    if !undo.is_empty() {
        let names: Vec<String> = undo.iter().map(|n| shell_word(n)).collect();
        s += &format!(". Undo: kaika uninstall {}", names.join(" "));
    }
    s
}

/// A name as it can be pasted into a shell.
fn shell_word(s: &str) -> String {
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.@/:".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Carry out each action in order. A failure stops the plan and says what had been done by then, unless the steps are
/// independent: then the rest still run and every failure is reported at the end.
fn execute(ctx: &Ctx, plan: &Plan) -> KResult<Vec<Done>> {
    let mut m = Manifest::load(&ctx.dirs)?;
    let mut done = vec![];
    let mut failed: Vec<KErr> = vec![];
    let mut dirty_adopt = false;
    for a in &plan.actions {
        if dirty_adopt && !matches!(a, Action::Adopt { .. }) {
            m.save()?;
            dirty_adopt = false;
        }
        if let Err(mut e) = perform(ctx, &mut m, a, &mut done, &mut dirty_adopt) {
            if dirty_adopt {
                let _ = m.save();
                dirty_adopt = false;
            }
            if plan.keep_going {
                eprintln!("{}", crate::ui::fit(&format!("failed: {}", e.msg)));
                failed.push(e);
                continue;
            }
            if !done.is_empty() {
                let what: Vec<String> = done.iter().map(Done::describe).collect();
                e.msg += &format!("\nalready done before this: {}", what.join(", "));
            }
            return Err(e);
        }
    }
    if dirty_adopt {
        m.save()?;
    }
    if !done.is_empty() {
        step(ctx, &summary(&done));
    }
    let Some(first) = failed.first() else {
        return Ok(done);
    };
    Err(KErr {
        code: first.code,
        msg: format!(
            "{} of {} steps failed; the others ran:\n{}",
            failed.len(),
            plan.actions.len(),
            failed
                .iter()
                .map(|e| format!("  - {}", e.msg))
                .collect::<Vec<_>>()
                .join("\n")
        ),
    })
}

/// One action. External side effects flush the manifest immediately so an interrupted plan stays consistent;
/// pure manifest adoptions batch their save at the end of the run.
fn perform(
    ctx: &Ctx,
    m: &mut Manifest,
    a: &Action,
    done: &mut Vec<Done>,
    dirty_adopt: &mut bool,
) -> KResult {
    match a {
        Action::Cmd { argv, .. } => {
            step(ctx, &format!("Running {}", argv.join(" ")));
            run_backend_command(ctx, argv)?;
        }
        Action::Direct(job) => install_direct(ctx, m, job, done)?,
        Action::Record {
            source,
            name,
            reference,
            resolved_by,
        } => {
            let name = record_backend_install(ctx, m, source, name, reference, resolved_by)?;
            done.push(Done::Installed { name, undo: true });
        }
        Action::Adopt { entry, recipe, .. } => {
            if let Some(rec) = recipe {
                recipe::save_learned(&ctx.dirs, rec)?;
            }
            m.upsert((**entry).clone());
            *dirty_adopt = true;
            done.push(Done::Adopted(entry.name.clone()));
        }
        Action::Unrecord { source, name } => {
            m.remove(source, name);
            m.save()?;
            done.push(Done::Removed(name.clone()));
        }
        Action::HandOver { name, token } => hand_over(ctx, m, name, token, done)?,
        Action::Restart { apps } => super::restart::perform(ctx, apps)?,
        Action::Quit { browser } => addons::quit(ctx, browser)?,
        Action::RemoveAddon {
            source,
            id,
            name,
            places,
        } => {
            step(ctx, &format!("Removing {name}"));
            addons::remove(ctx, source, id, places)?;
            if m.remove(source, name) || m.remove(source, id) {
                m.save()?;
            }
            done.push(Done::Removed(name.clone()));
        }
        Action::Reopen { browser } => addons::open(ctx, browser)?,
        Action::AddFile {
            browser,
            id,
            name,
            version,
            url,
            sha256,
            dest,
        } => {
            step(ctx, &format!("Downloading and verifying {name}"));
            addons::add_file(ctx, url, sha256, dest)?;
            m.upsert(Entry {
                name: name.clone(),
                source: (*browser).into(),
                version: version.clone(),
                path: dest.display().to_string(),
                reference: id.clone(),
                resolved_by: "browser store".into(),
                installed_at: now(),
                ..Default::default()
            });
            m.save()?;
            done.push(Done::Added(name.clone()));
        }
        Action::AddExternal {
            browser,
            id,
            name,
            file,
        } => {
            step(ctx, &format!("Adding {name}"));
            addons::add_external(file)?;
            m.upsert(Entry {
                name: name.clone(),
                source: (*browser).into(),
                path: file.display().to_string(),
                reference: id.clone(),
                resolved_by: "browser store".into(),
                installed_at: now(),
                ..Default::default()
            });
            m.save()?;
            done.push(Done::Added(name.clone()));
        }
        Action::RemoveDirect { entry, zap } => {
            step(ctx, &format!("Removing {}", entry.name));
            remove_direct(ctx, m, entry, *zap)?;
            done.push(Done::Removed(entry.name.clone()));
        }
    }
    Ok(())
}

/// Homebrew takes over an app that is already there, then upgrades it. Taking over can fail for reasons nobody can fix
/// from here (macOS protects some apps from being changed, even by root), so that leaves the app as it is, remembers
/// not to try again unasked, and is not an error.
fn hand_over(
    ctx: &Ctx,
    m: &mut Manifest,
    name: &str,
    token: &str,
    done: &mut Vec<Done>,
) -> KResult {
    let adopt = argv(&["brew", "install", "--cask", "--adopt", token]);
    step(ctx, &format!("Running {}", adopt.join(" ")));
    let Some(entry) = m.get("direct", name).cloned() else {
        return Err(KErr::fail("manifest entry missing"));
    };
    if let Err(e) = run_backend_command(ctx, &adopt) {
        if !std::path::Path::new(&entry.path).exists() {
            return Err(e); // the app itself is gone: that is not something to pass over
        }
        m.upsert(Entry {
            update_source: format!("kept:{token}"),
            ..entry
        });
        m.save()?;
        say(
            ctx,
            &format!(
                "{name}: Homebrew could not take it over, so it is left as it is. macOS protects some apps from being changed; `kaika upgrade {name}` tries again."
            ),
        );
        done.push(Done::Kept(name.into()));
        return Ok(());
    }
    m.remove("direct", name);
    record_backend_install(ctx, m, "cask", token, token, "adopted")?;
    done.push(Done::HandedOver(name.into()));
    let upgrade = argv(&["brew", "upgrade", "--cask", token]);
    step(ctx, &format!("Running {}", upgrade.join(" ")));
    run_backend_command(ctx, &upgrade)
}

fn run_backend_command(ctx: &Ctx, argv: &[String]) -> KResult {
    let code = ctx.r.run_live(argv)?;
    if code == 0 {
        return Ok(());
    }
    let hint = if backend::mas::is_mas(argv) {
        format!("; {}", backend::mas::SIGN_IN_HINT)
    } else {
        String::new()
    };
    Err(KErr::fail(format!(
        "`{}` failed (exit {code}){hint}",
        argv.join(" ")
    )))
}

/// Download, verify and install a vendor download, then record it (and the recipe it was found by).
fn install_direct(ctx: &Ctx, m: &mut Manifest, job: &Job, done: &mut Vec<Done>) -> KResult {
    let version = if job.version.is_empty() {
        String::new()
    } else {
        format!(" v{}", job.version)
    };
    step(
        ctx,
        &format!("Downloading and verifying {}{version}", job.name),
    );
    let progress = std::io::stderr().is_terminal() && !ctx.quiet && !ctx.json;
    let inst = match direct::run(ctx.r, &ctx.dirs, job, progress) {
        Ok(i) => i,
        Err(DErr::Verify(failures)) => {
            let list = failures
                .iter()
                .map(|x| format!("  - {x}"))
                .collect::<Vec<_>>()
                .join("\n");
            return Err(KErr {
                code: 3,
                msg: format!(
                    "verification failed for {}; nothing was installed:\n{list}\n(-f overrides this, at your own risk)",
                    job.name
                ),
            });
        }
        Err(DErr::Other(e)) => {
            return Err(KErr::fail(format!("installing {} failed: {e:#}", job.name)));
        }
    };
    if inst.overridden.is_empty() {
        step(ctx, &format!("Verified: {}", verified(job, &inst.team_id)));
    } else {
        eprintln!("WARNING: verification failed and was overridden with -f:");
        for f in &inst.overridden {
            eprintln!("  - {f}");
        }
    }
    m.upsert(Entry {
        name: job.name.clone(),
        source: "direct".into(),
        version: job.version.clone(),
        path: inst.path.clone(),
        reference: job.url.clone(),
        team_id: inst.team_id.clone(),
        update_source: job.update_source.clone(),
        resolved_by: job.resolved_by.clone(),
        installed_at: now(),
    });
    m.save()?;
    if let Some(rec) = &job.learned {
        recipe::save_learned(&ctx.dirs, rec)?;
    }
    let team = if inst.team_id.is_empty() {
        String::new()
    } else {
        format!(" (signed by Team ID {})", inst.team_id)
    };
    let at = if inst.path.is_empty() {
        String::new()
    } else {
        format!("at {}", inst.path)
    };
    say(ctx, &format!("    installed {} {at}{team}", job.name));
    done.push(if job.upgrade {
        Done::Upgraded(job.name.clone())
    } else {
        Done::Installed {
            name: job.name.clone(),
            undo: !inst.path.is_empty(), // a `.pkg` has its own uninstaller
        }
    });
    if job.is_bare_program() {
        offer_to_run(
            ctx,
            &job.name,
            &std::path::Path::new(&inst.path).join(&job.name),
        )?;
    }
    Ok(())
}

/// What the checks that passed cover, by kind of download.
fn verified(job: &Job, team: &str) -> String {
    let mut checks = vec![];
    if job.is_signed_kind() {
        checks.push("signature".to_string());
        checks.push("notarization".to_string());
    }
    if job.sha256.is_some() {
        checks.push("published checksum".to_string());
    }
    if !team.is_empty() {
        checks.push(format!("Team ID {team}"));
    }
    checks.join(", ")
}

/// A bare program is often an installer that changes other apps, so running it is its own question: asked only at a
/// terminal, and never answered by `-y`.
fn offer_to_run(ctx: &Ctx, name: &str, program: &std::path::Path) -> KResult {
    let program = program.to_string_lossy().into_owned();
    let question = format!(
        "Run {name} now? It is an unsigned program and can change your Mac or other apps. [y/N] "
    );
    if !tty() || ctx.json || !ask(&question) {
        say(
            ctx,
            &format!("{name} was not run. To run it yourself: {program}"),
        );
        return Ok(());
    }
    match ctx.r.run_live(std::slice::from_ref(&program))? {
        0 => Ok(()),
        code => Err(KErr::fail(format!(
            "{name} is installed, but running it exited with {code}"
        ))),
    }
}

/// Record what the backend now reports: an App Store listing's name differs from the installed app's.
fn record_backend_install(
    ctx: &Ctx,
    m: &mut Manifest,
    source: &str,
    name: &str,
    reference: &str,
    resolved_by: &str,
) -> KResult<String> {
    let found = backend::by_id(source).and_then(|b| {
        b.installed(ctx.r)
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name) || p.reference == reference)
    });
    let version = found
        .as_ref()
        .map(|p| p.version.clone())
        .unwrap_or_default();
    let name = found.map_or_else(|| name.to_string(), |p| p.name);
    m.upsert(Entry {
        name: name.clone(),
        source: source.into(),
        version,
        reference: reference.into(),
        resolved_by: resolved_by.into(),
        installed_at: now(),
        ..Default::default()
    });
    m.save()?;
    Ok(name)
}

fn remove_direct(ctx: &Ctx, m: &mut Manifest, entry: &Entry, zap: bool) -> KResult {
    let gone = direct::uninstall(ctx.r, &ctx.dirs, entry, zap)?;
    m.remove("direct", &entry.name);
    m.save()?;
    if ctx.verbose {
        for g in gone {
            say(ctx, &format!("removed {g}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::read_answer;

    fn answer(keys: &str) -> (bool, String, usize) {
        let mut input = std::io::Cursor::new(keys.as_bytes());
        let mut out = vec![];
        let yes = read_answer(&mut input, &mut out);
        (
            yes,
            String::from_utf8(out).unwrap(),
            input.position() as usize,
        )
    }

    #[test]
    fn one_key_answers_and_nothing_more_is_read() {
        for (keys, yes) in [("y\n", true), ("Y", true), ("n", false), ("N", false)] {
            let (got, _, read) = answer(keys);
            assert_eq!((got, read), (yes, 1), "{keys:?}");
        }
    }

    #[test]
    fn escape_interrupts_and_end_of_input_are_no() {
        for keys in ["\x1b", "\x03", "\x04", ""] {
            assert!(!answer(keys).0, "{keys:?}");
        }
    }

    #[test]
    fn other_keys_ask_again_and_return_is_not_an_answer() {
        let (yes, out, read) = answer("x\ny");
        assert!(yes && read == 3, "{out}");
        assert_eq!(out.matches("Invalid input").count(), 2);
    }
}
