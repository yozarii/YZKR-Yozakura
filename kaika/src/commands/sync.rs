//! `kaika export` and `kaika sync`: snapshot managed packages and rules as TOML, and sync another Mac from it.

use super::install;
use super::rows::{Scan, live_rows, rows_from};
use super::run::run_plan;
use super::{Ctx, KErr, KResult, say};
use crate::cli::Act;
use crate::manifest::Manifest;
use crate::paths::write_atomic;
use crate::rules::Rules;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
struct Snapshot {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    packages: Vec<String>,
    #[serde(default, skip_serializing_if = "is_empty_rules")]
    rules: Rules,
}

fn is_empty_rules(r: &Rules) -> bool {
    r.hidden.is_empty() && r.pinned.is_empty() && r.blocked.is_empty()
}

/// `kaika export [-o <file>]`: export managed packages and rules as clean TOML.
pub(super) fn export(ctx: &Ctx, output: Option<&Path>) -> KResult {
    let m = Manifest::load(&ctx.dirs)?;
    let rules = Rules::load(&ctx.dirs)?;
    let mut packages: Vec<String> = m
        .packages
        .iter()
        .filter(|e| e.source != "system")
        .map(|e| format!("{}:{}", e.source, e.name))
        .collect();
    packages.sort();
    packages.dedup();
    let snap = Snapshot { packages, rules };
    let text = toml::to_string_pretty(&snap).map_err(anyhow::Error::from)?;
    if let Some(path) = output {
        write_atomic(path, text.as_bytes()).map_err(anyhow::Error::from)?;
        if ctx.json {
            println!(
                "{}",
                json!({ "written": path.display().to_string(), "packages": snap.packages.len() })
            );
        } else {
            say(
                ctx,
                &format!(
                    "exported {} packages to {}",
                    snap.packages.len(),
                    path.display()
                ),
            );
        }
    } else if ctx.json {
        println!(
            "{}",
            serde_json::to_string(&snap).map_err(anyhow::Error::from)?
        );
    } else {
        print!("{text}");
    }
    Ok(())
}

/// `kaika sync <file>`: plan installing any missing packages from an export file via normal `Plan` + confirmation.
pub(super) fn sync(ctx: &Ctx, file: &Path, act: Act, scanned: Option<Scan>) -> KResult {
    let text = std::fs::read_to_string(file)
        .map_err(|e| KErr::fail(format!("could not read {}: {e}", file.display())))?;
    let snap: Snapshot = toml::from_str(&text)
        .map_err(|e| KErr::fail(format!("invalid snapshot {}: {e}", file.display())))?;
    let rows = match scanned {
        Some(s) => rows_from(ctx, &s)?,
        None => live_rows(ctx)?,
    };
    let missing: Vec<String> = snap
        .packages
        .iter()
        .filter(|spec| {
            let (src, name) = spec.split_once(':').unwrap_or(("", spec));
            !rows
                .iter()
                .any(|r| r.name.eq_ignore_ascii_case(name) && (src.is_empty() || r.source == src))
        })
        .cloned()
        .collect();
    if missing.is_empty() {
        if ctx.json {
            println!(
                "{}",
                json!({ "title": format!("sync {}", file.display()), "actions": [], "warnings": [], "done": [], "ok": true })
            );
        } else {
            say(ctx, "everything in the snapshot is already installed");
        }
        return Ok(());
    }
    let plan = install::build_plan(
        ctx,
        &missing,
        act,
        Some(format!(
            "sync {} ({} missing)",
            file.display(),
            missing.len()
        )),
    )?;
    run_plan(ctx, plan, act)?;
    Ok(())
}
