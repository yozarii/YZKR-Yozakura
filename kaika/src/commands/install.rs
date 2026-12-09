//! `kaika install`: turn each name (or URL) into backend commands or a verified vendor download, show the plan, run it.
//!
//! Which source carries a name is decided by rules in code, never by a model: curated sources before open
//! registries, ties shown to the person (`decision::decide_backend`), plain-text guesses by `names`. Discovery of
//! vendor downloads (`discovery`) is only for names no backend carries.

use super::addons;
use super::needs;
use super::run::{pick_number, run_plan, tty};
use super::store;
use super::{Ctx, KErr, KResult, say, step, vlog};
use crate::asset::file_name;
use crate::backend::{self, Candidate};
use crate::cli::Act;
use crate::decision::{self, Outcome};
use crate::direct::Job;
use crate::discovery;
use crate::names;
use crate::plan::{Action, Plan};
use crate::plugin::{self, Extension, Kind, Query};
use crate::recipe::{self, Asset};
use crate::rules::{Rules, covers};
use crate::select::{self, Choice, Target};

/// What a name resolved to: a backend package, or a vendor download. The note, if any, goes into the plan.
enum Resolution {
    Backend {
        cand: Candidate,
        note: Option<String>,
    },
    Direct(Box<Job>, Option<String>),
    Addon(Box<store::Install>),
}

pub(super) fn install(ctx: &Ctx, names: &[String], act: Act) -> KResult {
    let plan = build_plan(ctx, names, act, None)?;
    run_plan(ctx, plan, act)?;
    Ok(())
}

/// Build an install plan for `names` (reused by `install` and `sync`).
pub(super) fn build_plan(
    ctx: &Ctx,
    names: &[String],
    act: Act,
    title: Option<String>,
) -> KResult<Plan> {
    let one = plugin::joined(names).map(|q| vec![q]);
    let names = one.as_deref().unwrap_or(names);
    let mut plan = Plan {
        title: title.unwrap_or_else(|| format!("install {}", names.join(", "))),
        actions: vec![],
        warnings: vec![],
        keep_going: false,
    };
    let mut sources = vec![];
    let (mut browsers, mut extensions) = (vec![], vec![]);
    let rules = Rules::load(&ctx.dirs)?;
    let refuse = |source: &str, name: &str| -> KResult {
        if act.force || !covers(&rules.blocked, source, name) {
            return Ok(());
        }
        Err(KErr::fail(format!(
            "{name} is blocked; `kaika unblock {name}` lifts that (-f installs it anyway)"
        )))
    };
    for n in names {
        // Before anything is looked up, where the name alone says it.
        let (source, name) = n.split_once(':').unwrap_or(("", n));
        refuse(source, name)?;
        step(ctx, &format!("Resolving \"{n}\""));
        let is_url = n.starts_with("https://") || n.starts_with("http://");
        let (resolution, explicit_source) = if is_url {
            match store::from_url(ctx, n) {
                Some(found) => (Resolution::Addon(Box::new(found?)), true),
                None => (from_url(ctx, n, act)?, false),
            }
        } else if let Some(q) = plugin::parse(n).filter(|_| !n.contains(':')) {
            (resolve_plugin(ctx, &q, act)?, false)
        } else {
            let t = select::parse_target(n).map_err(KErr::usage)?;
            let explicit = t.source.is_some();
            (resolve_install(ctx, &t, act)?, explicit)
        };
        match resolution {
            Resolution::Backend { cand, note } => {
                refuse(&cand.source, &cand.name)?;
                sources.push(cand.source.clone());
                let b =
                    backend::by_id(&cand.source).ok_or_else(|| KErr::fail("unknown backend"))?;
                let argv = backend::pip::adapt_argv(ctx.r, b.install_argv(&cand.reference));
                plan.actions.push(Action::Cmd {
                    argv,
                    admin: b.needs_admin(),
                });
                plan.actions.push(Action::Record {
                    source: cand.source.clone(),
                    name: cand.name.clone(),
                    reference: cand.reference.clone(),
                    resolved_by: if explicit_source {
                        "explicit source".into()
                    } else {
                        "backend lookup".into()
                    },
                });
                plan.warnings
                    .extend(note.map(|n| format!("{}: {n}", cand.name)));
            }
            Resolution::Direct(job, note) => {
                refuse("direct", &job.name)?;
                plan.warnings
                    .extend(note.map(|n| format!("{}: {n}", job.name)));
                plan.actions.push(Action::Direct(job));
            }
            Resolution::Addon(a) => {
                refuse(a.browser, &a.name)?;
                refuse(a.browser, &a.id)?;
                plan.warnings.push(a.note);
                browsers.push(a.browser);
                extensions.push(a.action);
            }
        }
    }
    needs::add(ctx, &mut plan, &sources, act)?;
    if !extensions.is_empty() {
        addons::plan_around(ctx, &mut plan, &browsers, extensions);
    }
    Ok(plan)
}

