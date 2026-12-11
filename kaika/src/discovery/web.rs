//! Open-web researcher: grounded search via the Gemini decider when Wikidata and GitHub miss.
//!
//! Candidate URLs returned by search are untrusted: every URL must be HTTPS, every host and title passes
//! through [`crate::decision::decide`] (which drops download farms and prompt-injection text), and the chosen
//! site still goes through [`super::site::from_site`] to find a real macOS download asset.

use super::{Discovered, ignored, site};
use crate::decision::{self, Cand, Decider, Outcome, Pick, Task};
use crate::html;
use crate::net::ensure_https;
use crate::runner::Runner;

const MAX_SITES: usize = 6;

struct Site {
    host: String,
    url: String,
    title: String,
}

fn candidates(d: &dyn Decider, query: &str, hint: &str) -> Result<Vec<Site>, String> {
    let raw = d.search_sites(query, hint)?;
    let mut seen: Vec<String> = vec![];
    let mut out = vec![];
    for (url, title) in raw {
        if ensure_https(&url).is_err() {
            continue;
        }
        let host = html::host(&url);
        if host.is_empty() || seen.contains(&host) {
            continue;
        }
        seen.push(host.clone());
        out.push(Site { host, url, title });
        if out.len() >= MAX_SITES {
            break;
        }
    }
    Ok(out)
}

fn choose_site(d: &dyn Decider, query: &str, sites: &[Site]) -> (Outcome<Pick>, Vec<String>) {
    let cands: Vec<Cand> = sites
        .iter()
        .map(|s| {
            Cand::new(
                s.host.clone(),
                format!("{}: {} ({})", s.host, s.title, s.url),
            )
        })
        .collect();
    let alone = cands.len() == 1;
    let j = decision::decide(d, Task::Site, query, cands);
    let outcome = match j.outcome {
        Outcome::Picked(p) if alone => Outcome::Picked(Pick {
            id: p.id,
            how: format!("the only web search match for \"{query}\""),
        }),
        o => o,
    };
    (outcome, j.dropped)
}

/// Official website or repository found via grounded web search, and its download.
pub(super) fn discover(
    r: &dyn Runner,
    d: &dyn Decider,
    query: &str,
    hint: &str,
) -> Outcome<Discovered> {
    let sites = match candidates(d, query, hint) {
        Ok(s) if !s.is_empty() => s,
        Ok(_) => {
            return Outcome::Unsure(format!("web search found no official site for \"{query}\""));
        }
        Err(why) => return Outcome::Unsure(format!("web search unavailable ({why})")),
    };
    let (chosen, dropped_sites) = choose_site(d, query, &sites);
    let site = match chosen {
        Outcome::Picked(p) => p,
        Outcome::Unsure(why) => {
            return Outcome::Unsure(format!("could not tell which web site is official: {why}"));
        }
    };
    let Some(url) = sites.iter().find(|s| s.host == site.id).map(|s| &s.url) else {
        return Outcome::Unsure("the chooser named a site that was not offered".into());
    };
    site::from_site(
        r,
        d,
        query,
        url,
        "web search",
        &format!("{}{}", site.how, ignored(&dropped_sites)),
    )
}
