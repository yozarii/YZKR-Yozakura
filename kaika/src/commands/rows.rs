//! What is installed, from every source: the rows behind `list`, `info`, `uninstall` and `upgrade`.

use super::{Ctx, KErr, KResult, saved, say, step};
use crate::backend::{self, Pkg};
use crate::browser;
use crate::groups;
use crate::manifest::Manifest;
use crate::rules::{Rules, covers};
use crate::select::{self, norm};
use crate::ui;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// One installed package, as `kaika list` shows it.
#[derive(Serialize, Clone, Debug)]
pub(super) struct Row {
    /// Backend id (`brew`, `cask`, `npm`, `uv`, `mas`), `direct` for vendor downloads, or `app` for an app nobody manages.
    pub source: String,
    pub name: String,
    pub version: String,
    /// What the backend wants to be told to act on it (an App Store id, otherwise the name).
    pub reference: String,
    /// Whether kaika's manifest knows it.
    pub managed: bool,
    /// Waiting to be adopted: not recorded, or an app Homebrew carries that it has not taken over.
    #[serde(skip)]
    pub waiting: bool,
    /// A vendor download that is an application.
    #[serde(skip)]
    pub app: bool,
}

impl Row {
    /// Is this an application, as opposed to a command-line tool or an add-on?
    pub fn is_app(&self) -> bool {
        match self.source.as_str() {
            "cask" | "mas" | "app" | "system" => true,
            "direct" => self.app,
            _ => false,
        }
    }
}

/// Every backend's installed packages, kaika's vendor downloads, and the apps in the applications folder that
/// nothing above owns, sorted by source and name.
pub(super) fn live_rows(ctx: &Ctx) -> KResult<Vec<Row>> {
    rows_from(ctx, &scan(ctx))
}

/// What each available backend reports as installed, by backend id. This is the slow part of listing.
pub(super) type Scan = Vec<(String, Vec<Pkg>)>;

