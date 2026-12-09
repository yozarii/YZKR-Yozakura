//! User configuration: single source-of-truth key registry and `~/.kaika/kaika.toml` persistence.

use crate::paths::{Dirs, write_atomic};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The preference order among backends when a name is carried by several (`kaika config set order`).
pub const DEFAULT_ORDER: [&str; 6] = ["brew", "cask", "uv", "npm", "mas", "direct"];
/// Allowed values for `default_browser`.
pub const BROWSERS: [&str; 5] = ["zen", "firefox", "chrome", "brave", "edge"];
/// Allowed values for `default_editor`.
pub const EDITORS: [&str; 3] = ["vscode", "cursor", "windsurf"];

/// Metadata for one configuration setting. Drives `get`, `set`, `unset`, `reset`, help/table display, JSON, templates,
/// and shell completions from a single definition.
#[derive(Debug, Clone, Copy)]
pub struct KeySpec {
    pub name: &'static str,
    pub default: &'static str,
    pub values: &'static str,
    pub description: &'static str,
}

/// Every setting `kaika config` knows, in display order.
pub const KEY_SPECS: &[KeySpec] = &[
    KeySpec {
        name: "order",
        default: "brew,cask,uv,npm,mas,direct",
        values: "comma-separated backend ids",
        description: "Backend priority order when a package exists in several sources",
    },
    KeySpec {
        name: "models",
        default: "on",
        values: "on | off",
        description: "Allow Gemini AI disambiguation and web discovery",
    },
    KeySpec {
        name: "group_with_ai",
        default: "on",
        values: "on | off",
        description: "Allow sending installed package names to Gemini Flash to organize `kaika list` groups",
    },
    KeySpec {
        name: "key_command",
        default: "",
        values: "shell command (or empty)",
        description: "Shell command that prints the Gemini API key on stdout (e.g. from a password manager)",
    },
    KeySpec {
        name: "key_store",
        default: "",
        values: "keychain | none",
        description: "Where `kaika setup` stores the Gemini API key",
    },
    KeySpec {
        name: "adopt",
        default: "off",
        values: "on | off",
        description: "Auto-adopt unmanaged apps, tools, and packages on commands",
    },
    KeySpec {
        name: "default_browser",
        default: "",
        values: "zen | firefox | chrome | brave | edge | none",
        description: "Preferred browser for extension installs when several browsers are installed",
    },
    KeySpec {
        name: "default_editor",
        default: "",
        values: "vscode | cursor | windsurf | none",
        description: "Preferred editor for extension installs when several editors are installed",
    },
    KeySpec {
        name: "zap_by_default",
        default: "off",
        values: "on | off",
        description: "Always remove app support files, caches, and preferences on `kaika uninstall`",
    },
    KeySpec {
        name: "offline_check",
        default: "on",
        values: "on | off",
        description: "Run the quick online connectivity check before network commands",
    },
    KeySpec {
        name: "extra_app_dirs",
        default: "",
        values: "comma-separated paths (or empty)",
        description: "Extra folders to scan for .app bundles (supports ~)",
    },
    KeySpec {
        name: "extra_bin_dirs",
        default: "",
        values: "comma-separated paths (or empty)",
        description: "Extra folders to scan for standalone CLI binaries (supports ~)",
    },
];

/// Look up metadata for a key by name.
pub fn spec(key: &str) -> Option<&'static KeySpec> {
    KEY_SPECS.iter().find(|s| s.name == key)
}

/// Every known key name, in display order.
pub fn key_names() -> Vec<&'static str> {
    KEY_SPECS.iter().map(|s| s.name).collect()
}

/// Generate a commented `kaika.toml` template directly from [`KEY_SPECS`].
pub fn template() -> String {
    let mut out = String::from(
        "# kaika configuration (~/.kaika/kaika.toml)\n# Uncomment any setting to override its default.\n\n",
    );
    for s in KEY_SPECS {
        out.push_str(&format!("# {} ({})\n", s.description, s.values));
        match s.name {
            "order" => {
                let items: Vec<String> = DEFAULT_ORDER.iter().map(|v| format!("\"{v}\"")).collect();
                out.push_str(&format!("# order = [{}]\n\n", items.join(", ")));
            }
            "extra_app_dirs" | "extra_bin_dirs" => {
                out.push_str(&format!("# {} = []\n\n", s.name));
            }
            _ => {
                out.push_str(&format!("# {} = {:?}\n\n", s.name, s.default));
            }
        }
    }
    out
}

