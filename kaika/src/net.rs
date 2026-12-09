//! Talking to the network: the connectivity probe, the HTTPS-only rule, and the one place kaika fetches text from the
//! web. Every fetch and download is `curl`, over HTTPS, with one User-Agent.
//!
//! The probe is asked before anything slow starts, so an offline run fails in about two seconds instead of after a
//! model has loaded or a solver has run.

use crate::runner::{Runner, argv};
use anyhow::{Result, bail};
use std::path::Path;

/// What the connectivity check connects to first.
pub const PROBE: &str = "https://www.wikidata.org/";
/// Fallback probe so a Wikidata outage never falsely blocks brew/npm/uv/mas commands.
pub const PROBE_FALLBACK: &str = "https://api.github.com/";

fn probe_one(r: &dyn Runner, url: &str) -> bool {
    r.run(&argv(&[
        "curl",
        "-s",
        "-o",
        "/dev/null",
        "-I",
        "--connect-timeout",
        "2",
        "--max-time",
        "3",
        url,
    ]))
    .map(|o| o.ok())
    .unwrap_or(false)
}

/// `KAIKA_OFFLINE=1` forces offline; `check_enabled = false` or `KAIKA_OFFLINE_CHECK=off` skips the probe.
pub fn online_with_check(r: &dyn Runner, check_enabled: bool) -> bool {
    if std::env::var("KAIKA_OFFLINE").as_deref() == Ok("1") {
        return false;
    }
    if !check_enabled || std::env::var("KAIKA_OFFLINE_CHECK").as_deref() == Ok("off") {
        return true;
    }
    probe_one(r, PROBE) || probe_one(r, PROBE_FALLBACK)
}

/// `KAIKA_OFFLINE=1` forces offline; `KAIKA_OFFLINE_CHECK=off` skips the check.
pub fn online(r: &dyn Runner) -> bool {
    online_with_check(r, true)
}

/// How kaika identifies itself to every site it reads.
pub const USER_AGENT: &str = "kaika/0.1 (package manager)";

/// Test hook: lets `file://` fixtures stand in for HTTPS so tests never touch the network.
pub fn test_mode() -> bool {
    std::env::var("KAIKA_TEST_MODE").as_deref() == Ok("1")
}

/// Refuse anything that is not an `https://` URL (or, in test mode, a `file://` fixture).
pub fn ensure_https(url: &str) -> Result<()> {
    if url.starts_with("https://") || (test_mode() && url.starts_with("file://")) {
        Ok(())
    } else {
        bail!("refusing non-HTTPS URL: {url}")
    }
}

/// Read a page or feed over HTTPS with a custom timeout.
pub fn fetch_with_timeout(r: &dyn Runner, url: &str, max_secs: u32) -> Result<String> {
    ensure_https(url)?;
    let timeout = max_secs.to_string();
    let o = r.run(&argv(&[
        "curl",
        "-fsSL",
        "--proto-redir",
        "=https",
        "--max-time",
        &timeout,
        "-A",
        USER_AGENT,
        url,
    ]))?;
    if !o.ok() {
        bail!("could not fetch {url}: {}", o.stderr.trim());
    }
    Ok(o.stdout)
}

/// Read a page or feed over HTTPS: the one place kaika fetches text from the web.
pub fn fetch(r: &dyn Runner, url: &str) -> Result<String> {
    fetch_with_timeout(r, url, 30)
}

/// Check whether an HTTPS URL responds with 2xx/3xx via HEAD.
pub fn head_ok(r: &dyn Runner, url: &str, max_secs: u32) -> bool {
    if ensure_https(url).is_err() {
        return false;
    }
    let timeout = max_secs.to_string();
    r.run(&argv(&[
        "curl",
        "-sfI",
        "--proto-redir",
        "=https",
        "--max-time",
        &timeout,
        "-A",
        USER_AGENT,
        url,
    ]))
    .map(|o| o.ok())
    .unwrap_or(false)
}

/// Download a file over HTTPS to `dest`, optionally showing a progress bar on a terminal.
pub fn download_to(
    r: &dyn Runner,
    url: &str,
    dest: &Path,
    max_secs: u32,
    progress: bool,
) -> Result<()> {
    ensure_https(url)?;
    let file = dest.to_string_lossy().into_owned();
    let timeout = max_secs.to_string();
    let mut cmd = argv(&[
        "curl",
        "-fSL",
        "--proto-redir",
        "=https",
        "--max-time",
        &timeout,
        "-A",
        USER_AGENT,
        "-o",
        &file,
        url,
    ]);
    if progress {
        cmd.insert(1, "--progress-bar".into());
        let code = r.run_live(&cmd)?;
        if code != 0 {
            bail!("download failed (curl exit {code})");
        }
    } else {
        let o = r.run(&cmd)?;
        if !o.ok() {
            bail!("download failed: {}", o.stderr.trim());
        }
    }
    Ok(())
}

/// POST a JSON payload over HTTPS with extra headers.
pub fn post_json(
    r: &dyn Runner,
    url: &str,
    headers: &[&str],
    body: &str,
    max_secs: u32,
) -> Result<String> {
    ensure_https(url)?;
    let timeout = max_secs.to_string();
    let mut cmd = argv(&[
        "curl",
        "-fsS",
        "--proto-redir",
        "=https",
        "--max-time",
        &timeout,
        "-A",
        USER_AGENT,
    ]);
    for h in headers {
        cmd.push("-H".into());
        cmd.push((*h).into());
    }
    cmd.extend(argv(&["-d", body, url]));
    let o = r.run(&cmd)?;
    if !o.ok() {
        bail!("could not post to {url}: {}", o.stderr.trim());
    }
    Ok(o.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::Fake;

    const CMD: &str =
        "curl -s -o /dev/null -I --connect-timeout 2 --max-time 3 https://www.wikidata.org/";

    #[test]
    fn online_when_the_probe_answers() {
        assert!(online(&Fake::default().with(CMD, "")));
    }

    #[test]
    fn offline_when_it_does_not() {
        assert!(!online(&Fake::default().failing(CMD)));
        assert!(
            !online(&Fake::default()),
            "a missing curl or a refused connection reads as offline"
        );
    }

    #[test]
    fn https_only_outside_test_mode() {
        assert!(ensure_https("https://x.com/a.dmg").is_ok());
        assert!(ensure_https("http://x.com/a.dmg").is_err());
        assert!(ensure_https("ftp://x.com/a.dmg").is_err());
        // file:// is refused unless KAIKA_TEST_MODE=1, which unit tests do not set.
        assert!(ensure_https("file:///tmp/a.zip").is_err());
    }
}