// ---------- resolving a name ----------

fn resolve_install(ctx: &Ctx, t: &Target, act: Act) -> KResult<Resolution> {
    let backends = backend::available(ctx.r);
    if let Some(src) = &t.source {
        return resolve_explicit(ctx, &backends, t, src, act);
    }
    let hits = lookup(ctx, &backends, &t.name);
    let choice = select::choose(&t.name, &hits, &ctx.cfg.order());
    // Only an open registry has this exact name, but a reviewed source has something named like it ("chrome" is
    // npm's unrelated package; the app is the cask google-chrome): never guess, show the options.
    let open_exact = match &choice {
        Choice::One(c) | Choice::Several { chosen: c, .. } if tier_of(c) == 2 => Some(c),
        _ => None,
    };
    if (matches!(choice, Choice::None) || open_exact.is_some())
        && let Some(found) = plain_text_guess(ctx, t, act)?
    {
        return Ok(found);
    }
    if let Some(exact) = open_exact {
        refuse_open_registry(t, &hits, exact)?;
    }
    match choice {
        Choice::None => discover(ctx, &t.name, act),
        Choice::One(c) => resolution_for(ctx, c, None, act),
        Choice::Several { chosen, others } => resolve_tie(ctx, chosen, others, act),
    }
}

/// `source:name`: the person chose the backend. An App Store name is looked up to its id.
fn resolve_explicit(
    ctx: &Ctx,
    backends: &[Box<dyn backend::Backend>],
    t: &Target,
    src: &str,
    act: Act,
) -> KResult<Resolution> {
    if crate::browser::is_source(src) {
        return Ok(Resolution::Addon(Box::new(store::named(
            ctx, src, &t.name, act,
        )?)));
    }
    if src == "direct" {
        return Ok(Resolution::Direct(
            Box::new(direct_job_for(ctx, &t.name, act)?),
            None,
        ));
    }
    let here = backends.iter().find(|b| b.id() == src);
    if here.is_none() && !needs::can_get(src) {
        return Err(KErr::fail(format!(
            "{src} is not available on this machine"
        )));
    }
    let cand = if src == "mas" && !t.name.bytes().all(|c| c.is_ascii_digit()) {
        let b = here.ok_or_else(|| {
            KErr::fail("searching the App Store needs mas: run `kaika install brew:mas` first, or give the app's number")
        })?;
        select::exact(&t.name, &b.search(ctx.r, &t.name), &ctx.cfg.order())
            .into_iter()
            .next()
            .ok_or_else(|| KErr::fail(format!("the App Store has no app named '{}'", t.name)))?
    } else {
        Candidate {
            source: src.to_string(),
            name: t.name.clone(),
            reference: t.name.clone(),
            desc: String::new(),
        }
    };
    Ok(Resolution::Backend { cand, note: None })
}

