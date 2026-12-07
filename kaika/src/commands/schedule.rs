//! `kaika schedule`: two launchd user agents. One is the daily update check (`kaika outdated --notify`); the other
//! watches: it runs `kaika refresh` when something appears in an applications, package or add-on folder, at login and
//! hourly, so that `list`, `status` and `outdated` have their answers ready.
//!
//! Like macOS Software Update it only suggests: it refreshes the indexes, and when there are new updates it posts
//! one notification ("Run: kaika upgrade --all"). It never installs anything; you decide. It is a plain
//! LaunchAgent in `~/Library/LaunchAgents` (no daemon of kaika's own, nothing resident between runs); offline runs
//! exit 69 and stay quiet; everything it prints goes to `~/.kaika/logs/upgrade.log`.

use super::rows::{app_folders, bin_folders};
use super::{Ctx, KErr, KResult, say};
use crate::backend::editor::EDITORS;
use crate::browser;
use crate::paths::{brew_prefix, write_atomic};
use crate::runner::argv;
use serde_json::json;
use std::path::{Path, PathBuf};

/// The launchd label, and the agent file's name.
pub(super) const LABEL: &str = "io.kaika.upgrade";

/// The watching job's label.
pub(super) const WATCH_LABEL: &str = "io.kaika.watch";

/// Where the agent's plist lives; also how `doctor` knows whether the check is scheduled.
pub(super) fn agent_path(ctx: &Ctx) -> PathBuf {
    plist_path(ctx, LABEL)
}

/// The watching job's plist; whether results are kept ready goes by it.
pub(super) fn watch_path(ctx: &Ctx) -> PathBuf {
    plist_path(ctx, WATCH_LABEL)
}

fn plist_path(ctx: &Ctx, label: &str) -> PathBuf {
    ctx.dirs
        .home
        .join("Library/LaunchAgents")
        .join(format!("{label}.plist"))
}

/// Whether `launchd` currently has `label` loaded in the user's GUI domain.
pub(super) fn is_loaded(ctx: &Ctx, label: &str) -> bool {
    let target = format!("{}/{label}", launchd_target(ctx));
    ctx.r
        .run(&argv(&["launchctl", "print", &target]))
        .is_ok_and(|o| o.ok())
}

/// Reload an existing LaunchAgent plist with `launchctl bootstrap`.
pub(super) fn reload(ctx: &Ctx, label: &str) -> KResult<bool> {
    let file = plist_path(ctx, label);
    if !file.exists() {
        return Ok(false);
    }
    let target = launchd_target(ctx);
    let _ = ctx.r.run(&argv(&[
        "launchctl",
        "bootout",
        &format!("{target}/{label}"),
    ]));
    let code = ctx.r.run_live(&argv(&[
        "launchctl",
        "bootstrap",
        &target,
        &file.display().to_string(),
    ]))?;
    Ok(code == 0)
}

/// The folders whose contents change when something is installed.
fn watched(ctx: &Ctx) -> Vec<PathBuf> {
    let home = &ctx.dirs.home;
    let brew = brew_prefix();
    let mut v = app_folders(ctx);
    v.extend(["Cellar", "Caskroom", "lib/node_modules"].map(|d| brew.join(d)));
    v.extend(bin_folders(ctx));
    v.extend([".cargo/bin", ".local/share/uv/tools"].map(|d| home.join(d)));
    v.extend(EDITORS.iter().map(|e| home.join(e.ext_dir)));
    // Python packages, per interpreter version.
    for (libs, packages) in [
        (brew.join("lib"), "site-packages"),
        (home.join("Library/Python"), "lib/python/site-packages"),
    ] {
        let mut found: Vec<PathBuf> = std::fs::read_dir(libs)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .map(|e| e.path().join(packages))
            .filter(|p| p.is_dir())
            .collect();
        found.sort();
        v.extend(found);
    }
    v.extend(browser::folders(home));
    v.push(home.join("Library/LaunchAgents"));
    v.extend(["LaunchAgents", "LaunchDaemons"].map(|d| ctx.dirs.library.join(d)));
    v
}

