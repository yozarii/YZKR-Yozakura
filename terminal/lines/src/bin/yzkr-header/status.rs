//! Values that another program has to be asked for. Each is looked up on its own
//! thread and cached in a file shared by all windows, so drawing never waits.
//! Only a short state is kept: never account details or vault items.

use crate::agents::{AgentSession, State};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::fd::RawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// A lock file older than this (longer than the 30s command timeout) is treated as abandoned.
const STALE_LOCK: Duration = Duration::from_secs(45);
/// Coalesces back-to-back multi-window event triggers for the same probe.
const TRIGGER_DEDUP: Duration = Duration::from_secs(1);

/// The output of a command that succeeded within `limit`.
/// Owns `Child` until exit or kill so there is no PID-reuse race.
fn output(command: &mut Command, limit: Duration) -> Option<String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let mut stderr = child.stderr.take()?;
    let read_out = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let read_err = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(left.min(Duration::from_millis(20)));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let status = status?;
    if !status.success() {
        return None;
    }
    let out_bytes = read_out.join().unwrap_or_default();
    let err_bytes = read_err.join().unwrap_or_default();
    let mut text = String::from_utf8_lossy(&out_bytes).into_owned();
    text.push_str(&String::from_utf8_lossy(&err_bytes));
    Some(text)
}

pub fn np_state(whoami: &str) -> Option<&'static str> {
    let s = whoami.to_lowercase();
    let has = |words: &str| s.contains(words);
    if has("session expired") || has("not signed in") || has("signed out") {
        Some("signed out")
    } else if has("unlocked") {
        Some("unlocked")
    } else if has("locked") {
        Some("locked")
    } else if has("email") {
        Some("signed in")
    } else {
        None
    }
}

/// A VPN is on when the default route goes through a tunnel.
pub fn vpn_state(route: &str) -> &'static str {
    match route
        .lines()
        .find_map(|l| l.trim().strip_prefix("interface: "))
    {
        Some(i) if i.starts_with("utun") => "connected",
        Some(_) => "off",
        None => "offline",
    }
}

type FileStamp = (u64, Option<SystemTime>, u64);

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.ino(), meta.modified().ok(), meta.len()))
}

fn clean_str(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

/// What kaika's watching job last saved: installed inventory, packages with an
/// upgrade (unless not checked yet), those waiting to be adopted, and recent additions.
#[derive(Debug, PartialEq, Eq, Clone, Default)]
pub struct Kaika {
    pub apps: usize,
    pub tools: usize,
    pub addons: usize,
    pub outdated: Option<Vec<String>>,
    pub to_adopt: Vec<String>,
    pub new: Vec<String>,
}

/// "source:name" without the source.
fn name(package: &str) -> String {
    clean_str(package.split_once(':').map_or(package, |(_, name)| name))
}

fn parse_kaika(json: &str) -> Option<Kaika> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let installed = v.get("installed")?;
    let opt_usize = |key: &str| {
        installed
            .get(key)
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0)
    };
    let outdated = v.get("updates")?.as_array().map(|list| {
        list.iter()
            .filter_map(|u| u.get("package")?.as_str())
            .map(name)
            .collect()
    });
    let to_adopt = v.get("needs_adopting")?.as_array()?;
    let new = v
        .get("new")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(serde_json::Value::as_str)
                .map(name)
                .collect()
        })
        .unwrap_or_default();
    Some(Kaika {
        apps: usize::try_from(installed.get("apps")?.as_u64()?).ok()?,
        tools: opt_usize("tools"),
        addons: opt_usize("addons"),
        outdated,
        to_adopt: to_adopt
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(name)
            .collect(),
        new,
    })
}

/// `~/.kaika/status.json`, read again only when it changed.
pub struct KaikaFile {
    path: PathBuf,
    stamp: Option<FileStamp>,
    last: Option<Kaika>,
}

impl KaikaFile {
    pub fn new(path: PathBuf) -> Self {
        KaikaFile {
            path,
            stamp: None,
            last: None,
        }
    }

    pub fn read(&mut self) -> Option<Kaika> {
        let current = file_stamp(&self.path);
        if current != self.stamp {
            self.stamp = current;
            self.last = fs::read_to_string(&self.path)
                .ok()
                .and_then(|text| parse_kaika(&text));
        }
        self.last.clone()
    }
}

