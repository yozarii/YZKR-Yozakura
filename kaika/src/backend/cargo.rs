//! Programs installed with `cargo install`.

use super::{Backend, Candidate, Pkg, out};
use crate::runner::{Runner, argv};

/// `cargo`.
pub struct Cargo;

/// `cargo install --list`: `name v1.2.3:` (or `name v1.2.3 (path):`) lines, each followed by indented programs.
fn parse_list(text: &str) -> Vec<Pkg> {
    text.lines()
        .filter(|l| !l.starts_with(char::is_whitespace) && l.ends_with(':'))
        .filter_map(|l| {
            let mut it = l.trim_end_matches(':').split_whitespace();
            let name = it.next()?;
            let version = it.next()?.trim_start_matches('v');
            Some(Pkg {
                name: name.into(),
                version: version.into(),
                reference: name.into(),
            })
        })
        .collect()
}

impl Backend for Cargo {
    fn id(&self) -> &'static str {
        "cargo"
    }
    fn tool(&self) -> &'static str {
        "cargo"
    }
    fn installed(&self, r: &dyn Runner) -> Vec<Pkg> {
        parse_list(&out(r, &["cargo", "install", "--list"]))
    }
    /// Only manages what is there; installing by name stays with the curated sources.
    fn search(&self, _: &dyn Runner, _: &str) -> Vec<Candidate> {
        Vec::new()
    }
    fn install_argv(&self, reference: &str) -> Vec<String> {
        argv(&["cargo", "install", reference])
    }
    fn uninstall_argv(&self, reference: &str, _zap: bool) -> Vec<String> {
        argv(&["cargo", "uninstall", reference])
    }
    fn upgrade_argv(&self, reference: Option<&str>) -> Vec<String> {
        match reference {
            Some(r) => argv(&["cargo", "install", r]),
            None => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_crates_are_read_from_the_list() {
        let p = parse_list("ripgrep v14.1.0:\n    rg\nkaika v0.1.0 (/x/kaika):\n    kaika\n");
        assert_eq!(p.len(), 2);
        assert_eq!(
            (p[0].name.as_str(), p[0].version.as_str()),
            ("ripgrep", "14.1.0")
        );
    }
}