fn unknown_key(key: &str) -> anyhow::Error {
    anyhow::anyhow!("unknown key '{key}' (keys: {})", key_names().join(", "))
}

fn parse_on_off(key: &str, value: &str) -> Result<String> {
    match value {
        "on" | "off" => Ok(value.into()),
        _ => bail!("{key} must be 'on' or 'off'"),
    }
}

fn parse_csv(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn expand_dir(home: &Path, raw: &str) -> PathBuf {
    if raw == "~" {
        home.to_path_buf()
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(raw)
    }
}

/// The contents of `~/.kaika/kaika.toml`.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    /// "off" turns off every model call and the web lookups that feed them. Anything else (or unset) leaves them on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<String>,
    /// "off" skips Gemini Flash grouping for `kaika list`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_with_ai: Option<String>,
    /// A command whose stdout is the Gemini API key, e.g. a password manager's "print this secret".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_command: Option<String>,
    /// "keychain" once `kaika setup` has stored the key in the macOS Keychain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_store: Option<String>,
    /// "on" makes kaika adopt what was installed without it by itself; otherwise `kaika adopt` does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adopt: Option<String>,
    /// Preferred browser for extension installs when several are installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_browser: Option<String>,
    /// Preferred editor for extension installs when several are installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_editor: Option<String>,
    /// "on" applies `--zap` behavior on `kaika uninstall` by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zap_by_default: Option<String>,
    /// "off" skips the quick online connectivity check before network commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offline_check: Option<String>,
    /// Extra directories to scan for `.app` bundles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_app_dirs: Vec<String>,
    /// Extra directories to scan for standalone CLI binaries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_bin_dirs: Vec<String>,
}

