//! What is added to browsers: extensions of Chromium browsers and of Firefox and Zen, and Sine's mods. Read from the
//! profiles on disk. kaika lists them; removing one is done in the browser itself, which would otherwise restore it or
//! call its profile damaged.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// One extension or mod.
#[derive(Debug, Clone, PartialEq)]
pub struct Addon {
    /// `chrome`, `brave`, `edge`, `firefox`, `zen` or `sine`.
    pub source: &'static str,
    pub name: String,
    pub version: String,
    pub id: String,
}

const CHROMIUM: [(&str, &str); 3] = [
    ("chrome", "Google/Chrome"),
    ("brave", "BraveSoftware/Brave-Browser"),
    ("edge", "Microsoft Edge"),
];
const GECKO: [(&str, &str); 2] = [("firefox", "Firefox"), ("zen", "zen")];
/// Parts of Chrome itself that sit among the extensions.
const BUILT_IN: [&str; 1] = ["nmmhkkegccagdldgiimedpiccmgmieda"];

/// The sources, for messages.
pub fn is_source(s: &str) -> bool {
    s == "sine" || CHROMIUM.iter().chain(&GECKO).any(|(id, _)| *id == s)
}

/// How to remove one: where in the browser to click.
pub fn how_to_remove(source: &str, id: &str) -> String {
    match source {
        "chrome" => format!("open chrome://extensions/?id={id} in Chrome and click Remove"),
        "brave" => format!("open brave://extensions/?id={id} in Brave and click Remove"),
        "edge" => format!("open edge://extensions/?id={id} in Edge and click Remove"),
        "sine" => "open Zen's settings, go to Sine Mods and remove it there".into(),
        other => format!("open about:addons in {other}, then Remove"),
    }
}

/// Every add-on in any profile, once per source.
pub fn addons(home: &Path) -> Vec<Addon> {
    let support = home.join("Library/Application Support");
    let mut v = vec![];
    for (source, dir) in CHROMIUM {
        for profile in subfolders(&support.join(dir)) {
            chromium(source, &profile, &mut v);
        }
    }
    for (source, dir) in GECKO {
        for profile in subfolders(&support.join(dir).join("Profiles")) {
            gecko(source, &profile, &mut v);
            sine(&profile, &mut v);
        }
    }
    v.sort_by(|a, b| (a.source, &a.id).cmp(&(b.source, &b.id)));
    v.dedup_by(|a, b| a.source == b.source && a.id == b.id);
    v
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

fn json(file: &Path) -> Value {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

fn chromium(source: &'static str, profile: &Path, v: &mut Vec<Addon>) {
    for ext in subfolders(&profile.join("Extensions")) {
        let id = ext
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        // Chromium ids are 32 letters; anything else here is scratch space.
        if id.len() != 32 || BUILT_IN.contains(&id.as_str()) {
            continue;
        }
        let Some(newest) = subfolders(&ext).into_iter().max() else {
            continue;
        };
        let manifest = json(&newest.join("manifest.json"));
        let mut name = text(&manifest["name"]);
        if let Some(key) = name
            .strip_prefix("__MSG_")
            .and_then(|k| k.strip_suffix("__"))
        {
            let locale = text(&manifest["default_locale"]);
            let messages = json(&newest.join("_locales").join(locale).join("messages.json"));
            name = messages
                .as_object()
                .and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)))
                .map(|(_, m)| text(&m["message"]))
                .unwrap_or_default();
        }
        v.push(Addon {
            source,
            name: if name.is_empty() { id.clone() } else { name },
            version: text(&manifest["version"]),
            id,
        });
    }
}

fn gecko(source: &'static str, profile: &Path, v: &mut Vec<Addon>) {
    let file = json(&profile.join("extensions.json"));
    for a in file["addons"].as_array().into_iter().flatten() {
        // Only what a person added: built-ins live elsewhere.
        if a["location"] != "app-profile" {
            continue;
        }
        let id = text(&a["id"]);
        let name = text(&a["defaultLocale"]["name"]);
        if id.is_empty() {
            continue;
        }
        v.push(Addon {
            source,
            name: if name.is_empty() { id.clone() } else { name },
            version: text(&a["version"]),
            id,
        });
    }
}

fn sine(profile: &Path, v: &mut Vec<Addon>) {
    let file = json(&profile.join("chrome/sine-mods/mods.json"));
    for (id, m) in file.as_object().into_iter().flatten() {
        let name = text(&m["name"]);
        v.push(Addon {
            source: "sine",
            name: if name.is_empty() { id.clone() } else { name },
            version: text(&m["version"]),
            id: id.clone(),
        });
    }
}
