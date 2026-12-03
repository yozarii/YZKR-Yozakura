//! Plugin-style queries (`prettier vscode ext`, `sine mod mgr`): split into product, host and kind with word lists,
//! then look the product up in the host's registry. No model is needed unless several results fit.

use crate::runner::{Runner, argv};
use crate::select::norm;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

/// What sort of thing is asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Extension,
    ModManager,
    Mcp,
    Skill,
}

/// The program the thing plugs into.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Host {
    VsCode,
    Cursor,
    Windsurf,
    Chrome,
    Firefox,
    Zen,
    Claude,
    Browser,
}

impl Host {
    /// The editor backend's id, for hosts that are editors.
    pub fn editor(self) -> Option<&'static str> {
        match self {
            Host::VsCode => Some("vscode"),
            Host::Cursor => Some("cursor"),
            Host::Windsurf => Some("windsurf"),
            _ => None,
        }
    }
}

/// A query split into its parts.
#[derive(Debug, PartialEq)]
pub struct Query {
    pub product: String,
    pub host: Option<Host>,
    pub kind: Kind,
}

const HOSTS: &[(&[&str], Host)] = &[
    (&["vs", "code"], Host::VsCode),
    (&["claude", "code"], Host::Claude),
    (&["vscode"], Host::VsCode),
    (&["cursor"], Host::Cursor),
    (&["windsurf"], Host::Windsurf),
    (&["chrome"], Host::Chrome),
    (&["firefox"], Host::Firefox),
    (&["zen"], Host::Zen),
    (&["claude"], Host::Claude),
    (&["browser"], Host::Browser),
];

const KINDS: &[(&[&str], Kind)] = &[
    (&["mod", "manager"], Kind::ModManager),
    (&["mod", "mgr"], Kind::ModManager),
    (&["mcp", "server"], Kind::Mcp),
    (&["mcp"], Kind::Mcp),
    (&["skill"], Kind::Skill),
    (&["extension"], Kind::Extension),
    (&["extensions"], Kind::Extension),
    (&["ext"], Kind::Extension),
    (&["addon"], Kind::Extension),
    (&["plugin"], Kind::Extension),
    (&["theme"], Kind::Extension),
    (&["mod"], Kind::ModManager),
];

/// Take the first of `table`'s phrases found among `words` out of them.
fn take<T: Copy>(words: &mut Vec<String>, table: &[(&[&str], T)]) -> Option<T> {
    for (phrase, value) in table {
        let found = words
            .windows(phrase.len())
            .position(|w| w.iter().zip(*phrase).all(|(a, b)| a == b));
        if let Some(i) = found {
            words.drain(i..i + phrase.len());
            return Some(*value);
        }
    }
    None
}

/// A query only when the words say what kind of thing is wanted; anything else is an ordinary name.
pub fn parse(text: &str) -> Option<Query> {
    let mut words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    if words.len() < 2 {
        return None;
    }
    let kind = take(&mut words, KINDS)?;
    let host = take(&mut words, HOSTS);
    if words.is_empty() {
        return None;
    }
    Some(Query {
        product: words.join(" "),
        host,
        kind,
    })
}

/// Unquoted words that are really one query (`install sine mod mgr`). Only words that are never package names count.
pub fn joined(names: &[String]) -> Option<String> {
    const TELLING: [&str; 6] = ["ext", "extension", "extensions", "plugin", "mgr", "manager"];
    let plain = names.iter().all(|n| !n.contains([':', '/']));
    let telling = names
        .iter()
        .any(|n| TELLING.contains(&n.to_lowercase().as_str()));
    let text = names.join(" ");
    (names.len() > 1 && plain && telling && parse(&text).is_some()).then_some(text)
}

/// An extension a registry offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Extension {
    /// `publisher.name`, as the editor's command line takes it.
    pub id: String,
    pub title: String,
    pub downloads: u64,
    pub verified: bool,
}

impl Extension {
    /// One line a person or the decider can judge it by.
    pub fn describe(&self) -> String {
        format!(
            "{} \"{}\", {} downloads, publisher {}",
            self.id,
            self.title,
            self.downloads,
            if self.verified {
                "verified"
            } else {
                "not verified"
            }
        )
    }

    /// Is this the thing named, rather than something that mentions it?
    fn is_named(&self, product: &str) -> bool {
        let p = norm(product);
        let name = self.id.split_once('.').map_or("", |x| x.1);
        let headline = self.title.split([':', '-', '(', '|']).next().unwrap_or("");
        [self.id.as_str(), name, &self.title, headline]
            .iter()
            .any(|s| norm(s) == p)
    }
}

/// The extension that is plainly meant: the only one of that name, or a verified one downloaded ten times more than any
/// other of that name.
pub fn obvious<'a>(product: &str, found: &'a [Extension]) -> Option<&'a Extension> {
    let mut named: Vec<&Extension> = found.iter().filter(|e| e.is_named(product)).collect();
    named.sort_by_key(|e| std::cmp::Reverse(e.downloads));
    match named.as_slice() {
        [only] => Some(only),
        [first, second, ..]
            if first.verified && first.downloads >= second.downloads.saturating_mul(10) =>
        {
            Some(first)
        }
        _ => None,
    }
}

const MARKETPLACE: &str =
    "https://marketplace.visualstudio.com/_apis/public/gallery/extensionquery";
const OPEN_VSX: &str = "https://open-vsx.org/api/-/search";