/// Ask every available package manager what is installed, all at the same time.
pub(super) fn scan(ctx: &Ctx) -> Scan {
    let r = ctx.r;
    let backends = backend::available(r);
    std::thread::scope(|s| {
        let asked: Vec<_> = backends
            .iter()
            .map(|b| s.spawn(move || (b.id().to_string(), b.installed(r))))
            .collect();
        asked
            .into_iter()
            .map(|t| t.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    })
}

/// `live_rows` from a scan already made. The records are read now, so what was adopted since the scan counts.
pub(super) fn rows_from(ctx: &Ctx, scan: &Scan) -> KResult<Vec<Row>> {
    Ok(rows_from_with(ctx, scan)?.0)
}

/// Like [`rows_from`], also returning browser sources whose profile folders returned `PermissionDenied`.
pub(super) fn rows_from_with(ctx: &Ctx, scan: &Scan) -> KResult<(Vec<Row>, HashSet<&'static str>)> {
    let m = Manifest::load(&ctx.dirs)?;
    let mut rows = vec![];
    let mut owned: HashSet<String> = HashSet::new();
    for (id, packages) in scan {
        for p in packages {
            if id == "cask" {
                owned.insert(norm(&p.name));
            }
            let is_managed = m.get(id, &p.name).is_some();
            rows.push(Row {
                source: id.clone(),
                managed: is_managed,
                waiting: !is_managed,
                app: false,
                name: p.name.clone(),
                version: p.version.clone(),
                reference: p.reference.clone(),
            });
        }
    }
    for e in m
        .packages
        .iter()
        .filter(|e| e.source == "direct" || e.source == "system")
    {
        owned.insert(norm(&e.name));
        if let Some(stem) = Path::new(&e.path).file_stem() {
            owned.insert(norm(&stem.to_string_lossy()));
        }
        rows.push(Row {
            source: e.source.clone(),
            name: e.name.clone(),
            version: e.version.clone(),
            reference: e.reference.clone(),
            managed: true,
            waiting: e.has_cask_handover(),
            app: e.path.ends_with(".app"),
        });
    }
    let from_store = rows.iter().any(|r| r.source == "mas");
    for dir in app_folders(ctx) {
        for a in unowned_apps(&dir, &owned) {
            let path = dir.join(format!("{a}.app"));
            // An App Store app is already listed under `mas`, often with a longer name.
            if from_store && path.join("Contents/_MASReceipt/receipt").exists() {
                continue;
            }
            rows.push(Row {
                source: "app".into(),
                name: a,
                version: String::new(),
                reference: path.to_string_lossy().into_owned(),
                managed: false,
                waiting: true,
                app: true,
            });
        }
    }
    rows.extend(loose_tools(ctx, &m));
    let addon_scan = browser::scan_addons(&ctx.dirs.home);
    for a in addon_scan.addons {
        let is_managed = m.get(a.source, &a.name).is_some()
            || (!a.id.is_empty()
                && m.packages
                    .iter()
                    .any(|e| e.source == a.source && e.reference == a.id));
        rows.push(Row {
            source: a.source.into(),
            name: a.name,
            version: a.version,
            reference: a.id,
            managed: is_managed,
            waiting: !is_managed,
            app: false,
        });
    }
    // Preserve managed browser add-ons for any browser whose profile dir was unreadable (e.g. macOS TCC in launchd).
    for e in m
        .packages
        .iter()
        .filter(|e| addon_scan.unreadable.contains(e.source.as_str()))
    {
        let already = rows.iter().any(|r| {
            r.source == e.source
                && (r.name == e.name || (!e.reference.is_empty() && r.reference == e.reference))
        });
        if !already {
            rows.push(Row {
                source: e.source.clone(),
                name: e.name.clone(),
                version: e.version.clone(),
                reference: e.reference.clone(),
                managed: true,
                waiting: false,
                app: false,
            });
        }
    }
    rows.sort_by(|a, b| {
        (&a.source, a.name.to_lowercase()).cmp(&(&b.source, b.name.to_lowercase()))
    });
    Ok((rows, addon_scan.unreadable))
}

/// `.app` bundle names (without the extension) in `dir`, minus those whose normalised name is in `owned`.
fn unowned_apps(dir: &Path, owned: &HashSet<String>) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut v: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            (p.extension().and_then(|x| x.to_str()) == Some("app"))
                .then(|| p.file_stem()?.to_str().map(String::from))?
        })
        .filter(|n| !owned.contains(&norm(n)))
        .collect();
    v.sort();
    v
}

/// Path fragments indicating a symlink target lives inside a managed package-manager tree.
const MANAGED_TOOL_MARKERS: &[&str] = &[
    "/opt/homebrew/Cellar/",
    "/opt/homebrew/Caskroom/",
    "/opt/homebrew/opt/",
    "/usr/local/Cellar/",
    "/usr/local/Caskroom/",
    "/usr/local/opt/",
    "/.cargo/bin/",
    "/.local/share/uv/",
    "/node_modules/",
];

fn is_managed_tool_target(target: &Path, dirs: &crate::paths::Dirs, brew: &Path) -> bool {
    let text = target.to_string_lossy();
    if MANAGED_TOOL_MARKERS.iter().any(|m| text.contains(m)) {
        return true;
    }
    for sub in ["Cellar", "Caskroom", "opt"] {
        let dir = brew.join(sub);
        if target.starts_with(&dir) {
            return true;
        }
        if let Ok(canon) = std::fs::canonicalize(&dir)
            && target.starts_with(&canon)
        {
            return true;
        }
    }
    if target.starts_with(&dirs.packages) {
        return true;
    }
    if let Ok(canon) = std::fs::canonicalize(&dirs.packages)
        && target.starts_with(&canon)
    {
        return true;
    }
    false
}

