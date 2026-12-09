//! A plan is what kaika is about to do. It is always printed before anything changes.

use crate::browser::{self, Place};
use crate::direct::Job;
use crate::manifest::Entry;
use crate::recipe::Recipe;
use serde_json::json;
use std::path::PathBuf;

/// One step of a plan.
pub enum Action {
    Cmd {
        argv: Vec<String>,
        admin: bool,
    },
    Direct(Box<Job>),
    /// After a backend install: look the version up and write the manifest.
    Record {
        source: String,
        name: String,
        reference: String,
        resolved_by: String,
    },
    Unrecord {
        source: String,
        name: String,
    },
    /// Write down something installed without kaika; `how` says what that means for it.
    Adopt {
        entry: Box<Entry>,
        how: String,
        /// Learned recipe (e.g. from a Sparkle feed or Electron `app-update.yml`) saved when the adoption executes.
        recipe: Option<Box<Recipe>>,
    },
    /// Quit these running apps and open them again.
    Restart {
        apps: Vec<crate::commands::Running>,
    },
    /// Let Homebrew take over an adopted app and upgrade it; the app is left as it is if Homebrew cannot.
    HandOver {
        name: String,
        token: String,
    },
    RemoveDirect {
        entry: Entry,
        zap: bool,
    },
    /// A browser must be closed while its profile changes.
    Quit {
        browser: &'static str,
    },
    RemoveAddon {
        source: String,
        id: String,
        name: String,
        places: Vec<Place>,
    },
    Reopen {
        browser: &'static str,
    },
    /// Put a browser extension's signed file into a profile.
    AddFile {
        browser: &'static str,
        id: String,
        name: String,
        version: String,
        url: String,
        sha256: String,
        dest: PathBuf,
    },
    /// Name a Chromium extension in the browser's External Extensions folder.
    AddExternal {
        browser: &'static str,
        id: String,
        name: String,
        file: PathBuf,
    },
}

impl Action {
    /// The line the plan shows for this step.
    pub fn describe(&self) -> String {
        match self {
            Action::Cmd { argv, admin } => {
                format!(
                    "run: {}{}",
                    argv.join(" "),
                    if *admin {
                        "   (needs administrator rights)"
                    } else {
                        ""
                    }
                )
            }
            Action::Direct(j) => j.describe(),
            Action::Record { source, name, .. } => {
                format!("record {source}:{name} in the manifest")
            }
            Action::Adopt { entry, how, .. } => format!("adopt {} ({how})", entry.name),
            Action::Unrecord { source, name } => {
                format!("remove {source}:{name} from the manifest")
            }
            Action::Quit { browser } => {
                format!(
                    "quit {} (it must be closed for this)",
                    browser::app(browser).0
                )
            }
            Action::RemoveAddon { name, places, .. } => format!(
                "move {name} to the Trash: {}",
                places
                    .iter()
                    .map(|p| p.file.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Action::Reopen { browser } => format!("open {} again", browser::app(browser).0),
            Action::AddFile {
                name,
                version,
                url,
                dest,
                ..
            } => format!(
                "download {name} {version} from {url}, check its SHA-256, and put it at {}",
                dest.display()
            ),
            Action::AddExternal {
                browser,
                name,
                file,
                ..
            } => format!(
                "write {}, so that {} installs {name} from the Web Store",
                file.display(),
                browser::app(browser).0
            ),
            Action::Restart { apps } => format!(
                "quit and open again: {}",
                apps.iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Action::HandOver { name, token } => {
                format!(
                    "hand {name} to Homebrew (brew install --cask --adopt {token}, then brew upgrade --cask {token}); if that fails it stays as it is"
                )
            }
            Action::RemoveDirect { entry, zap } => format!(
                "move {} to the Trash{}",
                if entry.path.is_empty() {
                    &entry.name
                } else {
                    &entry.path
                },
                if *zap {
                    " and remove its support files"
                } else {
                    ""
                }
            ),
        }
    }
}

/// What starts every heading, as in Homebrew.
pub const ARROW: &str = "==>";

/// The arrow as printed: bold blue on a terminal, plain in a pipe or with `NO_COLOR`.
pub fn arrow() -> &'static str {
    use std::io::IsTerminal;
    if std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() {
        "\x1b[1;34m==>\x1b[0m"
    } else {
        ARROW
    }
}

/// What kaika is about to do; always shown before anything changes.
pub struct Plan {
    pub title: String,
    pub actions: Vec<Action>,
    pub warnings: Vec<String>,
    /// The steps do not depend on each other (`upgrade --all`): a failed one is reported at the end instead of
    /// stopping the rest.
    pub keep_going: bool,
}

impl Plan {
    /// The plan as text.
    pub fn render(&self) -> String {
        let mut s = format!("{ARROW} Plan: {}\n", self.title);
        for (i, a) in self.actions.iter().enumerate() {
            s += &format!("    {}. {}\n", i + 1, a.describe());
        }
        for w in &self.warnings {
            s += &format!("    warning: {w}\n");
        }
        s
    }

    /// The plan as JSON (for `--json`).
    pub fn to_json(&self) -> serde_json::Value {
        json!({ "title": self.title, "actions": self.actions.iter().map(Action::describe).collect::<Vec<_>>(), "warnings": self.warnings })
    }

    /// Does the plan change anything beyond bookkeeping?
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }
}

/// What to do with a plan, given the flags and whether there is a terminal.
#[derive(Debug, PartialEq)]
pub enum Decision {
    DryRun,
    Run,
    Cancelled,
    NeedsConfirmation,
}

/// `-n` wins; `-y` runs; with a terminal ask; without one, refuse to guess.
pub fn decide(dry_run: bool, yes: bool, tty: bool, ask: impl FnOnce() -> bool) -> Decision {
    if dry_run {
        Decision::DryRun
    } else if yes {
        Decision::Run
    } else if !tty {
        Decision::NeedsConfirmation
    } else if ask() {
        Decision::Run
    } else {
        Decision::Cancelled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_beats_everything() {
        assert_eq!(decide(true, true, true, || true), Decision::DryRun);
    }

    #[test]
    fn yes_skips_the_prompt() {
        assert_eq!(
            decide(false, true, false, || panic!("must not ask")),
            Decision::Run
        );
    }

    #[test]
    fn no_terminal_and_no_yes_never_runs() {
        assert_eq!(
            decide(false, false, false, || true),
            Decision::NeedsConfirmation
        );
    }

    #[test]
    fn terminal_asks_and_respects_the_answer() {
        assert_eq!(decide(false, false, true, || true), Decision::Run);
        assert_eq!(decide(false, false, true, || false), Decision::Cancelled);
    }

    #[test]
    fn render_lists_actions_and_warnings() {
        let p = Plan {
            title: "install jq".into(),
            actions: vec![Action::Cmd {
                argv: vec!["brew".into(), "install".into(), "jq".into()],
                admin: false,
            }],
            warnings: vec!["w".into()],
            keep_going: false,
        };
        let t = p.render();
        assert!(
            t.contains("==> Plan: install jq\n")
                && t.contains("    1. run: brew install jq")
                && t.contains("warning: w")
        );
    }
}
