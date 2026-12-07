//! `kaika restart`: quit running apps the way their own Quit menu would, then open them again. Handy after an
//! upgrade, since an app keeps running the version it started with.
//!
//! The terminal kaika runs in (and any other app it runs inside, such as Claude) is left alone: quitting it would
//! end this very command. Nothing is forced: an app that is asking whether to save stays open, and is not reopened.

use super::run::run_plan;
use super::{Ctx, KErr, KResult, say, step};
use crate::cli::Act;
use crate::net;
use crate::plan::{Action, Plan};
use crate::runner::{Runner, argv};
use crate::select::norm;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// An app that is running now.
#[derive(Debug, Clone, PartialEq)]
pub struct Running {
    pub name: String,
    pub path: String,
    pub bundle_id: String,
    pub pid: i32,
}

/// The apps `lsappinfo` lists that a person would call an app: the ones with a Dock icon and the menu bar ones, not
/// system services, helpers inside other apps, or Finder (which cannot be quit).
pub(super) fn parse_running(text: &str) -> Vec<Running> {
    let mut found = vec![];
    // Each entry starts with ` 12) "Name" ASN:...`, and the lines under it are indented further.
    let starts = |l: &str| {
        let t = l.trim_start();
        t.split_once(')')
            .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            && !l.starts_with("    ")
    };
    let mut blocks: Vec<String> = vec![];
    for line in text.lines() {
        match blocks.last_mut() {
            Some(b) if !starts(line) => {
                b.push('\n');
                b.push_str(line);
            }
            _ => blocks.push(line.to_string()),
        }
    }
    for block in blocks.iter().filter(|b| b.contains("ASN:")) {
        let field = |key: &str| {
            block
                .lines()
                .find_map(|l| l.trim().strip_prefix(key))
                .map(|v| v.trim().trim_matches('"').to_string())
                .filter(|v| !v.starts_with("[ NULL"))
        };
        let (Some(path), Some(id)) = (field("bundle path="), field("bundleID=")) else {
            continue;
        };
        let kind = block
            .split("type=\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .unwrap_or_default();
        let pid = block
            .split("pid = ")
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .and_then(|p| p.parse::<i32>().ok());
        let name = block.split('"').nth(1).unwrap_or_default().to_string();
        let system = path.starts_with("/System/Library/") || path.starts_with("/usr/");
        let wanted = match kind {
            "Foreground" => true,
            // Menu bar apps count, but not the services macOS runs for itself.
            "UIElement" => !system && !path.starts_with("/System/"),
            _ => false,
        };
        let top_level = path.ends_with(".app") && path.matches(".app").count() == 1;
        if let (true, true, Some(pid)) = (wanted, top_level, pid)
            && id != "com.apple.finder"
            && !name.is_empty()
        {
            found.push(Running {
                name,
                path,
                bundle_id: id,
                pid,
            });
        }
    }
    found
}

/// Every process that this one runs inside, nearest first.
fn ancestors(r: &dyn Runner) -> HashSet<i32> {
    let table = r
        .run(&argv(&["ps", "-axo", "pid=,ppid="]))
        .map(|o| o.stdout)
        .unwrap_or_default();
    let parent: HashMap<i32, i32> = table
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace().map(|n| n.parse::<i32>().ok());
            Some((w.next()??, w.next()??))
        })
        .collect();
    let mut chain = HashSet::new();
    let mut at = std::process::id() as i32;
    while let Some(&up) = parent.get(&at) {
        if up <= 1 || !chain.insert(up) {
            break;
        }
        at = up;
    }
    chain
}

/// The running apps to restart, and the ones left alone because kaika runs inside them.
fn choose(r: &dyn Runner, running: Vec<Running>, wanted: &[String]) -> (Vec<Running>, Vec<String>) {
    let inside = ancestors(r);
    // The app that started this process says so, when the chain of parents is broken.
    let host = std::env::var("__CFBundleIdentifier").unwrap_or_default();
    let (mut restart, mut kept) = (vec![], vec![]);
    for app in running {
        if !wanted.is_empty()
            && !wanted
                .iter()
                .any(|w| norm(w) == norm(&app.name) || w.eq_ignore_ascii_case(&app.bundle_id))
        {
            continue;
        }
        if inside.contains(&app.pid) || (!host.is_empty() && host == app.bundle_id) {
            kept.push(app.name);
        } else {
            restart.push(app);
        }
    }
    (restart, kept)
}

/// Currently running top-level GUI apps (empty if `lsappinfo` is unavailable).
pub(super) fn running_apps(ctx: &Ctx) -> Vec<Running> {
    ctx.r
        .run(&argv(&["lsappinfo", "list"]))
        .map(|o| parse_running(&o.stdout))
        .unwrap_or_default()
}