/// Search the registry the editor installs from: Microsoft's Marketplace for VS Code, Open VSX for the forks.
pub fn search(r: &dyn Runner, editor: &str, product: &str) -> Result<Vec<Extension>> {
    let mut cmd = argv(&[
        "curl",
        "-fsS",
        "--proto-redir",
        "=https",
        "--max-time",
        "30",
    ]);
    if editor == "vscode" {
        let body = json!({"filters": [{"criteria": [
            {"filterType": 8, "value": "Microsoft.VisualStudio.Code"},
            {"filterType": 10, "value": product},
        ], "pageSize": 8}], "flags": 914});
        cmd.extend(argv(&[
            "-H",
            "Accept: application/json;api-version=3.0-preview.1",
            "-H",
            "Content-Type: application/json",
            "-d",
            &body.to_string(),
            MARKETPLACE,
        ]));
    } else {
        cmd.push(format!(
            "{OPEN_VSX}?size=8&query={}",
            crate::html::url_encode(product)
        ));
    }
    let o = r.run(&cmd)?;
    if !o.ok() {
        bail!(
            "could not search the extension registry: {}",
            o.stderr.trim()
        );
    }
    let v: Value =
        serde_json::from_str(&o.stdout).context("the extension registry did not answer in JSON")?;
    Ok(if editor == "vscode" {
        parse_marketplace(&v)
    } else {
        parse_open_vsx(&v)
    })
}

/// An id is handed to the editor as an argument, so only `publisher.name` in the registry's own alphabet is accepted.
fn id_of(publisher: &str, name: &str) -> Option<String> {
    let ok = |s: &str| {
        !s.is_empty()
            && !s.starts_with('-')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    };
    (ok(publisher) && ok(name)).then(|| format!("{publisher}.{name}"))
}

fn parse_marketplace(v: &Value) -> Vec<Extension> {
    let list = v["results"][0]["extensions"].as_array();
    list.into_iter()
        .flatten()
        .filter_map(|e| {
            let downloads = e["statistics"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|s| s["statisticName"] == "install")
                .and_then(|s| s["value"].as_f64())
                .unwrap_or(0.0) as u64;
            Some(Extension {
                id: id_of(
                    e["publisher"]["publisherName"].as_str()?,
                    e["extensionName"].as_str()?,
                )?,
                title: e["displayName"].as_str().unwrap_or("").to_string(),
                downloads,
                verified: e["publisher"]["isDomainVerified"].as_bool() == Some(true),
            })
        })
        .collect()
}

fn parse_open_vsx(v: &Value) -> Vec<Extension> {
    v["extensions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["deprecated"].as_bool() != Some(true))
        .filter_map(|e| {
            Some(Extension {
                id: id_of(e["namespace"].as_str()?, e["name"].as_str()?)?,
                title: e["displayName"].as_str().unwrap_or("").to_string(),
                downloads: e["downloadCount"].as_u64().unwrap_or(0),
                verified: e["verified"].as_bool() == Some(true),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(product: &str, host: Option<Host>, kind: Kind) -> Option<Query> {
        Some(Query {
            product: product.into(),
            host,
            kind,
        })
    }

    #[test]
    fn queries_split_into_product_host_and_kind() {
        assert_eq!(parse("sine mod mgr"), q("sine", None, Kind::ModManager));
        assert_eq!(
            parse("Prettier VS Code extension"),
            q("prettier", Some(Host::VsCode), Kind::Extension)
        );
        assert_eq!(
            parse("nordpass browser ext"),
            q("nordpass", Some(Host::Browser), Kind::Extension)
        );
        assert_eq!(
            parse("gmail claude code mcp"),
            q("gmail", Some(Host::Claude), Kind::Mcp)
        );
        for name in [
            "sublime merge",
            "google chrome",
            "claude code",
            "ext",
            "vscode ext",
        ] {
            assert_eq!(parse(name), None, "{name}");
        }
    }

    #[test]
    fn unquoted_words_join_only_when_they_cannot_be_separate_packages() {
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            joined(&n(&["sine", "mod", "mgr"])).as_deref(),
            Some("sine mod mgr")
        );
        assert_eq!(joined(&n(&["jq", "mods"])), None);
        assert_eq!(joined(&n(&["jq", "ripgrep"])), None);
        assert_eq!(joined(&n(&["brew:jq", "plugin"])), None);
    }

    fn e(id: &str, title: &str, downloads: u64, verified: bool) -> Extension {
        Extension {
            id: id.into(),
            title: title.into(),
            downloads,
            verified,
        }
    }

    #[test]
    fn the_plainly_meant_extension_is_picked_and_close_calls_are_not() {
        let found = [
            e(
                "rvest.vs-code-prettier-eslint",
                "Prettier ESLint",
                4_000_000,
                false,
            ),
            e(
                "esbenp.prettier-vscode",
                "Prettier - Code formatter",
                70_000_000,
                true,
            ),
            e(
                "prettier.prettier-vscode",
                "Prettier - Code formatter",
                100_000,
                true,
            ),
        ];
        assert_eq!(
            obvious("prettier", &found).unwrap().id,
            "esbenp.prettier-vscode"
        );
        let close = [
            e("a.tool", "Tool", 900, true),
            e("b.tool", "Tool", 800, true),
        ];
        assert!(obvious("tool", &close).is_none());
        let squat = [
            e("a.tool", "Tool", 9_000, false),
            e("b.tool", "Tool", 8, true),
        ];
        assert!(
            obvious("tool", &squat).is_none(),
            "popular but unverified, with a rival"
        );
        assert!(obvious("nothing", &found).is_none());
    }

    #[test]
    fn an_id_that_could_be_read_as_an_option_is_dropped() {
        assert_eq!(id_of("-x", "y"), None);
        assert_eq!(id_of("a b", "y"), None);
        assert_eq!(
            id_of("ms-python", "python").as_deref(),
            Some("ms-python.python")
        );
    }
}
