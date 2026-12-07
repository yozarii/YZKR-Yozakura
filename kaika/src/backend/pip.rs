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

/// Parse `pip X.Y...` major.minor from `pip3 --version`.
fn parse_pip_version(text: &str) -> Option<(u32, u32)> {
    let ver = text.split_whitespace().nth(1)?;
    let mut parts = ver.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

/// Whether `pip3` supports `--break-system-packages` (added in pip 23.0.1).
/// Defaults to `true` when `pip3 --version` cannot be parsed (e.g. modern pip or stubs).
pub fn supports_break_system_packages(r: &dyn Runner) -> bool {
    let text = out(r, &["pip3", "--version"]);
    match parse_pip_version(&text) {
        Some((major, _)) => major >= 23,
        None => true,
    }
}

/// Strip `--break-system-packages` when talking to an older `pip3` (< 23).
pub fn adapt_argv(r: &dyn Runner, mut argv: Vec<String>) -> Vec<String> {
    if argv.first().map(String::as_str) == Some("pip3") && !supports_break_system_packages(r) {
        argv.retain(|a| a != "--break-system-packages");
    }
    argv
}

/// `pip3 list --outdated --format=json`: packages with a newer version available.
fn parse_outdated(text: &str) -> Vec<Pkg> {
    let v: Vec<serde_json::Value> = serde_json::from_str(text).unwrap_or_default();
    v.iter()
        .filter_map(|p| {
            let name = p["name"].as_str()?;
            let latest = p["latest_version"].as_str()?;
            (!["pip", "setuptools", "wheel"].contains(&name) && !latest.is_empty()).then(|| Pkg {
                name: name.into(),
                version: latest.into(),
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
    fn reports_outdated(&self) -> bool {
        true
    }
    fn outdated(&self, r: &dyn Runner) -> Vec<Pkg> {
        let installed: std::collections::HashSet<String> = self
            .installed(r)
            .into_iter()
            .map(|p| p.name.to_lowercase())
            .collect();
        if installed.is_empty() {
            return vec![];
        }
        parse_outdated(&out(r, &["pip3", "list", "--outdated", "--format=json"]))
            .into_iter()
            .filter(|p| installed.contains(&p.name.to_lowercase()))
            .collect()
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

    #[test]
    fn outdated_reads_latest_version_and_filters_bootstrap_packages() {
        let t = r#"[{"name":"rich","version":"13.0","latest_version":"13.7"},{"name":"pip","version":"24.0","latest_version":"24.1"}]"#;
        let p = parse_outdated(t);
        assert_eq!(p.len(), 1);
        assert_eq!(
            (p[0].name.as_str(), p[0].version.as_str()),
            ("rich", "13.7")
        );
    }

    #[test]
    fn older_pip_strips_break_system_packages() {
        use crate::runner::Fake;
        let old = Fake::default().with("pip3 --version", "pip 21.2.4 from /usr/lib (python 3.9)\n");
        assert!(!supports_break_system_packages(&old));
        assert_eq!(
            adapt_argv(&old, Pip.install_argv("rich")),
            ["pip3", "install", "rich"]
        );
        let modern = Fake::default().with(
            "pip3 --version",
            "pip 24.3.1 from /opt/homebrew (python 3.13)\n",
        );
        assert!(supports_break_system_packages(&modern));
        assert_eq!(
            adapt_argv(&modern, Pip.install_argv("rich")),
            ["pip3", "install", "--break-system-packages", "rich"]
        );
    }
}