impl Config {
    /// Read the config; a missing file is the default, an unreadable or malformed one is an error (never silently ignored).
    pub fn load(dirs: &Dirs) -> Result<Config> {
        let path = dirs.root.join("kaika.toml");
        match std::fs::read_to_string(&path) {
            Ok(t) => toml::from_str(&t).with_context(|| format!("reading {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    /// Write the config.
    pub fn save(&self, dirs: &Dirs) -> Result<()> {
        write_atomic(
            &dirs.root.join("kaika.toml"),
            toml::to_string_pretty(self)?.as_bytes(),
        )?;
        Ok(())
    }

    /// The backend preference order: the configured one, else [`DEFAULT_ORDER`].
    pub fn order(&self) -> Vec<String> {
        if self.order.is_empty() {
            DEFAULT_ORDER.iter().map(|s| s.to_string()).collect()
        } else {
            self.order.clone()
        }
    }

    /// The value of a setting, as text.
    pub fn get(&self, key: &str) -> Result<String> {
        Ok(match key {
            "order" => self.order().join(","),
            "models" => if self.models_enabled() { "on" } else { "off" }.into(),
            "group_with_ai" => if self.group_with_ai.as_deref() == Some("off") {
                "off"
            } else {
                "on"
            }
            .into(),
            "key_command" => self.key_command.clone().unwrap_or_default(),
            "key_store" => self.key_store.clone().unwrap_or_default(),
            "adopt" => if self.adopt_enabled() { "on" } else { "off" }.into(),
            "default_browser" => self.default_browser.clone().unwrap_or_default(),
            "default_editor" => self.default_editor.clone().unwrap_or_default(),
            "zap_by_default" => if self.zap_by_default_enabled() {
                "on"
            } else {
                "off"
            }
            .into(),
            "offline_check" => if self.offline_check_enabled() {
                "on"
            } else {
                "off"
            }
            .into(),
            "extra_app_dirs" => self.extra_app_dirs.join(","),
            "extra_bin_dirs" => self.extra_bin_dirs.join(","),
            _ => return Err(unknown_key(key)),
        })
    }

    /// Whether `key` is currently unset (using its built-in default).
    pub fn is_default(&self, key: &str) -> Result<bool> {
        Ok(match key {
            "order" => self.order.is_empty(),
            "models" => self.models.is_none(),
            "group_with_ai" => self.group_with_ai.is_none(),
            "key_command" => self.key_command.is_none(),
            "key_store" => self.key_store.is_none(),
            "adopt" => self.adopt.is_none(),
            "default_browser" => self.default_browser.is_none(),
            "default_editor" => self.default_editor.is_none(),
            "zap_by_default" => self.zap_by_default.is_none(),
            "offline_check" => self.offline_check.is_none(),
            "extra_app_dirs" => self.extra_app_dirs.is_empty(),
            "extra_bin_dirs" => self.extra_bin_dirs.is_empty(),
            _ => return Err(unknown_key(key)),
        })
    }

    /// Change a setting; unknown keys and bad values are errors.
    pub fn set(&mut self, key: &str, value: &str) -> Result<()> {
        match key {
            "order" => self.order = parse_csv(value),
            "models" => self.models = Some(parse_on_off("models", value)?),
            "group_with_ai" => self.group_with_ai = Some(parse_on_off("group_with_ai", value)?),
            "adopt" => self.adopt = Some(parse_on_off("adopt", value)?),
            "zap_by_default" => self.zap_by_default = Some(parse_on_off("zap_by_default", value)?),
            "offline_check" => self.offline_check = Some(parse_on_off("offline_check", value)?),
            "key_store" => match value {
                "keychain" => self.key_store = Some(value.into()),
                "" | "none" => self.key_store = None,
                _ => bail!("key_store must be 'keychain' or 'none'"),
            },
            "key_command" => {
                self.key_command = Some(value.trim().to_string()).filter(|c| !c.is_empty());
            }
            "default_browser" => {
                let v = value.trim().to_lowercase();
                if v.is_empty() || v == "none" {
                    self.default_browser = None;
                } else if BROWSERS.contains(&v.as_str()) {
                    self.default_browser = Some(v);
                } else {
                    bail!(
                        "default_browser must be one of {} or 'none'",
                        BROWSERS.join(", ")
                    );
                }
            }
            "default_editor" => {
                let v = value.trim().to_lowercase();
                if v.is_empty() || v == "none" {
                    self.default_editor = None;
                } else if EDITORS.contains(&v.as_str()) {
                    self.default_editor = Some(v);
                } else {
                    bail!(
                        "default_editor must be one of {} or 'none'",
                        EDITORS.join(", ")
                    );
                }
            }
            "extra_app_dirs" => self.extra_app_dirs = parse_csv(value),
            "extra_bin_dirs" => self.extra_bin_dirs = parse_csv(value),
            _ => return Err(unknown_key(key)),
        }
        Ok(())
    }

    /// Reset a single setting back to its default.
    pub fn unset(&mut self, key: &str) -> Result<()> {
        match key {
            "order" => self.order.clear(),
            "models" => self.models = None,
            "group_with_ai" => self.group_with_ai = None,
            "key_command" => self.key_command = None,
            "key_store" => self.key_store = None,
            "adopt" => self.adopt = None,
            "default_browser" => self.default_browser = None,
            "default_editor" => self.default_editor = None,
            "zap_by_default" => self.zap_by_default = None,
            "offline_check" => self.offline_check = None,
            "extra_app_dirs" => self.extra_app_dirs.clear(),
            "extra_bin_dirs" => self.extra_bin_dirs.clear(),
            _ => return Err(unknown_key(key)),
        }
        Ok(())
    }

    /// Names of all keys currently explicitly configured (not at their default).
    pub fn non_default_keys(&self) -> Vec<&'static str> {
        KEY_SPECS
            .iter()
            .filter(|s| !self.is_default(s.name).unwrap_or(true))
            .map(|s| s.name)
            .collect()
    }

    /// Whether `kaika config set adopt on` asked for adopting by itself.
    pub fn adopt_enabled(&self) -> bool {
        self.adopt.as_deref() == Some("on")
    }

    /// Models, and web discovery of vendor downloads, can be switched off: `KAIKA_MODELS=off`, or `kaika config set models off`.
    pub fn models_enabled(&self) -> bool {
        std::env::var("KAIKA_MODELS").as_deref() != Ok("off")
            && self.models.as_deref() != Some("off")
    }

    /// Whether Gemini Flash may be used to group `kaika list`.
    pub fn group_with_ai_enabled(&self) -> bool {
        self.models_enabled() && self.group_with_ai.as_deref() != Some("off")
    }

    /// Whether `kaika uninstall` should apply `--zap` by default.
    pub fn zap_by_default_enabled(&self) -> bool {
        self.zap_by_default.as_deref() == Some("on")
    }

    /// Whether the quick online connectivity check runs before network commands.
    pub fn offline_check_enabled(&self) -> bool {
        self.offline_check.as_deref() != Some("off")
    }

    /// Configured extra `.app` scan directories with `~` expanded.
    pub fn extra_app_dirs(&self, home: &Path) -> Vec<PathBuf> {
        self.extra_app_dirs
            .iter()
            .map(|d| expand_dir(home, d))
            .collect()
    }

    /// Configured extra standalone binary scan directories with `~` expanded.
    pub fn extra_bin_dirs(&self, home: &Path) -> Vec<PathBuf> {
        self.extra_bin_dirs
            .iter()
            .map(|d| expand_dir(home, d))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_order_matches_the_design() {
        assert_eq!(
            Config::default().order(),
            ["brew", "cask", "uv", "npm", "mas", "direct"]
        );
    }

    #[test]
    fn every_spec_key_supports_get_is_default_and_unset() {
        let mut c = Config::default();
        for s in KEY_SPECS {
            assert!(c.get(s.name).is_ok(), "get failed for {}", s.name);
            assert!(
                c.is_default(s.name).unwrap(),
                "{} should start as default",
                s.name
            );
            assert!(c.unset(s.name).is_ok(), "unset failed for {}", s.name);
        }
        assert!(c.non_default_keys().is_empty());
    }

    #[test]
    fn set_get_and_unset_round_trip() {
        let mut c = Config::default();
        c.set("order", "cask, brew").unwrap();
        assert_eq!(c.get("order").unwrap(), "cask,brew");
        assert!(!c.is_default("order").unwrap());
        c.unset("order").unwrap();
        assert!(c.is_default("order").unwrap());

        c.set("models", "off").unwrap();
        assert!(!c.models_enabled());
        assert_eq!(c.get("models").unwrap(), "off");
        c.set("models", "on").unwrap();
        assert!(c.set("models", "maybe").is_err());

        c.set("group_with_ai", "off").unwrap();
        assert_eq!(c.get("group_with_ai").unwrap(), "off");
        assert!(!c.group_with_ai_enabled());
        c.unset("group_with_ai").unwrap();
        assert_eq!(c.get("group_with_ai").unwrap(), "on");

        c.set("default_browser", "Zen").unwrap();
        assert_eq!(c.get("default_browser").unwrap(), "zen");
        assert!(c.set("default_browser", "safari").is_err());
        c.set("default_browser", "none").unwrap();
        assert!(c.is_default("default_browser").unwrap());

        c.set("default_editor", "Cursor").unwrap();
        assert_eq!(c.get("default_editor").unwrap(), "cursor");
        assert!(c.set("default_editor", "emacs").is_err());
        c.unset("default_editor").unwrap();
        assert!(c.is_default("default_editor").unwrap());

        c.set("zap_by_default", "on").unwrap();
        assert!(c.zap_by_default_enabled());
        c.set("offline_check", "off").unwrap();
        assert!(!c.offline_check_enabled());

        c.set("extra_app_dirs", "~/MyApps, /opt/apps").unwrap();
        assert_eq!(
            c.extra_app_dirs(Path::new("/Users/me")),
            vec![
                PathBuf::from("/Users/me/MyApps"),
                PathBuf::from("/opt/apps")
            ]
        );
        c.set("extra_bin_dirs", "~/scripts").unwrap();
        assert_eq!(
            c.extra_bin_dirs(Path::new("/Users/me")),
            vec![PathBuf::from("/Users/me/scripts")]
        );
        assert!(c.set("nope", "x").is_err());
    }

    #[test]
    fn template_mentions_every_key_and_parses_as_empty_config() {
        let t = template();
        for s in KEY_SPECS {
            assert!(t.contains(s.name), "template missing {}", s.name);
        }
        let parsed: Config = toml::from_str(&t).unwrap();
        assert_eq!(parsed, Config::default());
    }

    #[test]
    fn the_retired_settings_are_gone() {
        let mut c = Config::default();
        for k in ["model", "escalation", "resolver"] {
            assert!(
                c.set(k, "x").is_err() && c.get(k).is_err(),
                "{k} must not exist any more"
            );
        }
    }
}
