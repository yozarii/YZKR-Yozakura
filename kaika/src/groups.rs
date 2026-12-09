//! Grouping what is installed for `kaika list`. Add-ons and macOS parts group themselves; for everything else Gemini
//! picks one of a fixed set of groups from the name alone, once, and the answer is remembered in `groups.toml`. That
//! can take half a minute, so it happens in the background and `list` never waits for it.

use crate::backend::editor;
use crate::browser;
use crate::decision::Decider;
use crate::paths::{Dirs, write_atomic};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

/// The groups the decider chooses from, in the order they are shown.
pub const CHOICES: [&str; 8] = [
    "Apps",
    "Browsers",
    "AI tools",
    "Developer tools",
    "Utilities",
    "Media",
    "Runtimes & package managers",
    "Libraries & dependencies",
];
const ADDONS: &str = "Browser add-ons";
const EDITOR: &str = "Editor extensions";
const SYSTEM: &str = "Part of macOS or another app";

/// Every group, in the order shown.
pub fn order() -> Vec<&'static str> {
    CHOICES
        .into_iter()
        .chain([ADDONS, EDITOR, SYSTEM])
        .collect()
}

/// Groups that only say how much is in them until asked for.
pub fn folded(group: &str) -> bool {
    [CHOICES[6], CHOICES[7], ADDONS, EDITOR, SYSTEM].contains(&group)
}

fn by_source(source: &str) -> Option<&'static str> {
    if browser::is_source(source) {
        Some(ADDONS)
    } else if editor::is_editor(source) {
        Some(EDITOR)
    } else if source == "system" {
        Some(SYSTEM)
    } else {
        None
    }
}

/// Where things go without a decider.
fn fallback(source: &str) -> &'static str {
    match source {
        "brew" | "npm" | "uv" | "pip" | "cargo" | "tool" => "Developer tools",
        _ => "Apps",
    }
}

fn load(dirs: &Dirs) -> BTreeMap<String, String> {
    std::fs::read_to_string(dirs.root.join("groups.toml"))
        .ok()
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default()
}

fn key((source, name): &(String, String)) -> String {
    format!("{source}:{name}")
}

/// The items nothing has put into a group yet.
fn unknown(known: &BTreeMap<String, String>, items: &[(String, String)]) -> Vec<String> {
    items
        .iter()
        .filter(|i| by_source(&i.0).is_none() && !known.contains_key(&key(i)))
        .map(key)
        .collect()
}

/// After a failed grouping, how long until it is tried again.
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);

fn failure_note(dirs: &Dirs) -> PathBuf {
    dirs.root.join("groups.error")
}

/// What is known about the groups of what is installed.
pub struct Assigned {
    /// The group of each item, in order.
    pub groups: Vec<&'static str>,
    /// Why the decider could not help, if it could not.
    pub why: Option<String>,
    /// How many items are still to be asked about with [`learn`], which the caller leaves to the background.
    pub pending: usize,
}

/// Move the remembered group of `source:old` to `source:new`.
pub fn rename(dirs: &Dirs, source: &str, old: &str, new: &str) {
    let mut known = load(dirs);
    if let Some(g) = known.remove(&format!("{source}:{old}")) {
        known.insert(format!("{source}:{new}"), g);
        if let Ok(t) = toml::to_string(&known) {
            let _ = write_atomic(&dirs.root.join("groups.toml"), t.as_bytes());
        }
    }
}

/// The group of each `(source, name)`, from what is remembered; never waits for a slow decider.
pub fn assign(dirs: &Dirs, decider: Option<&dyn Decider>, items: &[(String, String)]) -> Assigned {
    let mut known = load(dirs);
    let mut why = None;
    let mut pending = 0;
    if let Some(d) = decider {
        let new = unknown(&known, items).len();
        if new > 0 && !d.group_is_slow() {
            why = learn_with(dirs, d, items, &mut known);
        } else if new > 0 {
            let note = failure_note(dirs);
            why = std::fs::read_to_string(&note).ok();
            let just_failed = std::fs::metadata(&note)
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < RETRY_AFTER));
            if !just_failed {
                pending = new;
            }
        }
    }
    let groups = items
        .iter()
        .map(|i| {
            by_source(&i.0)
                .or_else(|| {
                    let g = known.get(&key(i))?;
                    CHOICES.into_iter().find(|c| c == g)
                })
                .unwrap_or_else(|| fallback(&i.0))
        })
        .collect();
    Assigned {
        groups,
        why,
        pending,
    }
}

/// Ask the decider about the items without a group and remember its answers. Returns what went wrong, which is also
/// noted for [`assign`] to repeat.
pub fn learn(dirs: &Dirs, decider: &dyn Decider, items: &[(String, String)]) -> Option<String> {
    let mut known = load(dirs);
    learn_with(dirs, decider, items, &mut known)
}

fn learn_with(
    dirs: &Dirs,
    decider: &dyn Decider,
    items: &[(String, String)],
    known: &mut BTreeMap<String, String>,
) -> Option<String> {
    let new = unknown(known, items);
    if new.is_empty() {
        return None;
    }
    let why = match decider.group(&new, &CHOICES) {
        Ok(answers) => {
            for (item, group) in answers {
                if new.contains(&item) && CHOICES.contains(&group.as_str()) {
                    known.insert(item, group);
                }
            }
            if let Ok(t) = toml::to_string(known) {
                let _ = write_atomic(&dirs.root.join("groups.toml"), t.as_bytes());
            }
            let left = new.iter().filter(|i| !known.contains_key(*i)).count();
            (left > 0).then(|| format!("no group came back for {left} of them"))
        }
        Err(e) => Some(e),
    };
    match &why {
        Some(why) => {
            let _ = write_atomic(&failure_note(dirs), why.as_bytes());
        }
        None => {
            let _ = std::fs::remove_file(failure_note(dirs));
        }
    }
    why
}
