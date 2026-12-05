//! Values that another program has to be asked for. Each is looked up on its own
//! thread and cached in a file shared by all windows, so drawing never waits.
//! Only a short state is kept: never account details or vault items.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

/// After a failure a lookup is tried again at least this soon.
const RETRY: Duration = Duration::from_secs(600);

/// The output of a command that succeeded within `limit`.
fn output(command: &mut Command, limit: Duration) -> Option<String> {
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let pid = child.id() as i32;
    let (done, result) = mpsc::channel();
    std::thread::spawn(move || done.send(child.wait_with_output()));
    let Ok(Ok(out)) = result.recv_timeout(limit) else {
        // SAFETY: the child has not been waited for, so the pid is still its own.
        unsafe { libc::kill(pid, libc::SIGKILL) };
        return None;
    };
    out.status.success().then(|| {
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        text
    })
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

#[derive(Clone, Copy)]
pub enum Kind {
    Np,
    Vpn,
    Apps,
    Power,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Np => "np",
            Kind::Vpn => "vpn",
            Kind::Apps => "apps",
            Kind::Power => "power",
        }
    }

    fn every(self) -> Duration {
        Duration::from_secs(match self {
            Kind::Np => 120,
            Kind::Vpn | Kind::Apps => 10,
            Kind::Power => 30,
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

struct Lookup {
    kind: Kind,
    busy: Arc<AtomicBool>,
}

pub struct Status {
    cache: PathBuf,
    lookups: Vec<Lookup>,
}

fn modified(path: &PathBuf) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Status {
    pub fn new(cache: PathBuf) -> Self {
        let _ = fs::create_dir_all(&cache);
        let lookups = [Kind::Np, Kind::Vpn, Kind::Apps, Kind::Power]
            .into_iter()
            .map(|kind| Lookup {
                kind,
                busy: Arc::default(),
            })
            .collect();
        Status { cache, lookups }
    }

    fn file(&self, kind: Kind, suffix: &str) -> PathBuf {
        self.cache.join(format!("{}{suffix}", kind.name()))
    }

    pub fn value(&self, kind: Kind) -> Option<String> {
        let text = fs::read_to_string(self.file(kind, "")).ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// Whether to look again: the shell asked with `name.poke`, or the value is
    /// old.
    fn due(&self, kind: Kind) -> bool {
        if self.file(kind, ".poke").exists() {
            return true;
        }
        let Some(last) = modified(&self.file(kind, ".stamp")) else {
            return true;
        };
        let mut every = kind.every();
        if self.file(kind, ".failed").exists() {
            every = every.min(RETRY);
        }
        last.elapsed().is_ok_and(|age| age >= every)
    }

    /// Starts the lookups that are due. Returns at once.
    pub fn refresh(&self) {
        for lookup in &self.lookups {
            let kind = lookup.kind;
            // A poke that arrives during a lookup stays for the next one.
            if lookup.busy.load(Ordering::Acquire) || !self.due(kind) {
                continue;
            }
            let _ = fs::remove_file(self.file(kind, ".poke"));
            let (value, new, failed, stamp) = (
                self.file(kind, ""),
                self.file(kind, &format!(".new.{}", std::process::id())),
                self.file(kind, ".failed"),
                self.file(kind, ".stamp"),
            );
            let _ = fs::write(&stamp, "");
            let busy = lookup.busy.clone();
            busy.store(true, Ordering::Release);
            std::thread::spawn(move || {
                match kind.look() {
                    Some(found) => {
                        if fs::write(&new, found).is_ok() {
                            let _ = fs::rename(&new, &value);
                        }
                        let _ = fs::remove_file(&failed);
                    }
                    None => {
                        let _ = fs::write(&failed, "");
                        // An old vault state could be wrong now, so show none.
                        if matches!(kind, Kind::Np) {
                            let _ = fs::remove_file(&value);
                        }
                    }
                }
                let _ = fs::write(&stamp, "");
                busy.store(false, Ordering::Release);
            });
        }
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
    fn a_poke_or_a_failure_changes_when_to_look() {
        let dir = std::env::temp_dir().join(format!("yzkr-status-{}", std::process::id()));
        let status = Status::new(dir.clone());
        assert!(status.due(Kind::Np));
        fs::write(dir.join("np.stamp"), "").unwrap();
        assert!(!status.due(Kind::Np));
        fs::write(dir.join("np.poke"), "").unwrap();
        assert!(status.due(Kind::Np));
        fs::remove_dir_all(dir).unwrap();
    }
}
