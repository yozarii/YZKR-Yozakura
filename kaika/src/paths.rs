//! Where kaika keeps things: one dedicated home, `~/.kaika`, as cargo, rustup and bun do.
//!
//! ```text
//! ~/.kaika/
//!   kaika.toml        configuration
//!   recipes/          your recipes and the ones kaika learned
//!   manifest.toml     what kaika installed, from where
//!   bin/              command-line tools (the only folder to put on PATH)
//!   packages/<name>/<version>/   unpacked command-line packages
//!   cache/            downloads and staging
//! ```
//!
//! Apps still go to `/Applications`. `KAIKA_HOME` moves the whole tree (tests and sandboxes use it).

use crate::runner::{Runner, argv};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to `path` atomically via a PID- and call-unique temp file in the same directory.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{name}.{}.{seq}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Resolved Homebrew prefix (`KAIKA_BREW_PREFIX`, else `/opt/homebrew`).
pub fn brew_prefix() -> PathBuf {
    std::env::var_os("KAIKA_BREW_PREFIX")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/opt/homebrew"))
}

/// Top-level string entries parsed from an app's `Contents/Info.plist`.
#[derive(Debug, Default, Clone)]
pub struct InfoPlist {
    strings: HashMap<String, String>,
}

impl InfoPlist {
    /// Read an app bundle's `Contents/Info.plist` once (XML parsed directly; binary plists via `plutil -convert xml1`).
    pub fn read(r: &dyn Runner, app: &Path) -> InfoPlist {
        let plist = app.join("Contents/Info.plist");
        let Ok(bytes) = std::fs::read(&plist) else {
            return InfoPlist::default();
        };
        let xml = if bytes.starts_with(b"bplist") {
            let path = plist.to_string_lossy().into_owned();
            match r.run(&argv(&["plutil", "-convert", "xml1", "-o", "-", &path])) {
                Ok(o) if o.ok() => o.stdout,
                _ => return InfoPlist::default(),
            }
        } else {
            match String::from_utf8(bytes) {
                Ok(s) => s,
                Err(_) => {
                    let path = plist.to_string_lossy().into_owned();
                    match r.run(&argv(&["plutil", "-convert", "xml1", "-o", "-", &path])) {
                        Ok(o) if o.ok() => o.stdout,
                        _ => return InfoPlist::default(),
                    }
                }
            }
        };
        InfoPlist::parse_xml(&xml)
    }

    pub fn get(&self, key: &str) -> &str {
        self.strings.get(key).map(String::as_str).unwrap_or("")
    }

    fn parse_xml(xml: &str) -> InfoPlist {
        let mut strings = HashMap::new();
        let mut depth: usize = 0;
        let mut pending_key: Option<String> = None;
        let mut i = 0;
        let bytes = xml.as_bytes();
        while i < bytes.len() {
            let Some(lt) = xml[i..].find('<') else {
                break;
            };
            i += lt;
            let Some(gt) = xml[i..].find('>') else {
                break;
            };
            let tag = xml[i + 1..i + gt].trim();
            i += gt + 1;
            if tag == "dict" {
                depth += 1;
                if depth > 1 {
                    pending_key = None;
                }
            } else if tag == "/dict" {
                depth = depth.saturating_sub(1);
                pending_key = None;
            } else if tag == "key" && depth == 1 {
                if let Some(end) = xml[i..].find("</key>") {
                    pending_key = Some(unescape_xml(xml[i..i + end].trim()));
                    i += end + "</key>".len();
                }
            } else if tag == "string" && depth == 1 {
                if let Some(end) = xml[i..].find("</string>") {
                    if let Some(k) = pending_key.take() {
                        strings.insert(k, unescape_xml(xml[i..i + end].trim()));
                    }
                    i += end + "</string>".len();
                }
            } else if depth == 1
                && !tag.starts_with('/')
                && !tag.starts_with('?')
                && !tag.starts_with('!')
            {
                // Any non-string value (array, integer, true, false, real, data, date) clears the pending key.
                pending_key = None;
            }
        }
        InfoPlist { strings }
    }
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Where kaika keeps things; the one place paths are decided.
#[derive(Debug, Clone)]
pub struct Dirs {
    /// The user's home directory.
    pub home: PathBuf,
    /// kaika's own home, `~/.kaika`: `kaika.toml`, `recipes/`, `manifest.toml`, `models/` and the folders below live here.
    pub root: PathBuf,
    pub cache: PathBuf,
    pub bin: PathBuf,
    pub packages: PathBuf,
    pub apps: PathBuf,
    /// The machine-wide Library folder, where installers put launch agents and daemons.
    pub library: PathBuf,
    /// Where hand-copied command-line tools usually are, besides `~/.local/bin` and `~/bin`.
    pub local_bin: PathBuf,
}

impl Dirs {
    /// The directories for this process's environment.
    pub fn from_env() -> Dirs {
        Dirs::from_lookup(|k| std::env::var(k).ok())
    }

    /// The directories for an environment given as a lookup (tests pass their own).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Dirs {
        let home = PathBuf::from(get("HOME").unwrap_or_else(|| ".".into()));
        let root = get("KAIKA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".kaika"));
        let apps = get("KAIKA_APPS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/Applications"));
        Dirs {
            cache: root.join("cache"),
            bin: root.join("bin"),
            packages: root.join("packages"),
            root,
            apps,
            library: get("KAIKA_LIBRARY")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/Library")),
            local_bin: get("KAIKA_LOCAL_BIN")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/usr/local/bin")),
            home,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn dirs(pairs: &[(&str, &str)]) -> Dirs {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Dirs::from_lookup(|k| m.get(k).cloned())
    }

    #[test]
    fn everything_lives_under_one_dedicated_home() {
        let d = dirs(&[("HOME", "/h")]);
        assert_eq!(d.root, PathBuf::from("/h/.kaika"));
        assert_eq!(d.cache, PathBuf::from("/h/.kaika/cache"));
        assert_eq!(d.bin, PathBuf::from("/h/.kaika/bin"));
        assert_eq!(d.packages, PathBuf::from("/h/.kaika/packages"));
        assert_eq!(d.apps, PathBuf::from("/Applications"));
    }

    #[test]
    fn kaika_home_moves_the_whole_tree() {
        let d = dirs(&[("HOME", "/h"), ("KAIKA_HOME", "/elsewhere")]);
        assert_eq!(d.bin, PathBuf::from("/elsewhere/bin"));
        assert_eq!(d.packages, PathBuf::from("/elsewhere/packages"));
        assert_eq!(d.home, PathBuf::from("/h"));
    }

    #[test]
    fn apps_dir_is_overridable() {
        let d = dirs(&[("HOME", "/h"), ("KAIKA_APPS_DIR", "/tmp/apps")]);
        assert_eq!(d.apps, PathBuf::from("/tmp/apps"));
    }

    #[test]
    fn info_plist_reads_top_level_strings_and_ignores_nested_dicts() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>com.example.app</string>
  <key>CFBundleShortVersionString</key><string>2.1</string>
  <key>Nested</key><dict>
    <key>CFBundleIdentifier</key><string>com.wrong.nested</string>
  </dict>
  <key>SUFeedURL</key><string>https://example.com/feed.xml?a=1&amp;b=2</string>
</dict></plist>"#;
        let p = InfoPlist::parse_xml(xml);
        assert_eq!(p.get("CFBundleIdentifier"), "com.example.app");
        assert_eq!(p.get("CFBundleShortVersionString"), "2.1");
        assert_eq!(p.get("SUFeedURL"), "https://example.com/feed.xml?a=1&b=2");
        assert_eq!(p.get("Missing"), "");
    }
}