/// Programs someone copied or symlinked into a `bin` folder that kaika has not adopted: standalone executables,
/// excluding symlinks pointing into a managed package-manager tree.
fn loose_tools(ctx: &Ctx, m: &Manifest) -> Vec<Row> {
    use std::os::unix::fs::PermissionsExt;
    let brew = crate::paths::brew_prefix();
    let mut seen = HashSet::new();
    let mut out = vec![];
    for dir in bin_folders(ctx) {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.filter_map(|e| e.ok()) {
            let p = entry.path();
            let Ok(meta) = std::fs::metadata(&p) else {
                continue;
            };
            if !meta.is_file() || meta.permissions().mode() & 0o111 == 0 {
                continue;
            }
            if std::fs::symlink_metadata(&p).is_ok_and(|sm| sm.file_type().is_symlink()) {
                let Ok(target) = std::fs::canonicalize(&p) else {
                    continue;
                };
                if is_managed_tool_target(&target, &ctx.dirs, &brew) {
                    continue;
                }
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()).map(String::from) else {
                continue;
            };
            if m.get("direct", &name).is_none() && seen.insert(name.clone()) {
                out.push(Row {
                    source: "tool".into(),
                    name,
                    version: String::new(),
                    reference: p.to_string_lossy().into_owned(),
                    managed: false,
                    waiting: true,
                    app: false,
                });
            }
        }
    }
    out
}

/// Where standalone command-line tools live, including any `extra_bin_dirs` from config.
pub(super) fn bin_folders(ctx: &Ctx) -> Vec<PathBuf> {
    let home = &ctx.dirs.home;
    let mut v = vec![
        ctx.dirs.local_bin.clone(),
        home.join(".local/bin"),
        home.join("bin"),
    ];
    for extra in ctx.cfg.extra_bin_dirs(home) {
        if !v.contains(&extra) {
            v.push(extra);
        }
    }
    v
}

/// The applications folders (plus any `extra_app_dirs` from config) and the folders directly inside them.
pub(super) fn app_folders(ctx: &Ctx) -> Vec<PathBuf> {
    let mut tops = vec![ctx.dirs.apps.clone(), ctx.dirs.home.join("Applications")];
    for extra in ctx.cfg.extra_app_dirs(&ctx.dirs.home) {
        if !tops.contains(&extra) {
            tops.push(extra);
        }
    }
    let mut v = vec![];
    for top in tops {
        let mut inside: Vec<PathBuf> = std::fs::read_dir(&top)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.extension().is_none_or(|x| x != "app"))
            .collect();
        inside.sort();
        v.push(top);
        v.append(&mut inside);
    }
    v
}

/// What is installed, for a command that only shows it.
pub(super) struct Known {
    pub rows: Vec<Row>,
    /// When the package managers were asked, if this answer comes from what was saved.
    pub as_of: Option<u64>,
}

/// With a saved scan, use it and kick off a background refresh; else use the scan just made, or scan now.
pub(super) fn known(
    ctx: &Ctx,
    saved_seen: Option<saved::Seen>,
    scanned: Option<Scan>,
) -> KResult<Known> {
    if let Some(seen) = saved_seen {
        super::vlog(ctx, "list/status: using saved scan cache");
        saved::refresh_later(ctx);
        return Ok(Known {
            rows: rows_from(ctx, &seen.scan)?,
            as_of: Some(seen.at),
        });
    }
    super::vlog(ctx, "list/status: scanning backends live");
    let scanned = scanned.unwrap_or_else(|| scan(ctx));
    saved::keep_scan(ctx, &scanned);
    Ok(Known {
        rows: rows_from(ctx, &scanned)?,
        as_of: None,
    })
}

/// On a terminal the list is grouped and laid out in columns; in a pipe it stays one table row per package.
pub(super) fn list(ctx: &Ctx, wanted: &[String], all: bool, mut known: Known) -> KResult {
    let rules = Rules::load(&ctx.dirs)?;
    let total = known.rows.len();
    // Programs get everything; people get what they have not hidden.
    if !all && !ctx.json {
        known
            .rows
            .retain(|r| !covers(&rules.hidden, &r.source, &r.name));
    }
    let hidden = total - known.rows.len();
    let rows = &known.rows;
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string(rows).map_err(anyhow::Error::from)?
        );
        return Ok(());
    }
    let width = ui::width();
    if ctx.quiet && wanted.is_empty() {
        for r in rows {
            println!("{}:{}", r.source, r.name);
        }
        return Ok(());
    }
    if width.is_none() && wanted.is_empty() {
        table(&rows.iter().collect::<Vec<_>>(), None);
    } else {
        grouped(ctx, &known, &wanted.join(" "), all, width.unwrap_or(80))?;
        if hidden > 0 && width.is_some() {
            say(
                ctx,
                &format!("{hidden} hidden; `kaika list --all` shows them."),
            );
        }
    }
    if let Some(at) = known.as_of {
        // Not part of the table a script reads.
        if width.is_some() {
            say(ctx, &saved::as_of(at));
        }
    }
    Ok(())
}

