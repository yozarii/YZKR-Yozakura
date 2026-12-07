//! User configuration: the backend preference order, and whether models may be used at all.

use crate::paths::{Dirs, write_atomic};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// The preference order among backends when a name is carried by several (the user can change it with `config set order`).
pub const DEFAULT_ORDER: [&str; 6] = ["brew", "cask", "uv", "npm", "mas", "direct"];
/// The settings `kaika config` knows.
pub const KEYS: [&str; 5] = ["order", "models", "key_command", "key_store", "adopt"];

/// The contents of `~/.kaika/kaika.toml`.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    /// "off" turns off every model call and the web lookups that feed them. Anything else (or unset) leaves them on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<String>,
    /// A command whose stdout is the Gemini API key, e.g. a password manager's "print this secret".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_command: Option<String>,
    /// "keychain" once `kaika setup` has stored the key in the macOS Keychain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_store: Option<String>,
    /// "on" makes kaika adopt what was installed without it by itself; otherwise `kaika adopt` does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adopt: Option<String>,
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
            "models" => {
                if self.models_enabled() {
                    "on".into()
                } else {
                    "off".into()
                }
            }
            "key_command" => self.key_command.clone().unwrap_or_default(),
            "key_store" => self.key_store.clone().unwrap_or_default(),
            "adopt" => if self.adopt_enabled() { "on" } else { "off" }.into(),
            _ => bail!("unknown key '{key}' (keys: {})", KEYS.join(", ")),
        })
    }

    /// Change a setting; unknown keys and bad values are errors.
    pub fn set(&mut self, key: &str, value: &str) -> Result<()> {
        match key {
            "order" => {
                self.order = value
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
            "models" => match value {
                "on" | "off" => self.models = Some(value.into()),
                _ => bail!("models must be 'on' or 'off'"),
            },
            "adopt" => match value {
                "on" | "off" => self.adopt = Some(value.into()),
                _ => bail!("adopt must be 'on' or 'off'"),
            },
            "key_store" => match value {
                "keychain" => self.key_store = Some(value.into()),
                "" | "none" => self.key_store = None,
                _ => bail!("key_store must be 'keychain' or 'none'"),
            },
            "key_command" => {
                self.key_command = Some(value.trim().to_string()).filter(|c| !c.is_empty())
            }
            _ => bail!("unknown key '{key}' (keys: {})", KEYS.join(", ")),
        }
        Ok(())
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
    fn set_and_get_round_trip() {
        let mut c = Config::default();
        c.set("order", "cask, brew").unwrap();
        assert_eq!(c.get("order").unwrap(), "cask,brew");
        c.set("models", "off").unwrap();
        assert!(!c.models_enabled());
        assert_eq!(c.get("models").unwrap(), "off");
        c.set("models", "on").unwrap();
        assert!(c.set("models", "maybe").is_err());
        assert!(c.set("nope", "x").is_err());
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
