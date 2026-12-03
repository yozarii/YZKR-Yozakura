//! Extensions of VS Code and its forks, through the editor's own command line.

use super::{Backend, Candidate, Pkg, out};
use crate::runner::{Runner, argv};

/// One editor: the source id, and the command that manages its extensions.
pub struct Editor {
    pub id: &'static str,
    pub tool: &'static str,
}

/// The editors kaika knows.
pub const EDITORS: [Editor; 3] = [
    Editor {
        id: "vscode",
        tool: "code",
    },
    Editor {
        id: "cursor",
        tool: "cursor",
    },
    Editor {
        id: "windsurf",
        tool: "windsurf",
    },
];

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
