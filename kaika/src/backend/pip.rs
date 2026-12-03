//! Python packages someone installed with `pip` (not those Homebrew or the system put there).

use super::{Backend, Candidate, Pkg, out};
use crate::runner::{Runner, argv};

/// `pip3`.
pub struct Pip;

/// `pip3 list --not-required -v --format=json`: only what pip itself installed; dependencies are left out by pip.
fn parse_list(text: &str) -> Vec<Pkg> {
    let v: Vec<serde_json::Value> = serde_json::from_str(text).unwrap_or_default();
    v.iter()
        .filter(|p| p["installer"] == "pip")
        // What Apple ships with its Command Line Tools is part of macOS, not something a person installed.
        .filter(|p| {
            let at = p["location"].as_str().unwrap_or("");
            !at.starts_with("/Library/Developer/") && !at.starts_with("/System/")
        })
        .filter_map(|p| {
            let name = p["name"].as_str()?;
            (!["pip", "setuptools", "wheel"].contains(&name)).then(|| Pkg {
                name: name.into(),
                version: p["version"].as_str().unwrap_or("").into(),
                reference: name.into(),
            })
        })
        .collect()
}

impl Backend for Pip {
    fn id(&self) -> &'static str {
        "pip"
    }
    fn tool(&self) -> &'static str {
        "pip3"
    }
    fn installed(&self, r: &dyn Runner) -> Vec<Pkg> {
        parse_list(&out(
            r,
            &["pip3", "list", "--not-required", "-v", "--format=json"],
        ))
    }
    /// Never chosen for a bare name (uv is for that); `pip:name` works when asked for.
    fn search(&self, _: &dyn Runner, _: &str) -> Vec<Candidate> {
        Vec::new()
    }
    fn install_argv(&self, reference: &str) -> Vec<String> {
        argv(&["pip3", "install", "--break-system-packages", reference])
    }
    fn uninstall_argv(&self, reference: &str, _zap: bool) -> Vec<String> {
        argv(&[
            "pip3",
            "uninstall",
            "-y",
            "--break-system-packages",
            reference,
        ])
    }
    fn upgrade_argv(&self, reference: Option<&str>) -> Vec<String> {
        match reference {
            Some(r) => argv(&["pip3", "install", "-U", "--break-system-packages", r]),
            None => Vec::new(), // pip has no upgrade-all
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_pip_installed_is_listed() {
        let t = r#"[{"name":"mlx","version":"1","installer":"brew"},{"name":"rich","version":"2","installer":"pip"},{"name":"pip","version":"3","installer":"pip"},{"name":"six","version":"1","installer":"pip","location":"/Library/Developer/CommandLineTools/x"}]"#;
        assert_eq!(
            parse_list(t)
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["rich"]
        );
    }
}
