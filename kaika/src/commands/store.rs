//! `install` for browser extensions: find the extension in the browser's store and plan how it gets in. Firefox and
//! Zen take a signed file in the profile; Chrome installs from the Web Store what its External Extensions folder
//! names. Both add it switched off until the person allows it in the browser.

use super::install::ask_decider;
use super::{Ctx, KErr, KResult};
use crate::addon_store::{self, Addon};
use crate::browser;
use crate::cli::Act;
use crate::plan::Action;
use crate::plugin::{self, Extension, Host, Query};
use crate::select::norm;

/// The browsers kaika can install into.
pub(super) const TARGETS: [&str; 3] = ["zen", "firefox", "chrome"];

/// One extension on its way into a browser, with what to tell the person.
pub(super) struct Install {
    pub browser: &'static str,
    pub action: Action,
    pub note: String,
}

/// The browser the words name, or the only one installed that could take it.
fn pick(ctx: &Ctx, wanted: &[&'static str]) -> KResult<&'static str> {
    let here: Vec<&'static str> = wanted
        .iter()
        .copied()
        .filter(|b| {
            ctx.dirs
                .apps
                .join(format!("{}.app", browser::app(b).0))
                .exists()
        })
        .collect();
    match here.as_slice() {
        [one] => Ok(one),
        [] => Err(KErr::fail(format!(
            "{} is not installed; nothing changed. Install it, open it once, then try again",
            wanted
                .iter()
                .map(|b| browser::app(b).0)
                .collect::<Vec<_>>()
                .join(" or ")
        ))),
        several => Err(KErr::fail(format!(
            "several browsers are installed ({}); say which one, as in `kaika install {}:name`; nothing changed",
            several.join(", "),
            several[0]
        ))),
    }
}

/// A plugin-style query naming a browser.
pub(super) fn from_query(ctx: &Ctx, q: &Query, host: Host, act: Act) -> KResult<Install> {
    let wanted: &[&'static str] = match host {
        Host::Zen => &["zen"],
        Host::Firefox => &["firefox"],
        Host::Chrome => &["chrome"],
        _ => &TARGETS,
    };
    named(ctx, pick(ctx, wanted)?, &q.product, act)
}

/// A store page's address; `None` when the address is something else.
pub(super) fn from_url(ctx: &Ctx, url: &str, act: Act) -> Option<KResult<Install>> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    if let Some(rest) = path.strip_prefix("https://addons.mozilla.org/") {
        let slug = rest.split_once("addon/")?.1.split('/').next()?.to_string();
        return Some(pick(ctx, &["zen", "firefox"]).and_then(|b| {
            let a = addon_store::mozilla_get(ctx.r, &slug)?;
            gecko(ctx, b, a, "the address you gave".into())
        }));
    }
    let rest = path.strip_prefix("https://chromewebstore.google.com/detail/")?;
    let mut parts = rest.trim_end_matches('/').rsplit('/');
    let id = parts.next()?.to_string();
    // The name in the address, if it has one, is what the person sees until Chrome knows better.
    let title = parts.next().unwrap_or(&id).replace('-', " ");
    if !addon_store::is_chrome_id(&id) {
        return Some(Err(KErr::fail(format!(
            "'{id}' is not a Web Store extension id; nothing changed"
        ))));
    }
    Some(
        pick(ctx, &["chrome"])
            .and_then(|_| external(ctx, id, title, "the address you gave".into())),
    )
}

/// `browser:name`, `browser:id`, or the product of a query.
pub(super) fn named(ctx: &Ctx, target: &str, name: &str, act: Act) -> KResult<Install> {
    let browser = TARGETS.into_iter().find(|b| *b == target).ok_or_else(|| {
        KErr::fail(format!(
            "kaika cannot install into {target}; it can into {}; nothing changed",
            TARGETS.join(", ")
        ))
    })?;
    let browser = pick(ctx, &[browser])?;
    if browser == "chrome" {
        chromium(ctx, name, act)
    } else {
        let found = addon_store::mozilla_search(ctx.r, name)?;
        let listings: Vec<Extension> = found.iter().map(|a| a.listing.clone()).collect();
        let exact = found.iter().find(|a| a.listing.id == name);
        let (chosen, how) = match exact {
            Some(a) => (a.listing.clone(), "the id you gave".to_string()),
            None => choose(ctx, browser, name, &listings, act)?,
        };
        let a = found
            .into_iter()
            .find(|a| a.listing.id == chosen.id)
            .ok_or_else(|| KErr::fail("the chosen add-on is not among the results"))?;
        gecko(ctx, browser, a, how)
    }
}

/// The extension plainly meant, or the decider's choice, which `-y` does not accept unseen.
fn choose(
    ctx: &Ctx,
    browser: &str,
    product: &str,
    found: &[Extension],
    act: Act,
) -> KResult<(Extension, String)> {
    if found.is_empty() {
        return Err(KErr::fail(format!(
            "the store has no extension for '{product}'; nothing changed"
        )));
    }
    if let Some(e) = plugin::obvious(product, found) {
        return Ok((e.clone(), "the clear match by name".into()));
    }
    let q = Query {
        product: product.into(),
        host: None,
        kind: plugin::Kind::Extension,
    };
    let (e, how) = ask_decider(ctx, browser, &q, found)?;
    if act.yes {
        return Err(unseen(browser, product, &e, &how));
    }
    Ok((e, how))
}

fn unseen(browser: &str, product: &str, e: &Extension, how: &str) -> KErr {
    KErr::fail(format!(
        "'{product}' was matched to {} ({}) by {how}, which -y would install unseen; nothing was installed. Run without -y to confirm, or: kaika install {browser}:{}",
        e.title, e.id, e.id
    ))
}

fn already(ctx: &Ctx, browser: &str, id: &str, title: &str) -> KResult {
    let here = browser::addons(&ctx.dirs.home)
        .iter()
        .any(|a| a.source == browser && a.id == id);
    if here {
        return Err(KErr::fail(format!(
            "{title} is already in {}; nothing changed",
            browser::app(browser).0
        )));
    }
    Ok(())
}

fn gecko(ctx: &Ctx, browser: &'static str, a: Addon, how: String) -> KResult<Install> {
    already(ctx, browser, &a.listing.id, &a.listing.title)?;
    let app = browser::app(browser).0;
    let profile = browser::default_profile(&ctx.dirs.home, browser).ok_or_else(|| {
        KErr::fail(format!(
            "{app} has no profile yet; open it once, then try again; nothing changed"
        ))
    })?;
    let note = format!(
        "{}: {how}; {} daily users{}. {app} adds it switched off: allow it in the notice it shows, or in about:addons",
        a.listing.title,
        a.listing.downloads,
        if a.listing.verified {
            ", recommended by Mozilla"
        } else {
            ""
        }
    );
    Ok(Install {
        browser,
        action: Action::AddFile {
            name: a.listing.title,
            version: a.version,
            url: a.url,
            sha256: a.sha256,
            dest: profile
                .join("extensions")
                .join(format!("{}.xpi", a.listing.id)),
        },
        note,
    })
}

fn chromium(ctx: &Ctx, name: &str, act: Act) -> KResult<Install> {
    let (id, title, how) = if addon_store::is_chrome_id(name) {
        (name.to_string(), name.to_string(), "the id you gave".into())
    } else {
        let found = addon_store::chrome_search(ctx.r, name)?;
        let mut exact = found.iter().filter(|e| norm(&e.title) == norm(name));
        let (e, how) = match (exact.next(), exact.next()) {
            (Some(e), None) => (e.clone(), "the one result of that name".to_string()),
            _ if found.is_empty() => {
                return Err(KErr::fail(format!(
                    "the Web Store shows nothing for '{name}'; nothing changed"
                )));
            }
            _ => {
                let q = Query {
                    product: name.into(),
                    host: None,
                    kind: plugin::Kind::Extension,
                };
                ask_decider(ctx, "chrome", &q, &found)?
            }
        };
        if act.yes {
            return Err(unseen("chrome", name, &e, &how));
        }
        (e.id, e.title, how)
    };
    external(ctx, id, title, how)
}

fn external(ctx: &Ctx, id: String, title: String, how: String) -> KResult<Install> {
    already(ctx, "chrome", &id, &title)?;
    let note = format!(
        "{title}: {how}; check https://chromewebstore.google.com/detail/{id}. Chrome installs it when it next starts and asks you to enable it"
    );
    Ok(Install {
        browser: "chrome",
        action: Action::AddExternal {
            name: title,
            file: browser::external(&ctx.dirs.home, &id),
        },
        note,
    })
}
