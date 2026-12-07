//! What the user does not want to hear about, upgrade or have: `~/.kaika/rules.toml`.
//!
//! An entry is `name` or `source:name`; a bare name covers every source, and `Google Chrome` covers the cask
//! `google-chrome`.

use crate::backend::app::norm;
use crate::paths::Dirs;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The three lists. Nothing is on any of them until the user puts it there.
#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    /// Left out of `list` and `status`.
    pub hidden: BTreeSet<String>,
    /// Kept at the version installed: no updates offered or run.
    pub pinned: BTreeSet<String>,
    /// Not to be installed or upgraded, and pointed out when it is there.
    pub blocked: BTreeSet<String>,
}

/// Does `entry` name the thing `name` from `source`?
pub fn names(entry: &str, source: &str, name: &str) -> bool {
    let (from, entry) = match entry.split_once(':') {
        Some((s, n)) => (Some(s), n),
        None => (None, entry),
    };
    from.is_none_or(|s| s == source)
        && (entry.eq_ignore_ascii_case(name)
            || (!norm(entry).is_empty() && norm(entry) == norm(name)))
}

/// Is the thing on `list`?
pub fn covers(list: &BTreeSet<String>, source: &str, name: &str) -> bool {
    list.iter().any(|e| names(e, source, name))
}

impl Rules {
    fn path(dirs: &Dirs) -> std::path::PathBuf {
        dirs.root.join("rules.toml")
    }

    /// The rules; none when there is no file. A file that cannot be read is an error: ignoring it would quietly
    /// lift every block.
    pub fn load(dirs: &Dirs) -> Result<Rules> {
        let path = Self::path(dirs);
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                toml::from_str(&text).with_context(|| format!("reading {}", path.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Rules::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    pub fn save(&self, dirs: &Dirs) -> Result<()> {
        std::fs::create_dir_all(&dirs.root)?;
        let path = Self::path(dirs);
        let new = path.with_extension("toml.new");
        std::fs::write(&new, toml::to_string(self)?)?;
        std::fs::rename(&new, &path)?;
        Ok(())
    }

    /// Should this thing be left at its version?
    pub fn held(&self, source: &str, name: &str) -> bool {
        covers(&self.pinned, source, name) || covers(&self.blocked, source, name)
    }

    /// Should an update of `package` (`source:name`) be offered?
    pub fn offers(&self, package: &str) -> bool {
        let (source, name) = package.split_once(':').unwrap_or(("", package));
        !self.held(source, name) && !covers(&self.hidden, source, name)
    }
}

#[cfg(test)]
mod tests {
    use super::names;

    #[test]
    fn a_bare_name_covers_every_source_and_a_prefixed_one_only_its_own() {
        assert!(names("jq", "brew", "jq") && names("JQ", "npm", "jq"));
        assert!(names("brew:jq", "brew", "jq") && !names("brew:jq", "npm", "jq"));
        assert!(names("Google Chrome", "cask", "google-chrome"));
        assert!(!names("jq", "brew", "yq") && !names("", "brew", "jq"));
    }
}