/// Live per-shell workspace state written atomically by `terminal/zsh/.zshrc`.
#[derive(Debug, PartialEq, Eq, Clone, Default)]
pub struct Workspace {
    pub cwd: String,
    pub git_branch: String,
    pub git_dirty: String,
    pub git_ahead_behind: String,
    pub last_exit: i32,
}

pub fn parse_workspace(json: &str) -> Option<Workspace> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let field = |key: &str| {
        v.get(key)
            .and_then(serde_json::Value::as_str)
            .map(clean_str)
            .unwrap_or_default()
    };
    let cwd = field("cwd");
    if cwd.is_empty() {
        return None;
    }
    let last_exit = v
        .get("last_exit")
        .and_then(serde_json::Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
        .unwrap_or(0);
    Some(Workspace {
        cwd,
        git_branch: field("git_branch"),
        git_dirty: field("git_dirty"),
        git_ahead_behind: field("git_ahead_behind"),
        last_exit,
    })
}

/// Per-session `ws-<shell_pid>.json`, re-read only when its inode/mtime/size changes.
pub struct WorkspaceFile {
    path: PathBuf,
    stamp: Option<FileStamp>,
    last: Option<Workspace>,
}

impl WorkspaceFile {
    pub fn new(path: PathBuf) -> Self {
        WorkspaceFile {
            path,
            stamp: None,
            last: None,
        }
    }

    /// Returns `(current_value, changed)` so callers know when to refresh folder counts.
    pub fn read(&mut self) -> (Option<Workspace>, bool) {
        let current = file_stamp(&self.path);
        if current != self.stamp {
            self.stamp = current;
            self.last = fs::read_to_string(&self.path)
                .ok()
                .and_then(|text| parse_workspace(&text));
            return (self.last.clone(), true);
        }
        (self.last.clone(), false)
    }
}

/// A single supervised service or background job reported by `miru`.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct MiruJob {
    pub name: String,
    pub status: String,
    pub exit_code: Option<i32>,
}

/// Unified AI agent summary optionally reported by `miru`.
#[derive(Debug, PartialEq, Eq, Clone, Default)]
pub struct MiruAgents {
    pub working: usize,
    pub needs_you: usize,
    pub idle: usize,
    pub subagents: usize,
    pub sessions: Vec<AgentSession>,
}

/// Optional live summary from `~/.local/state/miru/status.json`.
#[derive(Debug, PartialEq, Eq, Clone, Default)]
pub struct Miru {
    pub running: usize,
    pub failed: usize,
    pub attention: usize,
    pub jobs: Vec<MiruJob>,
    pub agents: Option<MiruAgents>,
}

fn parse_agent_state(s: &str) -> Option<State> {
    match s.to_ascii_lowercase().as_str() {
        "needs_you" | "needs-you" | "needs you" | "waiting" => Some(State::NeedsYou),
        "working" | "busy" | "running" => Some(State::Working),
        "idle" => Some(State::Idle),
        _ => None,
    }
}

