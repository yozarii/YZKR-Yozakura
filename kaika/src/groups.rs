//! Grouping what is installed for `kaika list`. Add-ons and macOS parts group themselves; for everything else Gemini
//! picks one of a fixed set of groups from the name alone, once, and the answer is remembered in `groups.toml`.

use crate::browser;
use crate::decision::Decider;
use crate::paths::Dirs;
use std::collections::BTreeMap;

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
    } else if ["vscode", "cursor", "windsurf"].contains(&source) {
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

/// The group of each `(source, name)`, in order, and why the decider could not help, if it could not.
pub fn assign(
    dirs: &Dirs,
    decider: Option<&dyn Decider>,
    items: &[(String, String)],
) -> (Vec<&'static str>, Option<String>) {
    let mut known = load(dirs);
    let key = |s: &str, n: &str| format!("{s}:{n}");
    let unknown: Vec<String> = items
        .iter()
        .filter(|(s, n)| by_source(s).is_none() && !known.contains_key(&key(s, n)))
        .map(|(s, n)| key(s, n))
        .collect();
    let mut why = None;
    if let (Some(d), false) = (decider, unknown.is_empty()) {
        match d.group(&unknown, &CHOICES) {
            Ok(answers) => {
                for (item, group) in answers {
                    if unknown.contains(&item) && CHOICES.contains(&group.as_str()) {
                        known.insert(item, group);
                    }
                }
                if let Ok(t) = toml::to_string(&known) {
                    let _ = std::fs::create_dir_all(&dirs.root)
                        .and_then(|()| std::fs::write(dirs.root.join("groups.toml"), t));
                }
            }
            Err(e) => why = Some(e),
        }
    }
    let groups = items
        .iter()
        .map(|(s, n)| {
            by_source(s)
                .or_else(|| {
                    let g = known.get(&key(s, n))?;
                    CHOICES.into_iter().find(|c| c == g)
                })
                .unwrap_or_else(|| fallback(s))
        })
        .collect();
    (groups, why)
}