pub(super) fn schedule(ctx: &Ctx, action: &str, at: &str, dry_run: bool) -> KResult {
    match action {
        "status" => status(ctx),
        "on" => turn_on(ctx, at, dry_run),
        _ => turn_off(ctx, dry_run),
    }
}

fn status(ctx: &Ctx) -> KResult {
    let agent = std::fs::read_to_string(agent_path(ctx)).ok();
    let watching = watch_path(ctx).exists();
    if ctx.json {
        let time = agent.as_deref().and_then(scheduled_time);
        println!(
            "{}",
            json!({
                "scheduled": agent.is_some(),
                "time": time.map(|(h, m)| format!("{h:02}:{m:02}")),
                "watching": watching,
                "upgrade_loaded": agent.is_some() && is_loaded(ctx, LABEL),
                "watch_loaded": watching && is_loaded(ctx, WATCH_LABEL),
                "log": log_path(ctx).display().to_string(),
            })
        );
        return Ok(());
    }
    match agent {
        Some(p) => {
            let (h, m) = scheduled_time(&p).unwrap_or((0, 0));
            say(
                ctx,
                &format!(
                    "scheduled: kaika checks for updates every day at {h:02}:{m:02} and notifies you; it installs nothing{} (log: {})",
                    if watching {
                        "; it watches what gets installed and keeps `list`, `status` and `outdated` ready"
                    } else {
                        ""
                    },
                    log_path(ctx).display()
                ),
            );
        }
        None => say(ctx, "not scheduled (kaika schedule on [--at HH:MM])"),
    }
    Ok(())
}

fn log_path(ctx: &Ctx) -> PathBuf {
    ctx.dirs.root.join("logs/upgrade.log")
}

fn turn_on(ctx: &Ctx, at: &str, dry_run: bool) -> KResult {
    let (h, m) = parse_time(at).map_err(KErr::usage)?;
    let exe = std::env::current_exe()
        .map_err(anyhow::Error::from)?
        .display()
        .to_string();
    let log = log_path(ctx);
    let brew = brew_prefix();
    let mut path_entries = vec![
        ctx.dirs.bin.display().to_string(),
        ctx.dirs.home.join(".local/bin").display().to_string(),
        ctx.dirs.home.join(".cargo/bin").display().to_string(),
        brew.join("opt/rustup/bin").display().to_string(),
        brew.join("bin").display().to_string(),
        brew.join("sbin").display().to_string(),
    ];
    if brew != Path::new("/opt/homebrew") {
        path_entries.push("/opt/homebrew/opt/rustup/bin".into());
        path_entries.push("/opt/homebrew/bin".into());
        path_entries.push("/opt/homebrew/sbin".into());
    }
    path_entries.extend(
        ["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"]
            .into_iter()
            .map(String::from),
    );
    let path = path_entries.join(":");
    let jobs = [
        (LABEL, plist(&exe, &log.display().to_string(), &path, h, m)),
        (
            WATCH_LABEL,
            watch_plist(&exe, &log.display().to_string(), &path, &watched(ctx)),
        ),
    ];
    let verb = if dry_run { "would " } else { "" };
    say(
        ctx,
        &format!(
            "{verb}schedule: write {} and load it with launchctl; checks for updates daily at {h:02}:{m:02} and notifies you (it installs nothing)",
            plist_path(ctx, LABEL).display()
        ),
    );
    say(
        ctx,
        &format!(
            "{verb}schedule: write {} and load it; watches what gets installed and keeps `list`, `status` and `outdated` ready",
            watch_path(ctx).display()
        ),
    );
    if dry_run {
        if ctx.json {
            println!(
                "{}",
                json!({
                    "action": "on",
                    "dry_run": true,
                    "time": format!("{h:02}:{m:02}"),
                    "plists": [plist_path(ctx, LABEL), watch_path(ctx)],
                })
            );
        }
        return Ok(());
    }
    let target = launchd_target(ctx);
    for (label, body) in jobs {
        let file = plist_path(ctx, label);
        for dir in [file.parent(), log.parent()].into_iter().flatten() {
            std::fs::create_dir_all(dir).map_err(anyhow::Error::from)?;
        }
        // Reload cleanly: an older copy is unloaded first, and not being loaded is fine.
        let _ = ctx.r.run(&argv(&[
            "launchctl",
            "bootout",
            &format!("{target}/{label}"),
        ]));
        write_atomic(&file, body.as_bytes()).map_err(anyhow::Error::from)?;
        let code = ctx.r.run_live(&argv(&[
            "launchctl",
            "bootstrap",
            &target,
            &file.display().to_string(),
        ]))?;
        if code != 0 {
            let _ = std::fs::remove_file(&file); // `status` and `doctor` would claim a job that never loaded
            return Err(KErr::fail(format!(
                "launchctl could not load {} (exit {code})",
                file.display()
            )));
        }
    }
    if ctx.json {
        println!(
            "{}",
            json!({
                "action": "on",
                "scheduled": true,
                "time": format!("{h:02}:{m:02}"),
                "plists": [plist_path(ctx, LABEL), watch_path(ctx)],
            })
        );
    } else {
        say(ctx, &format!("scheduled daily at {h:02}:{m:02}"));
    }
    Ok(())
}