fn parse_miru_agents(v: &serde_json::Value) -> Option<MiruAgents> {
    let obj = v.as_object()?;
    let sessions: Vec<AgentSession> = obj
        .get("sessions")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|item| {
                    let state = parse_agent_state(item.get("state")?.as_str()?)?;
                    let text = |key: &str| {
                        item.get(key)
                            .and_then(serde_json::Value::as_str)
                            .map(clean_str)
                            .unwrap_or_default()
                    };
                    let provider = text("provider");
                    let title = text("title");
                    let folder = text("folder");
                    let subagents = item
                        .get("subagents")
                        .and_then(serde_json::Value::as_u64)
                        .and_then(|n| usize::try_from(n).ok())
                        .unwrap_or(0);
                    let raw_since = item
                        .get("since")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0);
                    let since = if raw_since >= 100_000_000_000 {
                        raw_since / 1000
                    } else {
                        raw_since
                    };
                    Some(AgentSession {
                        provider,
                        state,
                        title,
                        folder,
                        subagents,
                        since,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let count = |key: &str, fallback: usize| {
        obj.get(key)
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(fallback)
    };
    let derived_working = sessions
        .iter()
        .filter(|s| s.state == State::Working)
        .count();
    let derived_needs_you = sessions
        .iter()
        .filter(|s| s.state == State::NeedsYou)
        .count();
    let derived_idle = sessions.iter().filter(|s| s.state == State::Idle).count();
    let derived_subagents: usize = sessions.iter().map(|s| s.subagents).sum();
    Some(MiruAgents {
        working: count("working", derived_working),
        needs_you: count("needs_you", derived_needs_you),
        idle: count("idle", derived_idle),
        subagents: count("subagents", derived_subagents),
        sessions,
    })
}

pub fn parse_miru(json: &str) -> Option<Miru> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let obj = v.as_object()?;
    if !obj.contains_key("counts") && !obj.contains_key("jobs") && !obj.contains_key("agents") {
        return None;
    }
    let jobs: Vec<MiruJob> = obj
        .get("jobs")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|item| {
                    let name = clean_str(item.get("name")?.as_str()?);
                    let status = clean_str(item.get("status")?.as_str()?);
                    if name.is_empty() || status.is_empty() {
                        return None;
                    }
                    let exit_code = item
                        .get("exit_code")
                        .and_then(serde_json::Value::as_i64)
                        .and_then(|n| i32::try_from(n).ok());
                    Some(MiruJob {
                        name,
                        status,
                        exit_code,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let count = |key: &str, fallback: usize| {
        obj.get("counts")
            .and_then(|c| c.get(key))
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(fallback)
    };
    let derived_running = jobs.iter().filter(|j| j.status == "running").count();
    let derived_failed = jobs
        .iter()
        .filter(|j| matches!(j.status.as_str(), "failed" | "crash-loop"))
        .count();
    let derived_attention = jobs.iter().filter(|j| j.status == "attention").count();
    let agents = obj.get("agents").and_then(parse_miru_agents);
    Some(Miru {
        running: count("running", derived_running),
        failed: count("failed", derived_failed),
        attention: count("attention", derived_attention),
        jobs,
        agents,
    })
}

/// Optional `~/.local/state/miru/status.json`, read again only when it changed.
pub struct MiruFile {
    path: PathBuf,
    stamp: Option<FileStamp>,
    last: Option<Miru>,
}

impl MiruFile {
    pub fn new(path: PathBuf) -> Self {
        MiruFile {
            path,
            stamp: None,
            last: None,
        }
    }

    pub fn read(&mut self) -> Option<Miru> {
        let current = file_stamp(&self.path);
        if current != self.stamp {
            self.stamp = current;
            self.last = fs::read_to_string(&self.path)
                .ok()
                .and_then(|text| parse_miru(&text));
        }
        self.last.clone()
    }
}

/// Header height command written to `$cache/mode-<shell_pid>` by `yzkr-lines` or `header`.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ModeCommand {
    Toggle,
    Strip,
    Default,
    Expanded,
}

pub fn parse_mode(text: &str) -> Option<ModeCommand> {
    match text.split_whitespace().next()? {
        "toggle" => Some(ModeCommand::Toggle),
        "strip" | "2" => Some(ModeCommand::Strip),
        "default" | "8" => Some(ModeCommand::Default),
        "expanded" | "expand" | "15" => Some(ModeCommand::Expanded),
        _ => None,
    }
}

/// Per-session `$cache/mode-<shell_pid>`, tracking both file stamp and raw sequence
/// string so repeated `toggle` commands always trigger cleanly.
pub struct ModeFile {
    path: PathBuf,
    stamp: Option<FileStamp>,
    last_raw: Option<String>,
}

impl ModeFile {
    pub fn new(path: PathBuf) -> Self {
        ModeFile {
            path,
            stamp: None,
            last_raw: None,
        }
    }

    pub fn poll(&mut self) -> Option<ModeCommand> {
        let Some(current) = file_stamp(&self.path) else {
            self.stamp = None;
            self.last_raw = None;
            return None;
        };
        let raw = fs::read_to_string(&self.path).ok()?;
        if self.stamp == Some(current) && self.last_raw.as_deref() == Some(raw.as_str()) {
            return None;
        }
        self.stamp = Some(current);
        self.last_raw = Some(raw.clone());
        parse_mode(&raw)
    }
}

/// "80% · charging" from `pmset -g batt`.
pub fn power_state(pmset: &str) -> Option<String> {
    let line = pmset.lines().find(|l| l.contains("InternalBattery"))?;
    let mut parts = line.split('\t').nth(1)?.split(';').map(str::trim);
    let percent = parts.next()?;
    let state = match parts.next()? {
        "discharging" => "on battery",
        "charging" | "finishing charge" => "charging",
        _ => "plugged in",
    };
    Some(format!("{percent} · {state}"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Np,
    Vpn,
    Apps,
    Power,
}

impl Kind {
    fn index(self) -> usize {
        match self {
            Kind::Np => 0,
            Kind::Vpn => 1,
            Kind::Apps => 2,
            Kind::Power => 3,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Np => "np",
            Kind::Vpn => "vpn",
            Kind::Apps => "apps",
            Kind::Power => "power",
        }
    }

    fn every(self, vpn_events: bool, power_events: bool) -> Duration {
        Duration::from_secs(match self {
            Kind::Np => 120,
            Kind::Vpn => {
                if vpn_events {
                    60
                } else {
                    10
                }
            }
            Kind::Apps => 10,
            Kind::Power => {
                if power_events {
                    60
                } else {
                    30
                }
            }
        })
    }

    fn look(self) -> Option<String> {
        let short = Duration::from_secs(30);
        match self {
            Kind::Np => {
                np_state(&output(Command::new("np").arg("whoami"), short)?).map(str::to_owned)
            }
            Kind::Vpn => Some(
                vpn_state(
                    &output(
                        Command::new("/sbin/route").args(["-n", "get", "default"]),
                        short,
                    )
                    .unwrap_or_default(),
                )
                .to_owned(),
            ),
            // The apps that are in the Dock.
            Kind::Apps => {
                let list = output(Command::new("/usr/bin/lsappinfo").arg("list"), short)?;
                Some(list.matches("type=\"Foreground\"").count().to_string())
            }
            Kind::Power => power_state(&output(
                Command::new("/usr/bin/pmset").args(["-g", "batt"]),
                short,
            )?),
        }
    }
}

struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Atomically claims `path` with O_CREAT|O_EXCL so only one window runs a probe at once.
fn claim_lock(path: &Path) -> Option<LockGuard> {
    for attempt in 0..2 {
        match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(_) => return Some(LockGuard(path.to_path_buf())),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt == 0 => {
                if modified(path).is_some_and(|m| m.elapsed().is_ok_and(|age| age >= STALE_LOCK)) {
                    let _ = fs::remove_file(path);
                    continue;
                }
                return None;
            }
            Err(_) => return None,
        }
    }
    None
}

fn wake(fd: Option<RawFd>) {
    if let Some(fd) = fd {
        // SAFETY: non-blocking 1-byte write to the process's own wake pipe.
        unsafe { libc::write(fd, [1u8].as_ptr().cast(), 1) };
    }
}

struct Lookup {
    kind: Kind,
    busy: Arc<AtomicBool>,
    cached_mtime: Option<SystemTime>,
    cached_value: Option<String>,
}

pub struct Status {
    cache: PathBuf,
    wake_fd: Option<RawFd>,
    vpn_events: bool,
    power_events: bool,
    lookups: [Lookup; 4],
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Status {
    pub fn new(
        cache: PathBuf,
        wake_fd: Option<RawFd>,
        vpn_events: bool,
        power_events: bool,
    ) -> Self {
        let _ = fs::create_dir_all(&cache);
        let mk = |kind| Lookup {
            kind,
            busy: Arc::default(),
            cached_mtime: None,
            cached_value: None,
        };
        Status {
            cache,
            wake_fd,
            vpn_events,
            power_events,
            lookups: [mk(Kind::Np), mk(Kind::Vpn), mk(Kind::Apps), mk(Kind::Power)],
        }
    }

    fn file(&self, kind: Kind, suffix: &str) -> PathBuf {
        self.cache.join(format!("{}{suffix}", kind.name()))
    }

    /// Reads the cached value for `kind`, re-reading from disk only when its mtime changes.
    pub fn value(&mut self, kind: Kind) -> Option<String> {
        let path = self.file(kind, "");
        let mtime = modified(&path);
        let lookup = &mut self.lookups[kind.index()];
        if mtime != lookup.cached_mtime {
            lookup.cached_mtime = mtime;
            lookup.cached_value = fs::read_to_string(&path).ok().and_then(|text| {
                let text = text.trim();
                (!text.is_empty()).then(|| text.to_owned())
            });
        }
        lookup.cached_value.clone()
    }

    /// Whether to look again: the shell asked with `name.poke`, or the value is old.
    fn due(&self, kind: Kind) -> bool {
        if self.file(kind, ".poke").exists() {
            return true;
        }
        let Some(last) = modified(&self.file(kind, ".stamp")) else {
            return true;
        };
        let every = kind.every(self.vpn_events, self.power_events);
        last.elapsed().is_ok_and(|age| age >= every)
    }

    /// Immediately refreshes `kind` in response to an OS event (unless another window
    /// already refreshed it within `TRIGGER_DEDUP` or currently holds the lock).
    pub fn trigger(&self, kind: Kind) {
        if modified(&self.file(kind, ".stamp"))
            .is_some_and(|m| m.elapsed().is_ok_and(|age| age < TRIGGER_DEDUP))
        {
            return;
        }
        self.spawn_lookup(kind);
    }

    /// Starts the lookups that are due. Returns at once.
    pub fn refresh(&self) {
        for lookup in &self.lookups {
            let kind = lookup.kind;
            // A poke that arrives during a lookup stays for the next one.
            if lookup.busy.load(Ordering::Acquire) || !self.due(kind) {
                continue;
            }
            self.spawn_lookup(kind);
        }
    }

    fn spawn_lookup(&self, kind: Kind) {
        let lookup = &self.lookups[kind.index()];
        if lookup.busy.load(Ordering::Acquire) {
            return;
        }
        let Some(lock) = claim_lock(&self.file(kind, ".lock")) else {
            return;
        };
        let _ = fs::remove_file(self.file(kind, ".poke"));
        let (value, new, stamp) = (
            self.file(kind, ""),
            self.file(kind, &format!(".new.{}", std::process::id())),
            self.file(kind, ".stamp"),
        );
        let busy = lookup.busy.clone();
        busy.store(true, Ordering::Release);
        let wake_fd = self.wake_fd;
        std::thread::spawn(move || {
            let _lock = lock;
            match kind.look() {
                Some(found) => {
                    if fs::write(&new, found).is_ok() {
                        let _ = fs::rename(&new, &value);
                    }
                }
                None => {
                    // An old vault state could be wrong now, so show none.
                    if matches!(kind, Kind::Np) {
                        let _ = fs::remove_file(&value);
                    }
                }
            }
            let _ = fs::write(&stamp, "");
            busy.store(false, Ordering::Release);
            wake(wake_fd);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn np_wording() {
        assert_eq!(np_state("▲  Not signed in"), Some("signed out"));
        assert_eq!(
            np_state("◆  Signed in\n●  Vault: Unlocked"),
            Some("unlocked")
        );
        assert_eq!(np_state("◆  Signed in\n●  Vault: Locked"), Some("locked"));
        assert_eq!(np_state("something else"), None);
    }

    #[test]
    fn kaika_status_file() {
        // Full modern status.json with tools, addons, and new list.
        let json = r#"{"installed":{"total":117,"apps":41,"tools":62,"addons":14},"updates":[{"package":"cask:one"}],"needs_adopting":["app:Two","app:Three"],"checked_at":1,"new":["brew:ripgrep","cask:zed"]}"#;
        let found = Kaika {
            apps: 41,
            tools: 62,
            addons: 14,
            outdated: Some(vec!["one".into()]),
            to_adopt: vec!["Two".into(), "Three".into()],
            new: vec!["ripgrep".into(), "zed".into()],
        };
        assert_eq!(parse_kaika(json), Some(found.clone()));

        // Backwards-compatible with older status.json lacking tools/addons or numeric `new`.
        let legacy =
            r#"{"installed":{"total":9,"apps":3},"updates":null,"needs_adopting":[],"new":0}"#;
        assert_eq!(
            parse_kaika(legacy),
            Some(Kaika {
                apps: 3,
                tools: 0,
                addons: 0,
                outdated: None,
                to_adopt: vec![],
                new: vec![],
            })
        );

        let path = std::env::temp_dir().join(format!("yzkr-kaika-{}", std::process::id()));
        let mut file = KaikaFile::new(path.clone());
        assert_eq!(file.read(), None);
        fs::write(&path, json).unwrap();
        assert_eq!(file.read(), Some(found));
        fs::remove_file(path).unwrap();
        assert_eq!(file.read(), None);
    }

    #[test]
    fn workspace_status_file() {
        let json = r#"{"cwd":"/Users/yozari/YZKR","git_branch":"main","git_dirty":"2M 1?","git_ahead_behind":"↑1","last_exit":0}"#;
        let expected = Workspace {
            cwd: "/Users/yozari/YZKR".into(),
            git_branch: "main".into(),
            git_dirty: "2M 1?".into(),
            git_ahead_behind: "↑1".into(),
            last_exit: 0,
        };
        assert_eq!(parse_workspace(json), Some(expected.clone()));
        assert_eq!(parse_workspace(r#"{"cwd":""}"#), None);
        assert_eq!(parse_workspace("not json"), None);

        // Strips control chars from hostile cwd/branch names.
        let dirty =
            parse_workspace(r#"{"cwd":"/tmp/a\u001bb","git_branch":"fe\u0007at","last_exit":2}"#)
                .unwrap();
        assert_eq!(dirty.cwd, "/tmp/ab");
        assert_eq!(dirty.git_branch, "feat");
        assert_eq!(dirty.last_exit, 2);

        let path = std::env::temp_dir().join(format!("yzkr-ws-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        let mut file = WorkspaceFile::new(path.clone());
        assert_eq!(file.read(), (None, false));
        fs::write(&path, json).unwrap();
        assert_eq!(file.read(), (Some(expected.clone()), true));
        // Second read without file change reports changed=false.
        assert_eq!(file.read(), (Some(expected), false));
        fs::remove_file(&path).unwrap();
        assert_eq!(file.read(), (None, true));
    }

    #[test]
    fn miru_status_file() {
        let json = r#"{
            "schema_version": 1,
            "updated_at": "2026-12-07T10:30:00Z",
            "daemon_pid": 4100,
            "counts": {"running": 2, "failed": 1, "attention": 0},
            "jobs": [
                {"id":"desktop-commander","name":"desktop-commander","kind":"service","status":"running","pid":4182,"exit_code":null},
                {"id":"vite-dev","name":"vite-dev","kind":"job","status":"failed","pid":null,"exit_code":1}
            ]
        }"#;
        let parsed = parse_miru(json).unwrap();
        assert_eq!((parsed.running, parsed.failed, parsed.attention), (2, 1, 0));
        assert_eq!(parsed.jobs.len(), 2);
        assert_eq!(parsed.jobs[1].name, "vite-dev");
        assert_eq!(parsed.jobs[1].exit_code, Some(1));

        // Derives counts from jobs when `counts` is omitted.
        let jobs_only =
            r#"{"jobs":[{"name":"a","status":"running"},{"name":"b","status":"crash-loop"}]}"#;
        let derived = parse_miru(jobs_only).unwrap();
        assert_eq!(
            (derived.running, derived.failed, derived.attention),
            (1, 1, 0)
        );

        assert_eq!(parse_miru("{}"), None);
        assert_eq!(parse_miru("not json"), None);

        let path = std::env::temp_dir().join(format!("yzkr-miru-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        let mut file = MiruFile::new(path.clone());
        assert_eq!(file.read(), None);
        fs::write(&path, json).unwrap();
        assert_eq!(file.read(), Some(parsed));
        fs::remove_file(&path).unwrap();
        assert_eq!(file.read(), None);
    }

    #[test]
    fn miru_agents_section_parses_counts_and_sessions() {
        let json = r#"{
            "counts": {"running": 1, "failed": 0, "attention": 0},
            "agents": {
                "working": 1,
                "needs_you": 1,
                "idle": 0,
                "subagents": 2,
                "sessions": [
                    {
                        "provider": "Antigravity",
                        "state": "working",
                        "title": "YZKR cleanup",
                        "folder": "YZKR",
                        "subagents": 2,
                        "since": 1700000000
                    },
                    {
                        "provider": "Claude",
                        "state": "needs_you",
                        "title": "Review\u001b diff",
                        "folder": "kaika",
                        "subagents": 0,
                        "since": 1700000100000
                    }
                ]
            }
        }"#;
        let parsed = parse_miru(json).unwrap();
        let agents = parsed.agents.expect("agents section");
        assert_eq!(
            (
                agents.working,
                agents.needs_you,
                agents.idle,
                agents.subagents
            ),
            (1, 1, 0, 2)
        );
        assert_eq!(agents.sessions.len(), 2);
        assert_eq!(agents.sessions[0].provider, "Antigravity");
        assert_eq!(agents.sessions[0].state, State::Working);
        assert_eq!(agents.sessions[0].subagents, 2);
        assert_eq!(agents.sessions[0].since, 1_700_000_000);
        assert_eq!(agents.sessions[1].state, State::NeedsYou);
        assert_eq!(agents.sessions[1].title, "Review diff");
        assert_eq!(agents.sessions[1].since, 1_700_000_100);
    }

    #[test]
    fn mode_file_triggers_on_repeated_toggles_and_aliases() {
        assert_eq!(parse_mode("toggle 1"), Some(ModeCommand::Toggle));
        assert_eq!(parse_mode("strip"), Some(ModeCommand::Strip));
        assert_eq!(parse_mode("2"), Some(ModeCommand::Strip));
        assert_eq!(parse_mode("default"), Some(ModeCommand::Default));
        assert_eq!(parse_mode("8"), Some(ModeCommand::Default));
        assert_eq!(parse_mode("expand"), Some(ModeCommand::Expanded));
        assert_eq!(parse_mode("expanded"), Some(ModeCommand::Expanded));
        assert_eq!(parse_mode("15"), Some(ModeCommand::Expanded));
        assert_eq!(parse_mode("bogus"), None);

        let path = std::env::temp_dir().join(format!("yzkr-mode-file-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        let mut mode = ModeFile::new(path.clone());
        assert_eq!(mode.poll(), None);

        fs::write(&path, "toggle 1\n").unwrap();
        assert_eq!(mode.poll(), Some(ModeCommand::Toggle));
        // Unchanged file does not re-trigger.
        assert_eq!(mode.poll(), None);

        // Repeated toggle with new sequence string triggers cleanly.
        fs::write(&path, "toggle 2\n").unwrap();
        assert_eq!(mode.poll(), Some(ModeCommand::Toggle));

        fs::write(&path, "expanded 3\n").unwrap();
        assert_eq!(mode.poll(), Some(ModeCommand::Expanded));

        fs::remove_file(&path).unwrap();
        assert_eq!(mode.poll(), None);
    }

    #[test]
    fn route_and_battery() {
        assert_eq!(vpn_state("  interface: utun4\n"), "connected");
        assert_eq!(vpn_state("  interface: en0\n"), "off");
        assert_eq!(vpn_state(""), "offline");
        let batt = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true\n";
        assert_eq!(power_state(batt).as_deref(), Some("100% · plugged in"));
        assert_eq!(power_state("Now drawing from 'AC Power'\n"), None);
    }

    #[test]
    fn poke_lock_and_mtime_cache() {
        let dir = std::env::temp_dir().join(format!("yzkr-status-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut status = Status::new(dir.clone(), None, true, true);
        assert!(status.due(Kind::Np));
        fs::write(dir.join("np.stamp"), "").unwrap();
        assert!(!status.due(Kind::Np));
        fs::write(dir.join("np.poke"), "").unwrap();
        assert!(status.due(Kind::Np));

        // Atomic lock deduplicates concurrent callers and releases on Drop.
        let lock_path = dir.join("vpn.lock");
        let first = claim_lock(&lock_path);
        assert!(first.is_some());
        assert!(claim_lock(&lock_path).is_none());
        drop(first);
        assert!(claim_lock(&lock_path).is_some());

        // Cached value reads on creation and clears on removal.
        assert_eq!(status.value(Kind::Vpn), None);
        fs::write(dir.join("vpn"), "connected\n").unwrap();
        assert_eq!(status.value(Kind::Vpn).as_deref(), Some("connected"));
        fs::remove_file(dir.join("vpn")).unwrap();
        assert_eq!(status.value(Kind::Vpn), None);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn output_times_out_cleanly() {
        assert_eq!(
            output(
                Command::new("/bin/sleep").arg("5"),
                Duration::from_millis(80)
            ),
            None
        );
        assert_eq!(
            output(Command::new("/bin/echo").arg("ok"), Duration::from_secs(2))
                .as_deref()
                .map(str::trim),
            Some("ok")
        );
    }
}
