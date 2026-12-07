//! What the background job found last, so `list`, `status` and `outdated` answer without waiting. Used only while
//! `kaika schedule on` keeps it fresh; otherwise every answer is looked up on the spot.

use super::rows::{Row, Scan};
use super::{Ctx, schedule};
use crate::manifest::now;
use crate::paths::write_atomic;
use crate::runner::argv;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const SCAN: &str = "seen.json";
const UPDATES: &str = "updates.json";
const STATUS: &str = "status.json";

/// How old saved updates may get before `kaika refresh` looks again.
const UPDATES_GOOD_FOR: u64 = 10 * 60;

/// A package with a newer version available.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub(super) struct Update {
    /// `source:name`
    pub package: String,
    /// The installed version, empty when unknown.
    pub current: String,
    pub latest: String,
    /// The version the package manager or kaika's records showed when this was found; once that changes the update
    /// was taken. Empty when nothing records it.
    #[serde(default)]
    pub recorded: String,
    /// How to get it, when `upgrade --all` does not.
    #[serde(default)]
    pub note: String,
}

/// What the package managers reported, and when.
#[derive(Serialize, Deserialize)]
pub(super) struct Seen {
    pub at: u64,
    pub scan: Scan,
}

/// The updates found, and when. `stale` once something changed since.
#[derive(Serialize, Deserialize)]
pub(super) struct Updates {
    pub at: u64,
    pub items: Vec<Update>,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub stale: bool,
}

impl Updates {
    pub fn due(&self) -> bool {
        self.stale || now().saturating_sub(self.at) >= UPDATES_GOOD_FOR
    }

    /// What is still true of `rows`: an update for a version that is no longer the installed one was taken.
    pub fn still(&self, rows: &[Row]) -> Vec<Update> {
        self.items
            .iter()
            .filter(|u| {
                u.recorded.is_empty()
                    || rows.iter().any(|r| {
                        format!("{}:{}", r.source, r.name) == u.package && r.version == u.recorded
                    })
            })
            .cloned()
            .collect()
    }
}

/// Is the background job on?
pub(super) fn watching(ctx: &Ctx) -> bool {
    schedule::watch_path(ctx).exists()
}

fn read<T: DeserializeOwned>(ctx: &Ctx, file: &str) -> Option<T> {
    if !watching(ctx) {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(ctx.dirs.root.join(file)).ok()?).ok()
}

/// Replaced in one step, so a reader never sees half a file. Failing to save only means looking it up again.
fn write<T: Serialize>(ctx: &Ctx, file: &str, value: &T) {
    if !watching(ctx) {
        return;
    }
    let path = ctx.dirs.root.join(file);
    if let Ok(text) = serde_json::to_string(value) {
        let _ = write_atomic(&path, text.as_bytes());
    }
}

/// Remove corrupt saved JSON cache files under `~/.kaika/`. Returns the names removed.
pub(super) fn clean_corrupt(ctx: &Ctx) -> Vec<String> {
    let mut removed = vec![];
    for file in [SCAN, UPDATES, STATUS, "ledger.json"] {
        let path = ctx.dirs.root.join(file);
        if let Ok(text) = std::fs::read_to_string(&path)
            && serde_json::from_str::<serde_json::Value>(&text).is_err()
            && std::fs::remove_file(&path).is_ok()
        {
            removed.push(file.to_string());
        }
    }
    removed
}

pub(super) fn scan(ctx: &Ctx) -> Option<Seen> {
    read(ctx, SCAN)
}

pub(super) fn keep_scan(ctx: &Ctx, scan: &Scan) {
    write(
        ctx,
        SCAN,
        &Seen {
            at: now(),
            scan: scan.clone(),
        },
    );
}

pub(super) fn updates(ctx: &Ctx) -> Option<Updates> {
    read(ctx, UPDATES)
}

pub(super) fn keep_updates(ctx: &Ctx, items: &[Update], warnings: &[String]) {
    write(
        ctx,
        UPDATES,
        &Updates {
            at: now(),
            items: items.to_vec(),
            warnings: warnings.to_vec(),
            stale: false,
        },
    );
}

pub(super) fn keep_status(ctx: &Ctx, report: &serde_json::Value) {
    write(ctx, STATUS, report);
}

/// Something changed: the saved list is wrong now, and the updates need another look.
pub(super) fn changed(ctx: &Ctx) {
    if !watching(ctx) {
        return;
    }
    let _ = std::fs::remove_file(ctx.dirs.root.join(SCAN));
    if let Some(mut u) = updates(ctx) {
        u.stale = true;
        write(ctx, UPDATES, &u);
    }
    refresh_later(ctx);
}

/// Start `kaika refresh` and leave it running.
pub(super) fn refresh_later(ctx: &Ctx) {
    if let Ok(me) = std::env::current_exe() {
        // Without it the answer is still right; the next command tries again.
        let _ = ctx.r.start(&argv(&[&me.to_string_lossy(), "refresh"]));
    }
}

/// The line under a saved answer.
pub(super) fn as_of(at: u64) -> String {
    format!("as of {}", ago(now().saturating_sub(at)))
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86400),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ages_are_told_in_the_largest_whole_unit() {
        for (s, want) in [
            (5, "just now"),
            (150, "2 min ago"),
            (7300, "2 h ago"),
            (200_000, "2 days ago"),
        ] {
            assert_eq!(super::ago(s), want);
        }
    }
}
