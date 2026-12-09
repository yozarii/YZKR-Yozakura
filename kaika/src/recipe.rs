//! Recipes: how to find the latest download of an app that has no package.
//!
//! A recipe names an app and one place its releases are announced: a GitHub project, a Sparkle appcast, a page whose
//! links include the download, or a fixed URL. [`latest`] reads that place and says which download is newest.
//! Curated recipes are embedded; user recipes in `~/.kaika/recipes` override them, and so do the ones kaika learns
//! when it finds an app online. A recipe is deterministic: it never involves a model.

use crate::asset::{file_name, glob_match, norm_version, pick_asset, pick_release_asset};
use crate::links::{Link, download_links, redirected_links};
use crate::net::fetch;
use crate::paths::{Dirs, write_atomic};
use crate::render;
use crate::runner::Runner;
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One vendor app. Every field but the name is optional: which of `github`, `appcast`, `page` or `url` is set says
/// where releases are found, and an absent `team_id` means trust on first use.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Recipe {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// The vendor's domain, recorded when the app was found online. Informational: nothing enforces it.
    pub domain: Option<String>,
    /// Expected signing Team ID. Absent means trust-on-first-use: shown, then recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_id: Option<String>,
    /// Bundle name inside the download, for example `Rectangle.app`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// GitHub `owner/repo` whose latest release carries the download.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<String>,
    /// Sparkle appcast feed URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appcast: Option<String>,
    /// An electron-updater `generic` feed folder (the `url` of `app-update.yml`), which holds `<channel>-mac.yml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub electron: Option<String>,
    /// The electron-updater channel, `latest` unless set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// A page whose links include the download.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// A fixed download URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Glob over asset names, for example `*.dmg`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

impl Recipe {
    /// Whether the only place releases are named is one fixed download link.
    pub fn is_fixed_url(&self) -> bool {
        self.url.is_some()
            && self.github.is_none()
            && self.appcast.is_none()
            && self.electron.is_none()
            && self.page.is_none()
    }
}

/// A download a recipe resolved to: the newest build of the app.
#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub version: String,
    pub sha256: Option<String>,
}

const EMBEDDED: &[&str] = &[
    include_str!("../recipes/rectangle.toml"),
    include_str!("../recipes/sine.toml"),
];

/// The curated recipes compiled into kaika.
pub(crate) fn embedded() -> Vec<Recipe> {
    EMBEDDED
        .iter()
        .filter_map(|t| toml::from_str(t).ok())
        .collect()
}

fn load_dir(dir: &Path) -> Vec<Recipe> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut files: Vec<_> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();
    files
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .filter_map(|t| toml::from_str(&t).ok())
        .collect()
}

/// User / learned recipes in `~/.kaika/recipes/` as `(path, recipe)` pairs, sorted by path.
pub fn learned_files(dirs: &Dirs) -> Vec<(PathBuf, Result<Recipe>)> {
    let dir = dirs.root.join("recipes");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return vec![];
    };
    let mut files: Vec<_> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let parsed = std::fs::read_to_string(&p)
                .with_context(|| format!("reading {}", p.display()))
                .and_then(|t| {
                    toml::from_str::<Recipe>(&t).with_context(|| format!("parsing {}", p.display()))
                });
            (p, parsed)
        })
        .collect()
}

/// Remove a learned/user recipe from `~/.kaika/recipes/` by name (case-insensitive). Returns the removed path if found.
pub fn remove_learned(dirs: &Dirs, name: &str) -> Result<Option<PathBuf>> {
    for (path, res) in learned_files(dirs) {
        let matches = res
            .as_ref()
            .is_ok_and(|r| r.name.eq_ignore_ascii_case(name))
            || path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(name));
        if matches {
            std::fs::remove_file(&path)?;
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// Embedded recipes, overridden by recipes in the user's config directory.
pub fn all(dirs: &Dirs) -> Vec<Recipe> {
    let mut v = embedded();
    for r in load_dir(&dirs.root.join("recipes")) {
        match v.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&r.name)) {
            Some(slot) => *slot = r,
            None => v.push(r),
        }
    }
    v
}

/// The recipe for a name (case-insensitive): the user's, else the embedded one.
pub fn find(dirs: &Dirs, name: &str) -> Option<Recipe> {
    all(dirs)
        .into_iter()
        .find(|r| r.name.eq_ignore_ascii_case(name))
}