fn turn_off(ctx: &Ctx, dry_run: bool) -> KResult {
    let there: Vec<&str> = [LABEL, WATCH_LABEL]
        .into_iter()
        .filter(|l| plist_path(ctx, l).exists())
        .collect();
    if there.is_empty() {
        if ctx.json {
            println!(
                "{}",
                json!({ "action": "off", "scheduled": false, "removed": [] })
            );
        } else {
            say(ctx, "not scheduled");
        }
        return Ok(());
    }
    let mut removed = vec![];
    for label in there {
        let file = plist_path(ctx, label);
        say(
            ctx,
            &format!(
                "{}schedule: unload and remove {}",
                if dry_run { "would " } else { "" },
                file.display()
            ),
        );
        if !dry_run {
            remove(ctx, label)?;
        }
        removed.push(file);
    }
    if ctx.json {
        println!(
            "{}",
            json!({ "action": "off", "dry_run": dry_run, "removed": removed })
        );
    } else if !dry_run {
        say(ctx, "schedule removed");
    }
    Ok(())
}

/// Unload an agent and delete its file, if it is there.
fn remove(ctx: &Ctx, label: &str) -> KResult {
    let file = plist_path(ctx, label);
    if !file.exists() {
        return Ok(());
    }
    let _ = ctx.r.run(&argv(&[
        "launchctl",
        "bootout",
        &format!("{}/{label}", launchd_target(ctx)),
    ]));
    std::fs::remove_file(&file).map_err(anyhow::Error::from)?;
    Ok(())
}

/// `gui/<uid>`: the per-user launchd domain.
fn launchd_target(ctx: &Ctx) -> String {
    let uid = ctx
        .r
        .run(&argv(&["id", "-u"]))
        .map(|o| o.stdout.trim().to_string())
        .unwrap_or_default();
    format!("gui/{}", if uid.is_empty() { "501" } else { &uid })
}

/// `HH:MM`, 24-hour.
fn parse_time(s: &str) -> Result<(u8, u8), String> {
    let bad = || format!("'{s}' is not a time of day; use HH:MM, for example 03:30");
    let (h, m) = s.split_once(':').ok_or_else(bad)?;
    if h.is_empty()
        || m.is_empty()
        || h.len() > 2
        || m.len() > 2
        || !(h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()))
    {
        return Err(bad());
    }
    let (h, m): (u8, u8) = (h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?);
    if h > 23 || m > 59 {
        return Err(bad());
    }
    Ok((h, m))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The launchd job definition. `path` is the PATH the job runs with, so brew, npm, uv and mas are found.