/// Columns as wide as their contents need; at a known terminal width a long name is cut short to keep the row on
/// one line.
fn table(rows: &[&Row], width: Option<usize>) {
    let longest =
        |f: fn(&Row) -> &str| rows.iter().map(|r| f(r).chars().count()).max().unwrap_or(0);
    let version = (longest(|r| &r.version) + 2).max(16);
    let mut name = (longest(|r| &r.name) + 2).max(34);
    if let Some(w) = width {
        // 8 for the source, 5 for the last column.
        let fitted = (longest(|r| &r.version) + 2).max(9);
        if 8 + name + version + 5 > w {
            name = name.min(w.saturating_sub(8 + fitted + 5)).max(16);
            return lines(rows, name, fitted);
        }
    }
    lines(rows, name, version);
}

fn lines(rows: &[&Row], name: usize, version: usize) {
    println!(
        "{:<8}{:<name$}{:<version$}KAIKA",
        "SOURCE", "NAME", "VERSION"
    );
    for r in rows {
        let mut n = r.name.clone();
        if n.chars().count() + 1 > name {
            n = n.chars().take(name - 2).collect::<String>() + "…";
        }
        let line = format!(
            "{:<8}{n:<name$}{:<version$}{}",
            r.source,
            r.version,
            if r.managed { "yes" } else { "" }
        );
        println!("{}", line.trim_end());
    }
}

fn grouped(ctx: &Ctx, known: &Known, wanted: &str, all: bool, width: usize) -> KResult {
    let rows = &known.rows;
    let items = items(rows);
    let decider = ctx.cfg.group_with_ai_enabled().then_some(ctx.decider);
    let assigned = groups::assign(&ctx.dirs, decider, &items);
    let of = assigned.groups;
    // A saved answer has a refresh on its way already, and that groups too.
    if assigned.pending > 0 && known.as_of.is_none() {
        saved::refresh_later(ctx);
    }
    // Group rows in a single O(N) pass.
    let mut by_group: HashMap<&str, Vec<&Row>> = HashMap::new();
    for (r, g) in rows.iter().zip(&of) {
        by_group.entry(g).or_default().push(r);
    }
    for v in by_group.values_mut() {
        v.sort_by_key(|r| r.name.to_lowercase());
    }
    if !wanted.is_empty() {
        let w = crate::select::norm(wanted);
        let found: Vec<&str> = groups::order()
            .into_iter()
            .filter(|g| {
                crate::select::norm(g).contains(&w)
                    && by_group.get(g).is_some_and(|v| !v.is_empty())
            })
            .collect();
        if found.is_empty() {
            let hint = if assigned.pending > 0 {
                "new items are still being grouped; try again in a moment"
            } else {
                "see `kaika list`"
            };
            return Err(KErr::fail(format!("no group called '{wanted}' ({hint})")));
        }
        for g in found {
            step(ctx, g);
            if let Some(m) = by_group.get(g) {
                table(m, Some(width));
            }
        }
        return Ok(());
    }
    let mut folded = vec![];
    for g in groups::order() {
        let Some(m) = by_group.get(g) else {
            continue;
        };
        if m.is_empty() {
            continue;
        }
        if groups::folded(g) && !all {
            folded.push(format!("{g} ({})", m.len()));
            continue;
        }
        let mut counts: HashMap<&str, usize> = HashMap::with_capacity(m.len());
        for r in m {
            *counts.entry(r.name.as_str()).or_insert(0) += 1;
        }
        let names: Vec<String> = m
            .iter()
            .map(|r| {
                if counts.get(r.name.as_str()).copied().unwrap_or(0) > 1 {
                    format!("{} ({})", r.name, r.source)
                } else {
                    r.name.clone()
                }
            })
            .collect();
        step(ctx, &format!("{g} ({})", m.len()));
        print!("{}", ui::columns(&names, width));
    }
    if !folded.is_empty() {
        step(ctx, "Folded");
        print!("{}", ui::columns(&folded, width));
    }
    let waiting: Vec<String> = rows
        .iter()
        .filter(|r| r.waiting)
        .map(|r| r.name.clone())
        .collect();
    if !waiting.is_empty() {
        step(ctx, &format!("Needs adopting ({})", waiting.len()));
        print!("{}", ui::columns(&waiting, width));
        say(
            ctx,
            "`kaika adopt <name>` or `kaika adopt --all` takes them in.",
        );
    }
    say(
        ctx,
        "\n`kaika list <group>` shows versions and sources, `kaika list --all` opens every group.",
    );
    if let Some(why) = assigned.why {
        say(ctx, &format!("Grouped by source only: {why}"));
    } else if assigned.pending > 0 {
        let items = match assigned.pending {
            1 => "1 new item in the background; it moves".into(),
            n => format!("{n} new items in the background; they move"),
        };
        say(ctx, &format!("Grouping {items} into place next time."));
    }
    Ok(())
}