/// Save a recipe kaika learned, as `~/.kaika/recipes/<name>.toml`.
pub fn save_learned(dirs: &Dirs, r: &Recipe) -> Result<()> {
    let dir = dirs.root.join("recipes");
    let stem: String = r
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    write_atomic(
        &dir.join(format!("{stem}.toml")),
        toml::to_string_pretty(r)?.as_bytes(),
    )?;
    Ok(())
}

/// One stable (non-channel) item from a Sparkle appcast feed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AppcastItem {
    pub url: Option<String>,
    pub short_version: Option<String>,
    pub version: Option<String>,
}

/// The value of `name` in an appcast item, written as an element or as an attribute.
fn tagged(item: &str, name: &str) -> Option<String> {
    let between = |open: &str, close: char| {
        let rest = &item[item.find(open)? + open.len()..];
        Some(rest[..rest.find(close)?].trim().to_string())
    };
    between(&format!("<{name}>"), '<').or_else(|| between(&format!("{name}=\""), '"'))
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let i = tag.find(&key)? + key.len();
    Some(tag[i..i + tag[i..].find('"')?].to_string())
}

/// Parse stable items from a Sparkle appcast XML feed, filtering out beta/nightly `sparkle:channel` items.
pub(crate) fn parse_appcast_items(xml: &str) -> Vec<AppcastItem> {
    if !xml.contains("<item") {
        // Fallback for bare `<enclosure ...>` snippets without `<item>` wrappers.
        return xml
            .split("<enclosure")
            .skip(1)
            .filter_map(|chunk| {
                let tag = chunk.split('>').next().unwrap_or("");
                let url = attr(tag, "url")?;
                Some(AppcastItem {
                    url: Some(url),
                    short_version: attr(tag, "sparkle:shortVersionString"),
                    version: attr(tag, "sparkle:version"),
                })
            })
            .collect();
    }
    xml.split("<item")
        .skip(1)
        .map(|chunk| chunk.split("</item>").next().unwrap_or(chunk))
        .filter(|item| !item.contains("sparkle:channel"))
        .map(|item| {
            let enclosure = item
                .split("<enclosure")
                .nth(1)
                .and_then(|c| c.split('>').next())
                .unwrap_or("");
            let url = attr(enclosure, "url");
            let short_version = tagged(item, "sparkle:shortVersionString");
            let version = tagged(item, "sparkle:version");
            AppcastItem {
                url,
                short_version,
                version,
            }
        })
        .collect()
}

/// The (url, version) pairs of a Sparkle appcast's stable enclosures.
pub(crate) fn parse_appcast(xml: &str) -> Vec<(String, String)> {
    parse_appcast_items(xml)
        .into_iter()
        .filter_map(|item| {
            let url = item.url?;
            let ver = item.short_version.or(item.version).unwrap_or_default();
            Some((url, ver))
        })
        .collect()
}

/// Work out the newest download for a recipe, from whichever source it names.
pub fn latest(r: &dyn Runner, rec: &Recipe) -> Result<Asset> {
    if let Some(repo) = &rec.github {
        return latest_on_github(r, rec, repo);
    }
    if let Some(feed) = &rec.appcast {
        return latest_in_appcast(r, rec, feed);
    }
    if let Some(base) = &rec.electron {
        return latest_in_electron_feed(r, rec, base);
    }
    if let Some(page) = &rec.page {
        return latest_on_page(r, rec, page);
    }
    if let Some(url) = &rec.url {
        return Ok(Asset {
            name: file_name(url),
            url: url.clone(),
            version: String::new(),
            sha256: rec.sha256.clone(),
        });
    }
    bail!(
        "recipe '{}' has no github, appcast, page or url source",
        rec.name
    )
}

