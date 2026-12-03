//! Showing a plan, getting the go-ahead, and carrying it out.

use super::{Ctx, KErr, KResult, say};
use crate::backend;
use crate::cli::Act;
use crate::direct::{self, DErr, Job};
use crate::manifest::{Entry, Manifest, now};
use crate::plan::{Action, Decision, Plan, decide};
use crate::recipe;
use std::io::{IsTerminal, Read, Write};

/// Is there a terminal to ask? `KAIKA_ASSUME_TTY=1` makes the prompt readable from stdin (tests).
fn tty() -> bool {
    std::env::var("KAIKA_ASSUME_TTY").as_deref() == Ok("1") || std::io::stdin().is_terminal()
}

fn prompt() -> bool {
    ask("Proceed? [y/n] ")
}

/// A yes-or-no question answered by one keypress, as Homebrew asks it: no Return needed.
fn ask(question: &str) -> bool {
    print!("{question}");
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

/// Show the plan, ask for the go-ahead unless `-y`, and run it. `-n` shows it and stops; with no terminal and no
/// `-y` nothing runs and the exit code is 4.
pub(super) fn run_plan(ctx: &Ctx, plan: Plan, act: Act) -> KResult {
    if confirm(ctx, &plan, act)? {
        execute(ctx, &plan)?;
    }
    Ok(())
}

/// Whether to run the plan. Prints it when it is shown.
fn confirm(ctx: &Ctx, plan: &Plan, act: Act) -> KResult<bool> {
    if plan.is_empty() {
        say(ctx, "nothing to do");
        return Ok(false);
    }
    let show = |ctx: &Ctx| {
        if ctx.json {
            println!("{}", plan.to_json());
        } else {
            print!("{}", plan.render());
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
                print!("{}", plan.render());
            }
            Ok(true)
        }
    }
}

/// Carry out each action in order, stopping at the first failure. The manifest is written after every change that
/// touches it, so an interrupted plan leaves a manifest that matches what was done.
fn execute(ctx: &Ctx, plan: &Plan) -> KResult {
    let mut m = Manifest::load(&ctx.dirs)?;
    for a in &plan.actions {
        match a {
            Action::Cmd { argv, .. } => run_backend_command(ctx, argv)?,
            Action::Direct(job) => install_direct(ctx, &mut m, job)?,
            Action::Record {
                source,
                name,
                reference,
                resolved_by,
            } => {
                record_backend_install(ctx, &mut m, source, name, reference, resolved_by)?;
            }
            Action::Unrecord { source, name } => {
                m.remove(source, name);
                m.save()?;
            }
            Action::RemoveDirect { entry, zap } => remove_direct(ctx, &mut m, entry, *zap)?,
        }
    }
    Ok(())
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
fn install_direct(ctx: &Ctx, m: &mut Manifest, job: &Job) -> KResult {
    let inst = match direct::run(ctx.r, &ctx.dirs, job) {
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
        Err(DErr::Other(e)) => return Err(e.into()),
    };
    if !inst.overridden.is_empty() {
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
    say(ctx, &format!("installed {} {at}{team}", job.name));
    if job.is_bare_program() {
        offer_to_run(
            ctx,
            &job.name,
            &std::path::Path::new(&inst.path).join(&job.name),
        )?;
    }
    Ok(())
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
) -> KResult {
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
        name,
        source: source.into(),
        version,
        reference: reference.into(),
        resolved_by: resolved_by.into(),
        installed_at: now(),
        ..Default::default()
    });
    m.save()?;
    Ok(())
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
    say(ctx, &format!("removed {}", entry.name));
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
