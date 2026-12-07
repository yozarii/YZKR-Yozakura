//! What Claude Code is up to, from the file each session keeps in
//! `~/.claude/sessions`. Only its title, folder and state are read. The format
//! is Claude Code's own and may change; unknown files are skipped.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
pub enum State {
    NeedsYou,
    Working,
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub state: State,
    pub title: String,
    pub folder: String,
    /// Seconds since 1970 at which the state began.
    pub since: i64,
}

fn parse(json: &str) -> Option<(i32, Session)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let state = match v.get("status")?.as_str()? {
        "waiting" => State::NeedsYou,
        "busy" => State::Working,
        "idle" => State::Idle,
        _ => return None,
    };
    let text = |key: &str| {
        let s = v.get(key).and_then(|s| s.as_str()).unwrap_or_default();
        s.chars().filter(|c| !c.is_control()).collect::<String>()
    };
    let cwd = text("cwd");
    let folder = Path::new(&cwd)
        .file_name()
        .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
    let session = Session {
        state,
        title: text("name"),
        folder,
        since: v
            .get("statusUpdatedAt")
            .and_then(|n| n.as_i64())
            .unwrap_or(0)
            / 1000,
    };
    Some((i32::try_from(v.get("pid")?.as_i64()?).ok()?, session))
}

struct CachedFile {
    stamp: (Option<SystemTime>, u64),
    parsed: Option<(i32, Session)>,
    dead: bool,
}

fn file_stamp(path: &Path) -> Option<(Option<SystemTime>, u64)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok(), meta.len()))
}

/// Caches `~/.claude/sessions/*.json` by directory and file mtime/size so
/// unchanged or stale session files are not re-read and re-parsed every tick.
pub struct SessionCache {
    dir: PathBuf,
    dir_modified: Option<SystemTime>,
    scanned: bool,
    files: HashMap<PathBuf, CachedFile>,
}

impl SessionCache {
    pub fn new(dir: PathBuf) -> Self {
        SessionCache {
            dir,
            dir_modified: None,
            scanned: false,
            files: HashMap::new(),
        }
    }

    /// Reads running sessions: those that need you first, then the busy ones.
    /// Set `force_scan` when a vnode event reports directory activity.
    pub fn sessions(&mut self, force_scan: bool, alive: impl Fn(i32) -> bool) -> Vec<Session> {
        let dir_mtime = fs::metadata(&self.dir).and_then(|m| m.modified()).ok();
        let dir_changed = !self.scanned || force_scan || dir_mtime != self.dir_modified;
        self.dir_modified = dir_mtime;

        if dir_changed {
            self.scanned = true;
            let Ok(entries) = fs::read_dir(&self.dir) else {
                self.files.clear();
                return Vec::new();
            };
            let mut present = HashSet::new();
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|x| x != "json") {
                    continue;
                }
                let Some(stamp) = file_stamp(&path) else {
                    continue;
                };
                present.insert(path.clone());
                let unchanged = self.files.get(&path).is_some_and(|c| c.stamp == stamp);
                if !unchanged {
                    let parsed = fs::read_to_string(&path).ok().and_then(|s| parse(&s));
                    self.files.insert(
                        path,
                        CachedFile {
                            stamp,
                            parsed,
                            dead: false,
                        },
                    );
                }
            }
            self.files.retain(|path, _| present.contains(path));
        } else {
            // Directory mtime unchanged: only stat currently live files to catch in-place updates.
            let mut gone = Vec::new();
            for (path, entry) in &mut self.files {
                if entry.dead || entry.parsed.is_none() {
                    continue;
                }
                let Some(stamp) = file_stamp(path) else {
                    gone.push(path.clone());
                    continue;
                };
                if stamp != entry.stamp {
                    entry.stamp = stamp;
                    entry.parsed = fs::read_to_string(path).ok().and_then(|s| parse(&s));
                    entry.dead = false;
                }
            }
            for path in gone {
                self.files.remove(&path);
            }
        }

        let mut found: Vec<Session> = self
            .files
            .values_mut()
            .filter_map(|entry| {
                if entry.dead {
                    return None;
                }
                let (pid, session) = entry.parsed.as_ref()?;
                if alive(*pid) {
                    Some(session.clone())
                } else {
                    entry.dead = true;
                    None
                }
            })
            .collect();
        found.sort_by_key(|s| (s.state, std::cmp::Reverse(s.since)));
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_session_and_skips_what_it_does_not_know() {
        let json = r#"{"pid":7,"status":"waiting","name":"Fix\u001b it","cwd":"/a/YZKR","statusUpdatedAt":5000}"#;
        let (pid, s) = parse(json).unwrap();
        assert_eq!((pid, s.state, s.since), (7, State::NeedsYou, 5));
        assert_eq!((s.title.as_str(), s.folder.as_str()), ("Fix it", "YZKR"));
        assert!(parse(r#"{"pid":7,"status":"new"}"#).is_none());
        assert!(parse("not json").is_none());
    }

    #[test]
    fn session_cache_tracks_updates_and_stale_files() {
        let dir = std::env::temp_dir().join(format!("yzkr-claude-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let live = dir.join("100.json");
        let stale = dir.join("200.json");
        fs::write(
            &live,
            r#"{"pid":100,"status":"busy","name":"Work","cwd":"/a/YZKR","statusUpdatedAt":2000}"#,
        )
        .unwrap();
        fs::write(
            &stale,
            r#"{"pid":200,"status":"idle","name":"Old","cwd":"/a/Old","statusUpdatedAt":1000}"#,
        )
        .unwrap();

        let mut cache = SessionCache::new(dir.clone());
        let first = cache.sessions(false, |pid| pid == 100);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].state, State::Working);

        // In-place update with different size is detected without a full dir scan.
        fs::write(
            &live,
            r#"{"pid":100,"status":"waiting","name":"Work done","cwd":"/a/YZKR","statusUpdatedAt":3000}"#,
        )
        .unwrap();
        let second = cache.sessions(false, |pid| pid == 100);
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].state, State::NeedsYou);
        assert_eq!(second[0].title, "Work done");

        // Dead pid drops out immediately.
        let third = cache.sessions(false, |_| false);
        assert!(third.is_empty());

        fs::remove_dir_all(&dir).unwrap();
    }
}
