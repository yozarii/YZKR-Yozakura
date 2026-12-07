//! Values that another program has to be asked for. Each is looked up on its own
//! thread and cached in a file shared by all windows, so drawing never waits.
//! Only a short state is kept: never account details or vault items.

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::fd::RawFd;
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

/// What kaika's watching job last saved: installed apps, the packages with an
/// upgrade (unless not checked yet) and those waiting to be adopted.
#[derive(Debug, PartialEq, Clone)]
pub struct Kaika {
    pub apps: usize,
    pub outdated: Option<Vec<String>>,
    pub to_adopt: Vec<String>,
}

/// "source:name" without the source.
fn name(package: &str) -> String {
    package
        .split_once(':')
        .map_or(package, |(_, name)| name)
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

fn parse_kaika(json: &str) -> Option<Kaika> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let outdated = v.get("updates")?.as_array().map(|list| {
        list.iter()
            .filter_map(|u| u.get("package")?.as_str())
            .map(name)
            .collect()
    });
    let to_adopt = v.get("needs_adopting")?.as_array()?;
    Some(Kaika {
        apps: usize::try_from(v.get("installed")?.get("apps")?.as_u64()?).ok()?,
        outdated,
        to_adopt: to_adopt
            .iter()
            .filter_map(|p| p.as_str())
            .map(name)
            .collect(),
    })
}

/// `~/.kaika/status.json`, read again only when it changed.
pub struct KaikaFile {
    path: PathBuf,
    read_at: Option<SystemTime>,
    last: Option<Kaika>,
}

impl KaikaFile {
    pub fn new(path: PathBuf) -> Self {
        KaikaFile {
            path,
            read_at: None,
            last: None,
        }
    }

    pub fn read(&mut self) -> Option<Kaika> {
        let changed = modified(&self.path);
        if changed != self.read_at {
            self.read_at = changed;
            self.last = fs::read_to_string(&self.path)
                .ok()
                .and_then(|text| parse_kaika(&text));
        }
        self.last.clone()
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
        let json = r#"{"installed":{"total":9,"apps":3},"updates":[{"package":"cask:one"}],"needs_adopting":["app:Two","app:Three"],"checked_at":1,"new":0}"#;
        let found = Kaika {
            apps: 3,
            outdated: Some(vec!["one".into()]),
            to_adopt: vec!["Two".into(), "Three".into()],
        };
        assert_eq!(parse_kaika(json), Some(found.clone()));
        let unchecked =
            parse_kaika(r#"{"installed":{"apps":0},"updates":null,"needs_adopting":[]}"#).unwrap();
        assert_eq!(unchecked.outdated, None);

        let path = std::env::temp_dir().join(format!("yzkr-kaika-{}", std::process::id()));
        let mut file = KaikaFile::new(path.clone());
        assert_eq!(file.read(), None);
        fs::write(&path, json).unwrap();
        assert_eq!(file.read(), Some(found));
        fs::remove_file(path).unwrap();
        assert_eq!(file.read(), None);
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
