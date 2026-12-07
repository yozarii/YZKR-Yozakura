//! `kaika recipe [list | show <name> | rm <name>]`: inspect and remove learned recipes in `~/.kaika/recipes/`.

use super::{Ctx, KErr, KResult, say};
use crate::cli::RecipeCmd;
use crate::recipe;
use serde_json::json;

pub(super) fn run(ctx: &Ctx, action: Option<RecipeCmd>) -> KResult {
    match action.unwrap_or(RecipeCmd::List) {
        RecipeCmd::List => list(ctx),
        RecipeCmd::Show { name } => show(ctx, &name),
        RecipeCmd::Rm { name } => remove(ctx, &name),
    }
}

fn list(ctx: &Ctx) -> KResult {
    let embedded = recipe::embedded();
    let learned = recipe::learned_files(&ctx.dirs);
    let mut rows = vec![];
    for r in &embedded {
        let overridden = learned.iter().any(|(_, res)| {
            res.as_ref()
                .is_ok_and(|u| u.name.eq_ignore_ascii_case(&r.name))
        });
        if !overridden {
            rows.push(("embedded", r.name.clone(), r.description.clone()));
        }
    }
    for (path, res) in &learned {
        match res {
            Ok(r) => rows.push(("learned", r.name.clone(), r.description.clone())),
            Err(_) => {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("?")
                    .to_string();
                rows.push((
                    "invalid",
                    stem,
                    format!("parse error in {}", path.display()),
                ));
            }
        }
    }
    rows.sort_by_key(|a| a.1.to_lowercase());
    if ctx.json {
        let items: Vec<_> = rows
            .iter()
            .map(|(kind, name, desc)| json!({ "kind": kind, "name": name, "description": desc }))
            .collect();
        println!(
            "{}",
            serde_json::to_string(&items).map_err(anyhow::Error::from)?
        );
        return Ok(());
    }
    if rows.is_empty() {
        say(ctx, "no recipes found");
        return Ok(());
    }
    for (kind, name, desc) in rows {
        if ctx.quiet {
            println!("{name}");
        } else {
            println!("{kind:<10}{name:<24}{desc}");
        }
    }
    Ok(())
}

fn show(ctx: &Ctx, name: &str) -> KResult {
    let rec = recipe::find(&ctx.dirs, name)
        .ok_or_else(|| KErr::fail(format!("no recipe named '{name}'")))?;
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string(&rec).map_err(anyhow::Error::from)?
        );
    } else {
        print!(
            "{}",
            toml::to_string_pretty(&rec).map_err(anyhow::Error::from)?
        );
    }
    Ok(())
}

fn remove(ctx: &Ctx, name: &str) -> KResult {
    match recipe::remove_learned(&ctx.dirs, name)? {
        Some(path) => {
            if ctx.json {
                println!(
                    "{}",
                    json!({ "removed": name, "path": path.display().to_string() })
                );
            } else {
                say(
                    ctx,
                    &format!("removed recipe {} ({})", name, path.display()),
                );
            }
            Ok(())
        }
        None => {
            if recipe::embedded()
                .iter()
                .any(|r| r.name.eq_ignore_ascii_case(name))
            {
                Err(KErr::fail(format!(
                    "'{name}' is an embedded recipe and cannot be removed"
                )))
            } else {
                Err(KErr::fail(format!(
                    "no learned recipe named '{name}' in {}",
                    ctx.dirs.root.join("recipes").display()
                )))
            }
        }
    }
}