/// Every backend's hits for the name (queried in parallel), plus a recipe of that name.
fn lookup(ctx: &Ctx, backends: &[Box<dyn backend::Backend>], name: &str) -> Vec<Candidate> {
    // Package names are hyphenated, people type spaces: "Sublime Merge" finds `sublime-merge`.
    let term = name
        .trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    vlog(
        ctx,
        &format!("searching {} backends for '{term}'", backends.len()),
    );
    let r = ctx.r;
    let mut hits: Vec<Candidate> = std::thread::scope(|s| {
        let handles: Vec<_> = backends
            .iter()
            .map(|b| {
                let term = &term;
                s.spawn(move || b.search(r, term))
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    if let Some(rec) = recipe::find(&ctx.dirs, name) {
        hits.push(Candidate {
            source: "direct".into(),
            name: rec.name.clone(),
            reference: rec.name.clone(),
            desc: rec.description.clone(),
        });
    }
    hits
}

fn tier_of(c: &Candidate) -> u8 {
    decision::tier(&format!("{}:{}", c.source, c.name))
}

/// Plain text: "chrome", "chome" and "vscode" mean google-chrome and visual-studio-code (`names`). A guess at a
/// typo is confirmed by a person looking at the plan, never by `-y` alone.
fn plain_text_guess(ctx: &Ctx, t: &Target, act: Act) -> KResult<Option<Resolution>> {
    let Ok(f) = names::best(&t.name, &names::popular(ctx.r, &ctx.dirs)) else {
        return Ok(None);
    };
    if f.how == names::How::Typo && act.yes {
        return Err(KErr::fail(format!(
            "'{}' looks like a typo for {}:{} but -y would install it unseen; nothing was installed. Run without -y to confirm the plan, or name it: kaika install {}:{}",
            t.name, f.entry.source, f.entry.name, f.entry.source, f.entry.name
        )));
    }
    let cand = Candidate {
        source: f.entry.source.into(),
        name: f.entry.name.clone(),
        reference: f.entry.name.clone(),
        desc: String::new(),
    };
    resolution_for(ctx, cand, Some(f.why(&t.name)), act).map(Some)
}

/// An exact name that only an open registry carries, next to a reviewed source's near match: say so, install nothing.
fn refuse_open_registry(t: &Target, hits: &[Candidate], exact_cand: &Candidate) -> KResult {
    let mut near = select::near(&t.name, hits);
    near.sort_by_key(|c| (c.source != "cask", c.name.len())); // apps (casks) first: what a short name usually means
    let Some(first_near) = near.first() else {
        return Ok(());
    };
    let list = near
        .iter()
        .map(|c| format!("{}:{}", c.source, c.name))
        .collect::<Vec<_>>()
        .join(", ");
    let exact = format!("{}:{}", exact_cand.source, exact_cand.name);
    Err(KErr::fail(format!(
        "'{}' exactly names only {exact}, an unreviewed registry package, while reviewed sources have {list}; nothing was installed. Say which you mean with source:name, for example kaika install {}:{} (or {exact} for the registry package)",
        t.name, first_near.source, first_near.name
    )))
}

/// The name exists in several sources. Trust tiers settle what they can; a true tie offers an interactive numbered
/// picker at a terminal (when not `-y`/`-n`/`--json`), or keeps the preference order and describes every tied candidate.
fn resolve_tie(
    ctx: &Ctx,
    chosen: Candidate,
    others: Vec<Candidate>,
    act: Act,
) -> KResult<Resolution> {
    let mut all = vec![chosen.clone()];
    all.extend(others.iter().cloned());
    let ids: Vec<(String, String)> = all
        .iter()
        .map(|c| (format!("{}:{}", c.source, c.name), String::new()))
        .collect();
    match decision::decide_backend(&ids) {
        Outcome::Picked(p) => {
            let also = others
                .iter()
                .map(|o| format!("{}:{}", o.source, o.name))
                .collect::<Vec<_>>()
                .join(", ");
            let note = format!(
                "also available as {also} (less trusted sources are never chosen over {}); {}",
                p.id, p.how
            );
            resolution_for(ctx, chosen, Some(note), act)
        }
        Outcome::Unsure(why) => {
            let top = decision::tier(&ids[0].0);
            let tied: Vec<&Candidate> = all.iter().filter(|c| tier_of(c) == top).collect();
            let described: Vec<String> = tied.iter().map(|c| describe_candidate(ctx, c)).collect();
            if tty() && !act.yes && !act.dry_run && !ctx.json && tied.len() > 1 {
                say(ctx, &format!("Multiple sources match '{}':", chosen.name));
                for (i, d) in described.iter().enumerate() {
                    say(ctx, &format!("  {}) {d}", i + 1));
                }
                let idx = pick_number(
                    &format!("Choose [1-{}] (or Enter to cancel): ", tied.len()),
                    tied.len(),
                )
                .ok_or_else(|| KErr::fail("cancelled; nothing changed"))?;
                return resolution_for(ctx, tied[idx].clone(), None, act);
            }
            let note = format!(
                "{why}; chose {}:{} by preference order. Candidates: {}. Use source:name to choose another",
                chosen.source,
                chosen.name,
                described.join("; ")
            );
            resolution_for(ctx, chosen, Some(note), act)
        }
    }
}

/// `source:name (what it is)`, the description clipped to 90 characters.
fn describe_candidate(ctx: &Ctx, c: &Candidate) -> String {
    let d = backend::by_id(&c.source)
        .map(|b| b.describe(ctx.r, &c.reference))
        .unwrap_or_default();
    let d: String = d.chars().take(90).collect();
    if d.is_empty() {
        format!("{}:{}", c.source, c.name)
    } else {
        format!("{}:{} ({d})", c.source, c.name)
    }
}

/// A chosen candidate as something to put in the plan.
fn resolution_for(ctx: &Ctx, c: Candidate, note: Option<String>, act: Act) -> KResult<Resolution> {
    if c.source == "direct" {
        Ok(Resolution::Direct(
            Box::new(direct_job_for(ctx, &c.name, act)?),
            note,
        ))
    } else {
        Ok(Resolution::Backend { cand: c, note })
    }
}

// ---------- plugin-style queries ----------

fn resolve_plugin(ctx: &Ctx, q: &Query, act: Act) -> KResult<Resolution> {
    let not_yet = |what: &str| {
        Err(KErr::fail(format!(
            "installing {what} is not built yet; nothing changed"
        )))
    };
    match (q.kind, q.host) {
        // A mod manager is a program of its own: a recipe, or its project's release.
        (Kind::ModManager, _) => {
            let t = Target {
                source: None,
                name: q.product.clone(),
            };
            match recipe::find(&ctx.dirs, &t.name) {
                Some(_) => Ok(Resolution::Direct(
                    Box::new(direct_job_for(ctx, &t.name, act)?),
                    None,
                )),
                None => discover(ctx, &t.name, act),
            }
        }
        (Kind::Mcp, _) => not_yet("MCP servers"),
        (Kind::Skill, _) | (_, Some(plugin::Host::Claude)) => not_yet("AI skills and plugins"),
        (_, Some(h)) if h.editor().is_none() => Ok(Resolution::Addon(Box::new(store::from_query(
            ctx, q, h, act,
        )?))),
        (_, host) => resolve_extension(ctx, q, host.and_then(plugin::Host::editor), act),
    }
}

/// The editor named, or the only one installed; with none at all, VS Code, which the plan then brings along.
fn pick_editor(ctx: &Ctx, named: Option<&str>) -> KResult<&'static str> {
    let all = crate::backend::editor::EDITORS;
    let here: Vec<&str> = all
        .iter()
        .filter(|e| ctx.r.exists(e.tool))
        .map(|e| e.id)
        .collect();
    let id = match (named, here.as_slice()) {
        (Some(n), _) => n,
        (None, []) => ctx.cfg.default_editor.as_deref().unwrap_or("vscode"),
        (None, [one]) => one,
        (None, several) => {
            if let Some(pref) = ctx.cfg.default_editor.as_deref()
                && let Some(&chosen) = several.iter().find(|&&e| e == pref)
            {
                chosen
            } else {
                return Err(KErr::fail(format!(
                    "several editors are installed ({}); say which one in the query or set `kaika config set default_editor {}`; nothing changed",
                    several.join(", "),
                    several[0]
                )));
            }
        }
    };
    let editor = crate::backend::editor::by_id(id).ok_or_else(|| KErr::fail("unknown editor"))?;
    // The app can be there without its command: installing it again would not help.
    let app = editor.app_name;
    if !ctx.r.exists(editor.tool) && ctx.dirs.apps.join(app).exists() {
        return Err(KErr::fail(format!(
            "{app} is installed but its `{}` command is not on PATH: open it, run \"Shell Command: Install '{}' command in PATH\" from the command palette, then try again; nothing changed",
            editor.tool, editor.tool
        )));
    }
    Ok(editor.id)
}

fn resolve_extension(ctx: &Ctx, q: &Query, named: Option<&str>, act: Act) -> KResult<Resolution> {
    let editor = pick_editor(ctx, named)?;
    let found = plugin::search(ctx.r, editor, &q.product)?;
    if found.is_empty() {
        return Err(KErr::fail(format!(
            "the {editor} registry has nothing for '{}'; nothing changed",
            q.product
        )));
    }
    let (chosen, how, sure) = match plugin::obvious(&q.product, &found) {
        Some(e) => (e.clone(), "the clear match by name".to_string(), true),
        None => {
            let (e, how) = ask_decider(ctx, editor, q, &found)?;
            (e, how, false)
        }
    };
    if !sure && act.yes {
        return Err(KErr::fail(format!(
            "'{}' was matched to {} by judgement ({how}), which -y would install unseen; nothing was installed. Run without -y to confirm, or: kaika install {editor}:{}",
            q.product, chosen.id, chosen.id
        )));
    }
    let note = format!("{how}: {}", chosen.describe());
    Ok(Resolution::Backend {
        cand: Candidate {
            source: editor.into(),
            name: chosen.id.clone(),
            reference: chosen.id,
            desc: chosen.title,
        },
        note: Some(note),
    })
}

/// Several results could be meant: the decider chooses among them, or the person does.
pub(super) fn ask_decider(
    ctx: &Ctx,
    editor: &str,
    q: &Query,
    found: &[Extension],
) -> KResult<(Extension, String)> {
    let cands = found
        .iter()
        .take(decision::MAX_CANDIDATES)
        .map(|e| decision::Cand::new(e.id.clone(), e.describe()))
        .collect();
    let why =
        match decision::decide(ctx.decider, decision::Task::Extension, &q.product, cands).outcome {
            Outcome::Picked(p) => match found.iter().find(|e| e.id == p.id) {
                Some(e) => return Ok((e.clone(), p.how)),
                None => "the decider named no result".into(),
            },
            Outcome::Unsure(why) => why,
        };
    let list: String = found
        .iter()
        .take(5)
        .map(|e| {
            format!(
                "\n  kaika install {editor}:{}   ({} downloads)",
                e.id, e.downloads
            )
        })
        .collect();
    Err(KErr::fail(format!(
        "not sure which extension '{}' means ({why}); nothing changed. Pick one:{list}",
        q.product
    )))
}

// ---------- vendor downloads ----------

/// The download a recipe names, at its latest version.
fn direct_job_for(ctx: &Ctx, name: &str, act: Act) -> KResult<Job> {
    let rec = recipe::find(&ctx.dirs, name)
        .ok_or_else(|| KErr::fail(format!("no recipe for '{name}'")))?;
    let asset = recipe::latest(ctx.r, &rec)?;
    Ok(Job::from_asset(&rec, asset, act.force, false, None))
}

/// A download found online: a job plus the recipe to save once it installs.
fn discovered_resolution(name: &str, d: discovery::Discovered, act: Act) -> Resolution {
    let learned = d.recipe(name);
    let asset = Asset {
        name: file_name(&d.url),
        url: d.url.clone(),
        version: d.version.clone(),
        sha256: d.sha256.clone(),
    };
    let mut job = Job::from_asset(&learned, asset, act.force, false, None);
    job.resolved_by = format!("found via {}", d.source);
    job.learned = Some(learned);
    Resolution::Direct(Box::new(job), Some(format!("found online: {}", d.evidence)))
}

/// Look an app up online: no backend carries `name`.
fn discover(ctx: &Ctx, name: &str, act: Act) -> KResult<Resolution> {
    let not_found = |why: &str| {
        KErr::fail(format!(
            "no package named '{name}' found ({why}); nothing changed"
        ))
    };
    if !ctx.cfg.models_enabled() {
        return Err(not_found(
            "no backend carries it, and vendor-site discovery is off",
        ));
    }
    vlog(ctx, &format!("discovering '{name}' via Wikidata / GitHub"));
    match discovery::discover(ctx.r, ctx.decider, name) {
        Outcome::Unsure(why) => Err(not_found(&format!("vendor-site discovery unsure: {why}"))),
        Outcome::Picked(d) => Ok(discovered_resolution(name, d, act)),
    }
}

/// A short name for an app given only as a URL: the site's own name, or the GitHub project's.
fn name_from_url(url: &str) -> String {
    let host = crate::html::host(url);
    if host == "github.com"
        && let Some(repo) = url
            .split_once("://")
            .map(|x| x.1)
            .and_then(|r| r.split('/').nth(2))
    {
        return repo.to_string();
    }
    // A download names its app (`.../Antigravity.dmg`), where a storage host (`storage.googleapis.com`) names nothing.
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let file = path.rsplit('/').next().unwrap_or_default();
    let lower = file.to_lowercase();
    if [".dmg", ".zip", ".pkg", ".tar.gz", ".tgz"]
        .iter()
        .any(|e| lower.ends_with(e))
    {
        let word: String = file
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_lowercase();
        if word.len() >= 2 {
            return word;
        }
    }
    let labels: Vec<&str> = host.split('.').collect();
    labels
        .get(labels.len().saturating_sub(2))
        .copied()
        .unwrap_or(&host)
        .to_string()
}

fn from_url(ctx: &Ctx, url: &str, act: Act) -> KResult<Resolution> {
    let name = name_from_url(url);
    match discovery::from_url(ctx.r, ctx.decider, &name, url) {
        Outcome::Picked(d) => Ok(discovered_resolution(&name, d, act)),
        Outcome::Unsure(why) => Err(KErr::fail(format!(
            "could not find a download at {url}: {why}; nothing changed"
        ))),
    }
}

#[cfg(test)]
mod name_tests {
    use super::name_from_url;

    #[test]
    fn a_download_names_its_app_and_a_site_names_itself() {
        assert_eq!(
            name_from_url("https://storage.googleapis.com/x/darwin-arm/Antigravity.dmg?v=1"),
            "antigravity"
        );
        assert_eq!(name_from_url("https://github.com/o/tool/releases"), "tool");
        assert_eq!(name_from_url("https://www.vendor.com/download"), "vendor");
    }
}
