//! The two browser stores. Mozilla's has an API that names each file and its SHA-256. The Chrome Web Store has none,
//! so only its search page's links are read, and Chrome itself does the downloading.

use crate::html;
use crate::net::USER_AGENT;
use crate::plugin::Extension;
use crate::runner::{Runner, argv};
use anyhow::{Context, Result, bail};
use serde_json::Value;

const AMO: &str = "https://addons.mozilla.org/api/v5/addons";

/// A Firefox add-on and the file Mozilla serves for it.
#[derive(Debug, Clone)]
pub struct Addon {
    pub listing: Extension,
    pub version: String,
    pub url: String,
    /// Hex digest of the file.
    pub sha256: String,
}

fn fetch(r: &dyn Runner, url: &str) -> Result<String> {
    let o = r.run(&argv(&[
        "curl",
        "-fsSL",
        "--proto-redir",
        "=https",
        "--max-time",
        "30",
        "-A",
        USER_AGENT,
        url,
    ]))?;
    if !o.ok() {
        bail!("could not read {url}: curl exit {}", o.code);
    }
    Ok(o.stdout)
}

/// The English text of a field that is either a string or one per language.
fn text(v: &Value) -> Option<&str> {
    v.as_str().or_else(|| {
        v["en-US"]
            .as_str()
            .or_else(|| v.as_object()?.values().find_map(Value::as_str))
    })
}

fn addon(v: &Value) -> Option<Addon> {
    let file = &v["current_version"]["file"];
    let guid = v["guid"].as_str()?;
    // The id becomes a file name.
    if guid.is_empty() || guid.contains('/') || guid.starts_with('.') {
        return None;
    }
    Some(Addon {
        listing: Extension {
            id: guid.into(),
            title: text(&v["name"])?.into(),
            downloads: v["average_daily_users"].as_u64().unwrap_or(0),
            verified: v["promoted"]
                .as_array()
                .into_iter()
                .flatten()
                .chain([&v["promoted"]])
                .any(|p| p["category"] == "recommended" || p["category"] == "line"),
        },
        version: v["current_version"]["version"].as_str()?.into(),
        url: file["url"].as_str()?.into(),
        sha256: file["hash"].as_str()?.strip_prefix("sha256:")?.into(),
    })
}

/// Extensions Mozilla's store offers for the words.
pub fn mozilla_search(r: &dyn Runner, product: &str) -> Result<Vec<Addon>> {
    let body = fetch(
        r,
        &format!(
            "{AMO}/search/?app=firefox&type=extension&page_size=8&q={}",
            html::url_encode(product)
        ),
    )?;
    let v: Value =
        serde_json::from_str(&body).context("Mozilla's store gave no readable answer")?;
    Ok(v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(addon)
        .collect())
}

/// The one add-on a store address or id names.
pub fn mozilla_get(r: &dyn Runner, slug: &str) -> Result<Addon> {
    let body = fetch(r, &format!("{AMO}/addon/{}/", html::url_encode(slug)))?;
    let v: Value =
        serde_json::from_str(&body).context("Mozilla's store gave no readable answer")?;
    addon(&v).with_context(|| format!("Mozilla's store has no installable add-on '{slug}'"))
}

/// Chromium extension ids: 32 letters from a to p.
pub fn is_chrome_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// `(name as in the address, id)` of every extension a Web Store page links to, in its order.
fn links(page: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = vec![];
    for part in page.split("detail/").skip(1) {
        let mut it = part.splitn(2, '/');
        let (Some(slug), Some(rest)) = (it.next(), it.next()) else {
            continue;
        };
        let id: String = rest.chars().take(32).collect();
        let named = !slug.is_empty()
            && slug
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_%".contains(c));
        if named && is_chrome_id(&id) && !v.iter().any(|(_, i)| *i == id) {
            v.push((slug.into(), id));
        }
    }
    v
}

/// What the Web Store's search shows for the words. It gives no download counts and marks no publisher.
pub fn chrome_search(r: &dyn Runner, product: &str) -> Result<Vec<Extension>> {
    let page = fetch(
        r,
        &format!(
            "https://chromewebstore.google.com/search/{}",
            html::url_encode(product)
        ),
    )?;
    Ok(links(&page)
        .into_iter()
        .take(8)
        .map(|(slug, id)| Extension {
            id,
            title: slug.replace('-', " "),
            downloads: 0,
            verified: false,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_links_give_names_and_ids_once() {
        let id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
        let page =
            format!("x ./detail/dark-reader/{id}\" y detail/dark-reader/{id} detail/bad/zzz");
        assert_eq!(links(&page), [("dark-reader".to_string(), id.to_string())]);
    }
}
