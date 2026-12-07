//! Extensions of VS Code and its forks, through the editor's own command line.

use super::{Backend, Candidate, Pkg, out};
use crate::runner::{Runner, argv};

/// One editor: source id, CLI command, macOS app bundle name, Homebrew cask, display name, and extension dir under `$HOME`.
#[derive(Clone, Copy)]
pub struct Editor {
    pub id: &'static str,
    pub tool: &'static str,
    pub app_name: &'static str,
    pub cask: &'static str,
    pub display_name: &'static str,
    pub ext_dir: &'static str,
}

/// The editors kaika knows — single source of truth across groups, status, select, install, needs, schedule.
pub const EDITORS: [Editor; 3] = [
    Editor {
        id: "vscode",
        tool: "code",
        app_name: "Visual Studio Code.app",
        cask: "visual-studio-code",
        display_name: "Visual Studio Code",
        ext_dir: ".vscode/extensions",
    },
    Editor {
        id: "cursor",
        tool: "cursor",
        app_name: "Cursor.app",
        cask: "cursor",
        display_name: "Cursor",
        ext_dir: ".cursor/extensions",
    },
    Editor {
        id: "windsurf",
        tool: "windsurf",
        app_name: "Windsurf.app",
        cask: "windsurf",
        display_name: "Windsurf",
        ext_dir: ".windsurf/extensions",
    },
];

/// Whether `source` is one of the known editor extension backends.
pub fn is_editor(source: &str) -> bool {
    EDITORS.iter().any(|e| e.id == source)
}

/// Look up editor metadata by source id.
pub fn by_id(id: &str) -> Option<&'static Editor> {
    EDITORS.iter().find(|e| e.id == id)
}

impl Backend for Editor {
    fn id(&self) -> &'static str {
        self.id
    }
    fn tool(&self) -> &'static str {
        self.tool
    }
    fn installed(&self, r: &dyn Runner) -> Vec<Pkg> {
        out(r, &[self.tool, "--list-extensions", "--show-versions"])
            .lines()
            .filter_map(|l| l.trim().split_once('@'))
            .map(|(id, version)| Pkg {
                name: id.into(),
                version: version.into(),
                reference: id.into(),
            })
            .collect()
    }
    /// Never part of an ordinary name lookup: extensions are asked for as such (see `plugin`).
    fn search(&self, _: &dyn Runner, _: &str) -> Vec<Candidate> {
        Vec::new()
    }
    fn install_argv(&self, reference: &str) -> Vec<String> {
        argv(&[self.tool, "--install-extension", reference])
    }
    fn uninstall_argv(&self, reference: &str, _zap: bool) -> Vec<String> {
        argv(&[self.tool, "--uninstall-extension", reference])
    }
    fn upgrade_argv(&self, reference: Option<&str>) -> Vec<String> {
        match reference {
            Some(id) => argv(&[self.tool, "--install-extension", id, "--force"]),
            None if self.id == "vscode" => argv(&[self.tool, "--update-extensions"]),
            None => Vec::new(), // the forks have no documented update-all
        }
    }
}
