//! What is added to browsers: extensions of Chromium browsers and of Firefox and Zen, and Sine's mods. Read from the
//! profiles on disk. In Firefox and Zen an extension is a file in the profile, and a Sine mod a folder: with the
//! browser closed kaika can move them to the Trash. Chromium browsers put a deleted extension back, so there the
//! removing is done in the browser.

use crate::addon_store::is_chrome_id;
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

/// Whether this is one of the Chromium-based browser sources.
pub fn is_chromium(s: &str) -> bool {
    CHROMIUM.iter().any(|(id, _)| *id == s)
}

/// Whether this is one of the add-on sources.
pub fn is_source(s: &str) -> bool {
    s == "sine" || CHROMIUM.iter().chain(&GECKO).any(|(id, _)| *id == s)
}

/// The application's name and its process name.
pub fn app(browser: &str) -> (&'static str, &'static str) {
    match browser {
        "chrome" => ("Google Chrome", "Google Chrome"),
        "brave" => ("Brave Browser", "Brave Browser"),
        "edge" => ("Microsoft Edge", "Microsoft Edge"),
        "firefox" => ("Firefox", "firefox"),
        _ => ("Zen", "zen"),
    }
}

/// The browser's own page for a Chromium extension. Only valid 32-char Chromium extension IDs are accepted.
pub fn page(source: &str, id: &str) -> Option<String> {
    (is_chromium(source) && is_chrome_id(id)).then(|| format!("{source}://extensions/?id={id}"))
}

/// Where one removable add-on sits in one profile.
#[derive(Debug, Clone)]
pub struct Place {
    /// `firefox`, `zen`, `chrome`, `brave`, or `edge`.
    pub browser: &'static str,
    pub profile: PathBuf,
    /// The extension's file, or the mod's folder.
    pub file: PathBuf,
}

/// The file that tells a Chromium browser (`chrome`, `brave`, `edge`) to install an extension from the Web Store,
/// and whose removal uninstalls it.
pub fn external(home: &Path, browser: &str, id: &str) -> Option<PathBuf> {
    let (_, dir) = CHROMIUM.iter().find(|(b, _)| *b == browser)?;
    Some(
        home.join("Library/Application Support")
            .join(dir)
            .join("External Extensions")
            .join(format!("{id}.json")),
    )
}

/// The profile a Firefox or Zen starts with.
pub fn default_profile(home: &Path, browser: &str) -> Option<PathBuf> {
    let (_, dir) = GECKO.iter().find(|(b, _)| *b == browser)?;
    let root = home.join("Library/Application Support").join(dir);
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap_or_default();
    // The installation's own choice comes first, then the profile marked as default, then an only one.
    let of_install = |text: &str| {
        text.lines()
            .filter_map(|l| l.trim().strip_prefix("Default="))
            .find(|v| *v != "1")
            .map(|p| root.join(p))
    };
    let marked = || {
        read("profiles.ini")
            .split("\n[")
            .find(|s| s.lines().any(|l| l.trim() == "Default=1"))
            .and_then(|s| s.lines().find_map(|l| l.trim().strip_prefix("Path=")))
            .map(|p| root.join(p))
    };
    let only = || match subfolders(&root.join("Profiles")).as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    };
    of_install(&read("installs.ini"))
        .or_else(|| of_install(&read("profiles.ini")))
        .or_else(marked)
        .or_else(only)
        .filter(|p| p.is_dir())
}

/// Every copy of an add-on that kaika can move away: a Firefox or Zen extension's file or a Sine mod's folder inside
/// a profile, or the file that makes Chrome keep an extension. Empty for anything else.
pub fn places(home: &Path, source: &str, id: &str) -> Vec<Place> {
    let support = home.join("Library/Application Support");
    let plain = Path::new(id).file_name().is_some_and(|n| n == id);
    let mut v = vec![];
    if let Some((browser, dir)) = CHROMIUM.iter().find(|(b, _)| *b == source)
        && is_chrome_id(id)
        && let Some(file) = external(home, browser, id)
        && file.is_file()
    {
        v.push(Place {
            browser,
            profile: support.join(dir),
            file,
        });
    }
    for (browser, dir) in GECKO {
        for profile in subfolders(&support.join(dir).join("Profiles")) {
            let file = if source == "sine" {
                let mods = json(&profile.join("chrome/sine-mods/mods.json"));
                (plain && mods.get(id).is_some()).then(|| profile.join("chrome/sine-mods").join(id))
            } else if source == browser {
                json(&profile.join("extensions.json"))["addons"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|a| a["location"] == "app-profile" && a["id"] == id)
                    .filter_map(|a| a["path"].as_str().map(PathBuf::from))
                    .find(|p| p.parent() == Some(&profile.join("extensions")) && p.exists())
            } else {
                None
            };
            if let Some(file) = file {
                v.push(Place {
                    browser,
                    profile: profile.clone(),
                    file,
                });
            }
        }
    }
    v
}

/// Take a mod out of Sine's records: its entry in `mods.json` and the style imports that point into its folder.
pub fn forget_mod(profile: &Path, id: &str) -> anyhow::Result<()> {
    let dir = profile.join("chrome/sine-mods");
    let list = dir.join("mods.json");
    let mut mods = json(&list);
    if let Some(map) = mods.as_object_mut() {
        map.remove(id);
        std::fs::write(&list, serde_json::to_string_pretty(&mods)?)?;
    }
    let inside = format!("/sine-mods/{}/", id.replace(' ', "%20"));
    for name in ["chrome.css", "content.css"] {
        let file = dir.join(name);
        if let Ok(text) = std::fs::read_to_string(&file) {
            let kept: String = text
                .split_inclusive('\n')
                .filter(|l| !l.contains(&inside))
                .collect();
            if kept != text {
                std::fs::write(&file, kept)?;
            }
        }
    }
    Ok(())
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

/// The folders that change when an add-on or a mod is installed, in every profile there is.
pub fn folders(home: &Path) -> Vec<PathBuf> {
    let support = home.join("Library/Application Support");
    let mut v = vec![];
    for (_, dir) in CHROMIUM {
        v.extend(
            subfolders(&support.join(dir))
                .iter()
                .map(|p| p.join("Extensions")),
        );
    }
    for (_, dir) in GECKO {
        for profile in subfolders(&support.join(dir).join("Profiles")) {
            v.push(profile.join("extensions"));
            v.push(profile.join("chrome/sine-mods"));
        }
    }
    v.retain(|p| p.is_dir());
    v.sort();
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
        // Chromium ids are 32 lowercase letters a..=p; anything else here is scratch space or untrusted.
        if !is_chrome_id(&id) || BUILT_IN.contains(&id.as_str()) {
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
        // A removed file stays in this list until the browser has started again.
        let gone = a["path"].as_str().is_some_and(|p| !Path::new(p).exists());
        if id.is_empty() || gone {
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
