//! What Claude Code is up to, from the file each session keeps in
//! `~/.claude/sessions`. Only its title, folder and state are read. The format
//! is Claude Code's own and may change; unknown files are skipped.

use std::path::Path;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
pub enum State {
    NeedsYou,
    Working,
    Idle,
}

#[derive(Debug)]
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

/// The running sessions: those that need you first, then the busy ones.
pub fn sessions(dir: &Path, alive: impl Fn(i32) -> bool) -> Vec<Session> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<Session> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| parse(&std::fs::read_to_string(p).ok()?))
        .filter(|(pid, _)| alive(*pid))
        .map(|(_, s)| s)
        .collect();
    found.sort_by_key(|s| (s.state, std::cmp::Reverse(s.since)));
    found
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
}
