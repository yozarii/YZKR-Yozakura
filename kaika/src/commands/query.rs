//! Read-only lookups: `kaika search` and `kaika info`.

use super::rows::{Row, Scan, live_rows, rows_from};
use super::{Ctx, KErr, KResult, say};
use crate::backend::{self, Candidate};
use crate::manifest::{Entry, Manifest};
use crate::recipe::{self, Recipe};
use crate::select;

/// Every backend's hits for the query (in parallel), and the recipes whose name or description contains it.
pub(super) fn search(ctx: &Ctx, query: &str) -> KResult {
    let backends = backend::available(ctx.r);
    let r = ctx.r;
    let mut hits: Vec<Candidate> = std::thread::scope(|s| {
        let handles: Vec<_> = backends
            .iter()
            .map(|b| s.spawn(move || b.search(r, query)))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    let q = query.to_lowercase();
    for rec in recipe::all(&ctx.dirs) {
        if rec.name.to_lowercase().contains(&q) || rec.description.to_lowercase().contains(&q) {
            hits.push(Candidate {
                source: "direct".into(),
                name: rec.name,
                reference: String::new(),
                desc: rec.description,
            });
        }
    }
    if hits.is_empty() {
        return Err(KErr::fail(format!("no results for '{query}'")));
    }
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string(&hits).map_err(anyhow::Error::from)?
        );
    } else if ctx.quiet {
        for h in hits {
            println!("{}:{}", h.source, h.name);
        }
    } else {
        for h in hits {
            println!("{:<28}{}", format!("{}:{}", h.source, h.name), h.desc);
        }
    }
    Ok(())
}

/// What kaika knows about a name: the installed package(s), the manifest entry, the recipe; or, for a name that is
/// not installed, the backends that carry it.
pub(super) fn info(ctx: &Ctx, name: &str, scanned: Option<Scan>) -> KResult {
    let all_rows = match scanned {
        Some(s) => rows_from(ctx, &s)?,
        None => live_rows(ctx)?,
    };
    let rows: Vec<Row> = all_rows
        .into_iter()
        .filter(|r| r.name.eq_ignore_ascii_case(name))
        .collect();
    let m = Manifest::load(&ctx.dirs)?;
    let rec = recipe::find(&ctx.dirs, name);
    if rows.is_empty() && rec.is_none() {
        return available_elsewhere(ctx, name);
    }
    if ctx.json {
        let entries: Vec<&Entry> = m.find_name(name);
        println!(
            "{}",
            serde_json::json!({ "installed": rows, "manifest": entries, "recipe": rec })
        );
        return Ok(());
    }
    for r in &rows {
        print_installed(ctx, r, &m);
    }
    if let Some(rec) = rec {
        print_recipe(ctx, &rec);
    }
    Ok(())
}

/// A name that is not installed and has no recipe: which backends carry it, if any (queried in parallel).
fn available_elsewhere(ctx: &Ctx, name: &str) -> KResult {
    let backends = backend::available(ctx.r);
    let r = ctx.r;
    let order = ctx.cfg.order();
    let hits: Vec<Candidate> = std::thread::scope(|s| {
        let handles: Vec<_> = backends
            .iter()
            .map(|b| {
                let order = &order;
                s.spawn(move || select::exact(name, &b.search(r, name), order))
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    if hits.is_empty() {
        return Err(KErr::fail(format!("nothing known about '{name}'")));
    }
    if ctx.json {
        println!(
            "{}",
            serde_json::json!({ "installed": [], "manifest": [], "recipe": null, "available": hits })
        );
        return Ok(());
    }
    for h in hits {
        say(
            ctx,
            &format!("{}:{}  available, not installed", h.source, h.name),
        );
    }
    Ok(())
}

fn print_installed(ctx: &Ctx, r: &Row, m: &Manifest) {
    if ctx.quiet {
        println!("{}:{} {}", r.source, r.name, r.version);
        return;
    }
    println!(
        "{}:{}  version {}  {}",
        r.source,
        r.name,
        if r.version.is_empty() {
            "unknown"
        } else {
            &r.version
        },
        if r.managed {
            "managed by kaika"
        } else {
            "not in the manifest"
        }
    );
    let Some(e) = m.get(&r.source, &r.name) else {
        return;
    };
    for (label, value) in [
        ("path:      ", &e.path),
        ("team id:   ", &e.team_id),
        ("updates:   ", &e.update_source),
        ("found by:  ", &e.resolved_by),
    ] {
        if !value.is_empty() {
            println!("  {label}{value}");
        }
    }
}

fn print_recipe(ctx: &Ctx, rec: &Recipe) {
    if ctx.quiet {
        println!("direct:{}", rec.name);
        return;
    }
    println!(
        "recipe: {}{}",
        rec.name,
        if rec.description.is_empty() {
            String::new()
        } else {
            format!(" ({})", rec.description)
        }
    );
}
