//! What a plan needs that is not on this Mac yet: the tool of a source, or an editor for its extension. Instead of
//! failing, kaika offers to install it in the same plan.

use super::run::{ask, tty};
use super::{Ctx, KErr, KResult, setup};
use crate::backend::editor::EDITORS;
use crate::cli::Act;
use crate::plan::{Action, Plan};
use crate::runner::argv;

/// How a missing tool is got.
#[derive(Clone, Copy)]
struct Provider {
    source: &'static str,
    tool: &'static str,
    /// What the person is told is needed.
    what: &'static str,
    /// The Homebrew package that brings the tool; `None` for Homebrew itself.
    package: Option<(&'static str, &'static str)>,
}

const PROVIDERS: [Provider; 6] = [
    brew("brew"),
    brew("cask"),
    p("npm", "npm", "Node, which has npm", ("brew", "node")),
    p("uv", "uv", "uv", ("brew", "uv")),
    p(
        "mas",
        "mas",
        "mas, the App Store's command line",
        ("brew", "mas"),
    ),
    p("cargo", "cargo", "Rust, which has cargo", ("brew", "rust")),
];

const fn brew(source: &'static str) -> Provider {
    Provider {
        source,
        tool: "brew",
        what: "Homebrew",
        package: None,
    }
}

const fn p(
    source: &'static str,
    tool: &'static str,
    what: &'static str,
    package: (&'static str, &'static str),
) -> Provider {
    Provider {
        source,
        tool,
        what,
        package: Some(package),
    }
}

fn provider(source: &str) -> Option<Provider> {
    if let Some(&p) = PROVIDERS.iter().find(|p| p.source == source) {
        return Some(p);
    }
    EDITORS.iter().find(|e| e.id == source).map(|e| Provider {
        source: e.id,
        tool: e.tool,
        what: e.display_name,
        package: Some(("cask", e.cask)),
    })
}

/// Whether kaika knows how to get the tool of this source.
pub(super) fn can_get(source: &str) -> bool {
    provider(source).is_some()
}

/// Put in front of the plan whatever its sources need. At a terminal each is asked about first, and a no cancels
/// everything; with `-y`, `-n` or no terminal the plan itself says so.
pub(super) fn add(ctx: &Ctx, plan: &mut Plan, sources: &[String], act: Act) -> KResult {
    let mut missing: Vec<Provider> = vec![];
    for s in sources {
        if let Some(p) = provider(s)
            && !ctx.r.exists(p.tool)
            && !missing.iter().any(|m| m.tool == p.tool)
        {
            missing.push(p);
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let homebrew = !ctx.r.exists("brew");
    if homebrew && !missing.iter().any(|m| m.tool == "brew") {
        missing.insert(0, PROVIDERS[0]);
    }
    missing.sort_by_key(|m| m.package.is_some()); // Homebrew first: the others come through it
    let mut first = vec![];
    for m in missing {
        if tty() && !act.yes && !act.dry_run && !ctx.json {
            let q = format!(
                "Installing this needs {} (for `{}`), which is not here yet. Install it too? [y/n] ",
                m.what, m.tool
            );
            if !ask(&q) {
                return Err(KErr::fail("cancelled; nothing changed"));
            }
        } else {
            plan.warnings.push(format!(
                "needs {} (for `{}`), which is not here yet: the plan installs it first",
                m.what, m.tool
            ));
        }
        match m.package {
            None => {
                first.push(setup::homebrew_installer());
                plan.warnings.push(setup::HOMEBREW_WARNING.into());
            }
            Some((source, name)) => {
                let mut a = argv(&["brew", "install"]);
                if source == "cask" {
                    a.push("--cask".into());
                }
                a.push(name.into());
                first.push(Action::Cmd {
                    argv: a,
                    admin: false,
                });
                first.push(Action::Record {
                    source: source.into(),
                    name: name.into(),
                    reference: name.into(),
                    resolved_by: "needed for another install".into(),
                });
            }
        }
    }
    first.append(&mut plan.actions);
    plan.actions = first;
    Ok(())
}