fn plist(exe: &str, log: &str, path: &str, hour: u8, minute: u8) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>outdated</string>
    <string>--notify</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict><key>PATH</key><string>{path}</string></dict>
  <key>StartCalendarInterval</key>
  <dict><key>Hour</key><integer>{hour}</integer><key>Minute</key><integer>{minute}</integer></dict>
  <key>StandardOutPath</key><string>{log}</string>
  <key>StandardErrorPath</key><string>{log}</string>
  <key>ProcessType</key><string>Background</string>
  <key>LowPriorityIO</key><true/>
</dict>
</plist>
"#,
        exe = xml_escape(exe),
        log = xml_escape(log),
        path = xml_escape(path),
    )
}

/// The watching job: `refresh` looks, saves, and installs nothing.
fn watch_plist(exe: &str, log: &str, path: &str, watch: &[PathBuf]) -> String {
    let watch: String = watch
        .iter()
        .map(|p| {
            format!(
                "    <string>{}</string>\n",
                xml_escape(&p.display().to_string())
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{WATCH_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>refresh</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict><key>PATH</key><string>{path}</string></dict>
  <key>WatchPaths</key>
  <array>
{watch}  </array>
  <key>RunAtLoad</key><true/>
  <key>StartInterval</key><integer>3600</integer>
  <key>StandardOutPath</key><string>/dev/null</string>
  <key>StandardErrorPath</key><string>{log}</string>
  <key>ProcessType</key><string>Background</string>
  <key>LowPriorityIO</key><true/>
</dict>
</plist>
"#,
        exe = xml_escape(exe),
        log = xml_escape(log),
        path = xml_escape(path),
    )
}

/// The time a plist is set for, read back from its text.
fn scheduled_time(plist: &str) -> Option<(u8, u8)> {
    let num = |key: &str| -> Option<u8> {
        let after = plist.split_once(&format!("<key>{key}</key><integer>"))?.1;
        after.split_once("</integer>")?.0.parse().ok()
    };
    Some((num("Hour")?, num("Minute")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_hh_mm_on_a_24_hour_clock() {
        assert_eq!(parse_time("03:30"), Ok((3, 30)));
        assert_eq!(parse_time("3:05"), Ok((3, 5)));
        assert_eq!(parse_time("23:59"), Ok((23, 59)));
        for bad in [
            "24:00", "12:60", "noon", "12", "12:", ":30", "-1:00", "012:00", "12:300",
        ] {
            assert!(parse_time(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_job_only_checks_and_notifies_at_the_chosen_time() {
        let p = plist(
            "/Users/me/.cargo/bin/kaika",
            "/Users/me/.kaika/logs/upgrade.log",
            "/opt/homebrew/bin:/usr/bin",
            3,
            30,
        );
        assert!(
            !p.contains("<string>upgrade</string>") && !p.contains("--yes"),
            "the job must never install: {p}"
        );
        for want in [
            "<string>io.kaika.upgrade</string>",
            "<string>outdated</string>",
            "<string>--notify</string>",
            "<integer>3</integer>",
            "<integer>30</integer>",
            "/opt/homebrew/bin:/usr/bin",
        ] {
            assert!(p.contains(want), "{want} missing from {p}");
        }
        assert_eq!(scheduled_time(&p), Some((3, 30)));
    }

    #[test]
    fn paths_with_markup_characters_cannot_break_the_file() {
        let p = plist("/a&b/<kaika>", "/l.log", "/bin", 0, 0);
        assert!(p.contains("/a&amp;b/&lt;kaika&gt;") && !p.contains("<kaika>"));
    }
}
