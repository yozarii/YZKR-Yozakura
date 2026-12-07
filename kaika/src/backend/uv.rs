//! uv tools (Python command-line tools).

use super::{Backend, Candidate, Pkg, out};
use crate::html;
use crate::net;
use crate::runner::{Runner, argv};

/// uv tools (Python command-line tools).
pub struct Uv;

/// `uv tool list`: `name v1.2.3` lines followed by `- executable` lines.
fn parse_list(text: &str) -> Vec<Pkg> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('-') && !l.trim().is_empty())
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let name = it.next()?;
            let ver = it.next().unwrap_or("").trim_start_matches('v');
            Some(Pkg {
                name: name.into(),
                version: ver.into(),
                reference: name.into(),
            })
        })
        .collect()
}

impl Backend for Uv {
    fn id(&self) -> &'static str {
        "uv"
    }
    fn tool(&self) -> &'static str {
        "uv"
    }
    fn installed(&self, r: &dyn Runner) -> Vec<Pkg> {
        parse_list(&out(r, &["uv", "tool", "list"]))
    }
    fn search(&self, r: &dyn Runner, query: &str) -> Vec<Candidate> {
        // PyPI's simple index answers 200 for a project that exists, 404 otherwise.
        let url = format!("https://pypi.org/simple/{}/", html::url_encode(query));
        if net::head_ok(r, &url, 10) {
            vec![Candidate {
                source: "uv".into(),
                name: query.into(),
                reference: query.into(),
                desc: "PyPI".into(),
            }]
        } else {
            vec![]
        }
    }
    fn describe(&self, r: &dyn Runner, reference: &str) -> String {
        let url = format!("https://pypi.org/pypi/{}/json", html::url_encode(reference));
        let body = net::fetch_with_timeout(r, &url, 10).unwrap_or_default();
        let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
        v["info"]["summary"].as_str().unwrap_or("").to_string()
    }
    fn install_argv(&self, reference: &str) -> Vec<String> {
        argv(&["uv", "tool", "install", reference])
    }
    fn uninstall_argv(&self, reference: &str, _zap: bool) -> Vec<String> {
        argv(&["uv", "tool", "uninstall", reference])
    }
    fn upgrade_argv(&self, reference: Option<&str>) -> Vec<String> {
        match reference {
            Some(n) => argv(&["uv", "tool", "upgrade", n]),
            None => argv(&["uv", "tool", "upgrade", "--all"]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_reads_the_pypi_summary() {
        use crate::runner::Fake;
        let cmd = format!(
            "curl -fsSL --proto-redir =https --max-time 10 -A {} https://pypi.org/pypi/black/json",
            net::USER_AGENT
        );
        let r = Fake::default().with(
            &cmd,
            r#"{"info":{"summary":"The uncompromising code formatter"}}"#,
        );
        assert_eq!(
            Uv.describe(&r, "black"),
            "The uncompromising code formatter"
        );
        assert_eq!(Uv.describe(&Fake::default(), "nope"), "");
    }

    #[test]
    fn list_ignores_executable_lines_and_strips_v() {
        let p = parse_list("ruff v0.5.0\n- ruff\nhttpie v3.2\n- http\n- https\n");
        assert_eq!(
            p.iter()
                .map(|x| (x.name.as_str(), x.version.as_str()))
                .collect::<Vec<_>>(),
            vec![("ruff", "0.5.0"), ("httpie", "3.2")]
        );
    }
}