pub(super) fn restart(ctx: &Ctx, names: &[String], all: bool, act: Act) -> KResult {
    if names.is_empty() && !all {
        return Err(KErr::usage(
            "name the apps to restart, or pass --all for every running app",
        ));
    }
    let listing = ctx
        .r
        .run(&argv(&["lsappinfo", "list"]))
        .map_err(|e| KErr::fail(format!("could not list the running apps: {e}")))?
        .stdout;
    let (apps, kept) = choose(
        ctx.r,
        parse_running(&listing),
        if all { &[] } else { names },
    );
    if apps.is_empty() {
        let what = if all {
            "no other app is running"
        } else {
            "none of those is running"
        };
        say(ctx, &format!("nothing to restart: {what}"));
        return Ok(());
    }
    let mut plan = Plan {
        title: "restart apps".into(),
        actions: vec![Action::Restart { apps }],
        warnings: vec![],
        keep_going: false,
    };
    if !kept.is_empty() {
        plan.warnings.push(format!(
            "left open, since kaika runs inside it: {}",
            kept.join(", ")
        ));
    }
    run_plan(ctx, plan, act)?;
    Ok(())
}

/// Quit these apps politely, wait for them, and open again the ones that quit.
pub(super) fn perform(ctx: &Ctx, apps: &[Running]) -> KResult {
    step(ctx, &format!("Quitting {} apps", apps.len()));
    // NSRunningApplication.terminate is the Quit menu without the Automation permission that telling an app to
    // quit through System Events or Apple events would ask the user for, once for every app.
    let pids: Vec<String> = apps.iter().map(|a| a.pid.to_string()).collect();
    let script = format!(
        "ObjC.import('AppKit'); [{}].forEach(p => {{ const a = $.NSRunningApplication.runningApplicationWithProcessIdentifier(p); if (a) a.terminate; }});",
        pids.join(",")
    );
    ctx.r
        .run(&argv(&["osascript", "-l", "JavaScript", "-e", &script]))?;
    let (tries, pause) = if net::test_mode() {
        (3, 10)
    } else {
        (120, 250)
    };
    let mut left: Vec<&Running> = apps.iter().collect();
    for _ in 0..tries {
        left.retain(|a| alive(a.pid));
        if left.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(pause));
    }
    let open: Vec<&Running> = apps
        .iter()
        .filter(|a| !left.iter().any(|l| l.pid == a.pid))
        .collect();
    step(ctx, &format!("Opening {} apps again", open.len()));
    for app in &open {
        // In the background, so that no app takes the screen from whoever is working.
        ctx.r.run(&argv(&["open", "-g", &app.path]))?;
    }
    if !left.is_empty() {
        let names: Vec<&str> = left.iter().map(|a| a.name.as_str()).collect();
        return Err(KErr::fail(format!(
            "{} did not quit (it may be asking you something) and was left open",
            names.join(", ")
        )));
    }
    Ok(())
}

fn alive(pid: i32) -> bool {
    // Signal 0 only asks whether the process is there. Not a process of ours counts as there too.
    unsafe {
        libc::kill(pid, 0) == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#" 1) "loginwindow" ASN:0x0-0x2002: (in front) 
    bundleID="com.apple.loginwindow"
    bundle path="/System/Library/CoreServices/loginwindow.app"
    pid = 413 token=[sess=1 pid=413] type="UIElement" flavor=3
 2) "Finder" ASN:0x0-0x1001:
    bundleID="com.apple.finder"
    bundle path="/System/Library/CoreServices/Finder.app"
    pid = 500 token=[sess=1 pid=500] type="Foreground" flavor=3
 3) "Ghostty" ASN:0x0-0x3003:
    bundleID="com.mitchellh.ghostty"
    bundle path="/Applications/Ghostty.app"
    pid = 44917 token=[sess=1 pid=44917] type="Foreground" flavor=3
 4) "Zen" ASN:0x0-0x4004:
    bundleID="app.zen-browser.zen"
    bundle path="/Applications/Zen.app"
    pid = 86398 token=[sess=1 pid=86398] type="Foreground" flavor=3
 5) "Mos" ASN:0x0-0x5005:
    bundleID="com.mos"
    bundle path="/Applications/Mos.app"
    pid = 829 token=[sess=1 pid=829] type="UIElement" flavor=3
 6) "Claude Helper" ASN:0x0-0x6006:
    bundleID="com.anthropic.helper"
    bundle path="/Applications/Claude.app/Contents/Frameworks/Claude Helper.app"
    pid = 75241 token=[sess=1 pid=75241] type="UIElement" flavor=3
 7) "universalaccessd" ASN:0x0-0xc00c:
    bundleID=[ NULL ] 
    bundle path="/usr/sbin/universalaccessd"
    pid = 630 token=[sess=1 pid=630] type="BackgroundOnly" flavor=3
 8) "Safari" ASN:0x0-0x7007:
    bundleID="com.apple.Safari"
    bundle path="/System/Cryptexes/App/System/Applications/Safari.app"
    pid = 900 token=[sess=1 pid=900] type="Foreground" flavor=3
"#;

    #[test]
    fn only_apps_a_person_would_call_apps_are_listed() {
        let names: Vec<String> = parse_running(LIST).into_iter().map(|a| a.name).collect();
        assert_eq!(names, ["Ghostty", "Zen", "Mos", "Safari"]);
    }
}