/// The latest GitHub release's best macOS asset, with the checksum GitHub publishes for it.
fn latest_on_github(r: &dyn Runner, rec: &Recipe, repo: &str) -> Result<Asset> {
    let base =
        std::env::var("KAIKA_GITHUB_API").unwrap_or_else(|_| "https://api.github.com".into());
    let body = fetch(r, &format!("{base}/repos/{repo}/releases/latest"))?;
    let v: serde_json::Value =
        serde_json::from_str(&body).context("GitHub release response was not JSON")?;
    let tag = v["tag_name"].as_str().unwrap_or("").to_string();
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let names: Vec<String> = assets
        .iter()
        .map(|a| a["name"].as_str().unwrap_or("").to_string())
        .collect();
    let i = pick_release_asset(&names, rec.asset_pattern.as_deref()).ok_or_else(|| {
        anyhow!(
            "{repo} release {tag} has no macOS download matching {:?}",
            rec.asset_pattern
        )
    })?;
    let url = assets[i]["browser_download_url"]
        .as_str()
        .ok_or_else(|| anyhow!("asset has no download URL"))?
        .to_string();
    let sha = assets[i]["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(String::from);
    Ok(Asset {
        name: names[i].clone(),
        url,
        version: norm_version(&tag),
        sha256: sha.or(rec.sha256.clone()),
    })
}

/// The newest build an electron-updater `generic` feed announces: `<channel>-arm64-mac.yml` on Apple silicon, else
/// `<channel>-mac.yml`, whose `version` and `url` entries name the download.
fn latest_in_electron_feed(r: &dyn Runner, rec: &Recipe, base: &str) -> Result<Asset> {
    let base = base.trim_end_matches('/');
    let channel = rec.channel.as_deref().unwrap_or("latest");
    let arm = cfg!(target_arch = "aarch64").then(|| format!("{channel}-arm64-mac.yml"));
    let yml = arm
        .into_iter()
        .chain([format!("{channel}-mac.yml")])
        .find_map(|f| {
            fetch(r, &format!("{base}/{f}"))
                .ok()
                .filter(|t| t.contains("version:"))
        })
        .ok_or_else(|| anyhow!("feed {base} announces no macOS build"))?;
    parse_electron_feed(&yml, base, rec.asset_pattern.as_deref())
        .ok_or_else(|| anyhow!("feed {base} lists no macOS download"))
}

/// The version and download of an electron-updater `latest-mac.yml`. A relative file name is read against `base`.
pub(crate) fn parse_electron_feed(yml: &str, base: &str, pattern: Option<&str>) -> Option<Asset> {
    let field = |key: &str, line: &str| {
        line.trim_start()
            .trim_start_matches("- ")
            .strip_prefix(key)?
            .strip_prefix(':')
            .map(|v| v.trim().trim_matches(['\'', '"']).to_string())
            .filter(|v| !v.is_empty())
    };
    let version = yml.lines().find_map(|l| field("version", l))?;
    let urls: Vec<String> = yml.lines().filter_map(|l| field("url", l)).collect();
    let names: Vec<String> = urls.iter().map(|u| file_name(u)).collect();
    let i = pick_asset(&names, pattern)?;
    let url = if urls[i].contains("://") {
        urls[i].clone()
    } else {
        format!("{}/{}", base.trim_end_matches('/'), urls[i])
    };
    Some(Asset {
        name: names[i].clone(),
        url,
        version: norm_version(&version),
        sha256: None,
    })
}

fn latest_in_appcast(r: &dyn Runner, rec: &Recipe, feed: &str) -> Result<Asset> {
    let items = parse_appcast(&fetch(r, feed)?);
    let names: Vec<String> = items.iter().map(|(u, _)| file_name(u)).collect();
    let i = pick_asset(&names, rec.asset_pattern.as_deref())
        .ok_or_else(|| anyhow!("appcast {feed} lists no macOS download"))?;
    Ok(Asset {
        name: names[i].clone(),
        url: items[i].0.clone(),
        version: norm_version(&items[i].1),
        sha256: rec.sha256.clone(),
    })
}

/// The best matching link on the recipe's page: its plain links, then buttons that only reach the file through a
/// redirect (`/download?platform=osx`), then the page as a browser shows it once its scripts ran (see `render`).
/// The links are screened exactly as in discovery: HTTPS only, no unresolved templates, nothing that says it is for
/// another system, the newest release of each product.
fn latest_on_page(r: &dyn Runner, rec: &Recipe, page: &str) -> Result<Asset> {
    let pattern = rec.asset_pattern.as_deref();
    let best = |links: Vec<Link>| {
        links
            .into_iter()
            .find(|l| pattern.is_none_or(|p| glob_match(p, &file_name(&l.1))))
            .map(|l| l.1)
    };
    let html = fetch(r, page)?;
    let url = best(download_links(&html, page))
        .or_else(|| best(redirected_links(r, &html, page)))
        .or_else(|| render::page(r, page).and_then(|shown| best(download_links(&shown, page))))
        .ok_or_else(|| anyhow!("no download link found on {page}"))?;
    Ok(Asset {
        name: file_name(&url),
        url,
        version: String::new(),
        sha256: rec.sha256.clone(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_electron_feed_names_its_version_and_download() {
        let yml = "version: 2.39.0\nfiles:\n  - url: https://h.example/2.39.0-1/darwin-arm/App.zip\n    sha512: x\n    size: 1\npath: App.zip\n";
        let a = parse_electron_feed(yml, "https://feed.example/m/", None).unwrap();
        assert_eq!(a.version, "2.39.0");
        assert_eq!(a.url, "https://h.example/2.39.0-1/darwin-arm/App.zip");
        let rel = "version: 1.0.0\nfiles:\n  - url: App-1.0.0-arm64.dmg\n";
        let a = parse_electron_feed(rel, "https://feed.example/m/", None).unwrap();
        assert_eq!(a.url, "https://feed.example/m/App-1.0.0-arm64.dmg");
    }

    #[test]
    fn only_a_recipe_with_nothing_but_a_link_is_a_fixed_url() {
        let fixed = Recipe {
            url: Some("https://x/y.dmg".into()),
            ..Default::default()
        };
        assert!(fixed.is_fixed_url());
        let fed = Recipe {
            github: Some("o/r".into()),
            ..fixed
        };
        assert!(!fed.is_fixed_url());
    }

    use super::*;
    use crate::net::USER_AGENT;
    use crate::runner::Fake;

    #[test]
    fn appcast_reads_enclosures_and_skips_channel_items() {
        let xml = r#"<item><sparkle:channel>beta</sparkle:channel><enclosure url="https://x.com/A-3-beta.zip" sparkle:shortVersionString="3.0b1"/></item>
                     <item><enclosure url="https://x.com/A-2.zip" sparkle:shortVersionString="2.0" length="1"/></item>
                     <item><enclosure url="https://x.com/A-1.zip" sparkle:version="1" /></item>"#;
        assert_eq!(
            parse_appcast(xml),
            vec![
                ("https://x.com/A-2.zip".into(), "2.0".into()),
                ("https://x.com/A-1.zip".into(), "1".into())
            ]
        );
    }

    #[test]
    fn user_recipes_override_embedded_ones() {
        let t = tempfile::tempdir().unwrap();
        let d = Dirs::from_lookup(|k| {
            (k == "KAIKA_HOME")
                .then(|| t.path().display().to_string())
                .or(Some("/h".into()))
        });
        let mine = Recipe {
            name: "rectangle".into(),
            url: Some("https://x/y.dmg".into()),
            ..Default::default()
        };
        save_learned(&d, &mine).unwrap();
        assert_eq!(
            find(&d, "Rectangle").unwrap().url.as_deref(),
            Some("https://x/y.dmg")
        );
    }

    #[test]
    fn embedded_recipes_parse() {
        assert!(!embedded().is_empty());
    }

    fn fetch_cmd(url: &str) -> String {
        format!("curl -fsSL --proto-redir =https --max-time 30 -A {USER_AGENT} {url}")
    }

    #[test]
    fn a_page_recipe_screens_links_as_discovery_does_when_it_looks_for_the_next_version() {
        // Raw markup holds a script placeholder, a plain-http link and a Windows-only link ahead of the real one.
        let page = r#"<a href="https://x.example/Tool_${version}_mac.dmg">t</a>
            <a href="http://x.example/Tool-9.dmg">plain http</a>
            <a href="https://x.example/Tool-8.zip">Download for Windows</a>
            <a href="https://x.example/Tool-1.2.dmg">Download</a>"#;
        let r = Fake::default().with(&fetch_cmd("https://x.example/dl"), page);
        let rec = Recipe {
            name: "tool".into(),
            page: Some("https://x.example/dl".into()),
            asset_pattern: Some("Tool*".into()),
            ..Default::default()
        };
        assert_eq!(
            latest(&r, &rec).unwrap().url,
            "https://x.example/Tool-1.2.dmg"
        );
    }
}