/// The rows as grouping knows them: source and name.
pub(super) fn items(rows: &[Row]) -> Vec<(String, String)> {
    rows.iter()
        .map(|r| (r.source.clone(), r.name.clone()))
        .collect()
}

/// The one installed package in `rows` that `raw` (`name` or `source:name`) names; an error when none or several do.
pub(super) fn find_in_rows(rows: &[Row], raw: &str) -> KResult<Row> {
    let t = select::parse_target(raw).map_err(KErr::usage)?;
    let mut found: Vec<Row> = rows
        .iter()
        .filter(|r| {
            r.name.eq_ignore_ascii_case(&t.name)
                && t.source.as_deref().is_none_or(|s| s == r.source)
        })
        .cloned()
        .collect();
    match found.len() {
        0 => Err(KErr::fail(format!(
            "'{}' is not installed (see `kaika list`)",
            t.name
        ))),
        1 => Ok(found.remove(0)),
        _ => Err(KErr::usage(format!(
            "'{}' is installed from several sources ({}); use source:name",
            t.name,
            found
                .iter()
                .map(|r| r.source.clone())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_apps_not_owned_by_a_cask() {
        let t = tempfile::tempdir().unwrap();
        for n in ["Zen.app", "Safari.app", "notes.txt"] {
            std::fs::create_dir(t.path().join(n)).unwrap();
        }
        let owned: HashSet<String> = [norm("zen")].into();
        assert_eq!(unowned_apps(t.path(), &owned), vec!["Safari"]);
    }

    #[test]
    fn missing_directory_is_empty() {
        assert!(unowned_apps(Path::new("/definitely/not/here"), &HashSet::new()).is_empty());
    }

    #[test]
    fn managed_tool_target_distinguishes_package_managers_from_standalone_tools() {
        let dirs = crate::paths::Dirs::from_lookup(|k| match k {
            "HOME" => Some("/Users/me".into()),
            _ => None,
        });
        let brew = Path::new("/opt/homebrew");
        for managed in [
            "/opt/homebrew/Cellar/ripgrep/14/bin/rg",
            "/opt/homebrew/Caskroom/foo/1.0/foo",
            "/opt/homebrew/opt/python/bin/python3",
            "/usr/local/Cellar/jq/1.7/bin/jq",
            "/Users/me/.cargo/bin/bat",
            "/Users/me/.local/share/uv/tools/ruff/bin/ruff",
            "/opt/homebrew/lib/node_modules/typescript/bin/tsc",
            "/Users/me/.kaika/packages/sine/1.0/sine",
        ] {
            assert!(
                is_managed_tool_target(Path::new(managed), &dirs, brew),
                "expected managed: {managed}"
            );
        }
        assert!(!is_managed_tool_target(
            Path::new("/Users/me/scripts/mytool"),
            &dirs,
            brew
        ));
    }
}
