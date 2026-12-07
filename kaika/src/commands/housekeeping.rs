//! `kaika doctor`, `kaika cleanup` and `kaika config`: looking after kaika itself.

use super::schedule::{self, LABEL, WATCH_LABEL, agent_path, watch_path};
use super::{Ctx, KErr, KResult, saved, say};
use crate::backend;
use crate::config::KEYS;
use crate::manifest::Manifest;
use crate::recipe;
use crate::render;
use crate::rules::Rules;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs::File;
use std::path::Path;

/// One line of `doctor` output: a label in a fixed-width column, then the text.
fn line(ctx: &Ctx, label: &str, text: impl Display) {
    if !ctx.quiet && !ctx.json {
        println!("{label:<8}{text}");
    }
}

/// Remove a lock file if it exists and no process currently holds a lock on it.
fn clean_stale_lock(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    let Ok(f) = File::options().read(true).write(true).open(path) else {
        return false;
    };
    if f.try_lock().is_ok() {
        drop(f);
        return std::fs::remove_file(path).is_ok();
    }
    false
}

/// Check this machine: backends present, state & config files readable, launchd agents, and Gemini decision layer.
/// With `--fix`, cleans stale locks/corrupt caches and reloads any unloaded LaunchAgents.
pub(super) fn doctor(ctx: &Ctx, fix: bool) -> KResult {
    let mut problems: Vec<String> = vec![];
    let mut fixed: Vec<String> = vec![];

    line(ctx, "kaika", env!("CARGO_PKG_VERSION"));
    let mut backend_json = Map::new();
    for b in backend::all() {
        let ok = ctx.r.exists(b.tool());
        backend_json.insert(b.id().into(), json!({ "ok": ok, "tool": b.tool() }));
        line(
            ctx,
            b.id(),
            if ok {
                format!("ok ({} found)", b.tool())
            } else {
                format!("missing ({} not on PATH)", b.tool())
            },
        );
        if b.id() == "mas" {
            line(
                ctx,
                "",
                if ok {
                    "uses the Apple ID signed in to the App Store app; kaika never handles it"
                } else {
                    "App Store apps need it: kaika install mas, then sign in to the App Store app"
                },
            );
        }
    }
    line(ctx, "home", ctx.dirs.root.display());
    let on_path = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d == ctx.dirs.bin));
    if ctx.dirs.bin.exists() && !on_path {
        line(
            ctx,
            "bin",
            format!(
                "{} is not on PATH; add it to use the command-line tools kaika installs",
                ctx.dirs.bin.display()
            ),
        );
    }

    // Validate kaika.toml
    let config_json = match &ctx.cfg_err {
        None => {
            line(ctx, "config", "ok");
            json!({ "ok": true })
        }
        Some(err) => {
            line(ctx, "config", format!("error: {err}"));
            problems.push(format!("kaika.toml: {err}"));
            json!({ "ok": false, "error": err })
        }
    };

    // Validate manifest.toml
    let manifest_json = match Manifest::load(&ctx.dirs) {
        Ok(m) => {
            line(ctx, "state", format!("ok ({} packages)", m.packages.len()));
            json!({ "ok": true, "packages": m.packages.len() })
        }
        Err(e) => {
            let msg = format!("{e:#}");
            line(ctx, "state", format!("error: {msg}"));
            problems.push(format!("manifest.toml: {msg}"));
            json!({ "ok": false, "error": msg })
        }
    };

    // Validate rules.toml
    let rules_json = match Rules::load(&ctx.dirs) {
        Ok(r) => {
            let count = r.hidden.len() + r.pinned.len() + r.blocked.len();
            if count > 0 {
                line(
                    ctx,
                    "rules",
                    format!(
                        "ok ({} hidden, {} pinned, {} blocked)",
                        r.hidden.len(),
                        r.pinned.len(),
                        r.blocked.len()
                    ),
                );
            }
            json!({ "ok": true, "hidden": r.hidden.len(), "pinned": r.pinned.len(), "blocked": r.blocked.len() })
        }
        Err(e) => {
            let msg = format!("{e:#}");
            line(ctx, "rules", format!("error: {msg}"));
            problems.push(format!("rules.toml: {msg}"));
            json!({ "ok": false, "error": msg })
        }
    };

    // Validate groups.toml (optional file)
    let groups_path = ctx.dirs.root.join("groups.toml");
    let groups_json = if groups_path.exists() {
        match std::fs::read_to_string(&groups_path)
            .ok()
            .and_then(|t| toml::from_str::<BTreeMap<String, String>>(&t).ok())
        {
            Some(g) => json!({ "ok": true, "entries": g.len() }),
            None => {
                let msg = format!("corrupt {}", groups_path.display());
                line(ctx, "groups", format!("error: {msg}"));
                if fix && std::fs::remove_file(&groups_path).is_ok() {
                    fixed.push("removed corrupt groups.toml".into());
                    json!({ "ok": true, "fixed": true })
                } else {
                    problems.push(msg.clone());
                    json!({ "ok": false, "error": msg })
                }
            }
        }
    } else {
        json!({ "ok": true, "entries": 0 })
    };

    // Validate learned/user recipes
    let learned = recipe::learned_files(&ctx.dirs);
    let mut bad_recipes = vec![];
    for (path, res) in &learned {
        if let Err(e) = res {
            bad_recipes.push(format!("{}: {e:#}", path.display()));
        }
    }
    let recipes_json = if bad_recipes.is_empty() {
        if !learned.is_empty() {
            line(
                ctx,
                "recipes",
                format!("ok ({} user/learned)", learned.len()),
            );
        }
        json!({ "ok": true, "learned": learned.len() })
    } else {
        for err in &bad_recipes {
            line(ctx, "recipes", format!("error: {err}"));
            problems.push(format!("recipe: {err}"));
        }
        json!({ "ok": false, "errors": bad_recipes })
    };

    let browser_path = render::browser();
    match &browser_path {
        Some(b) => line(
            ctx,
            "browser",
            format!(
                "{} (only for vendor pages that need JavaScript; headless, no window)",
                b.display()
            ),
        ),
        None => line(
            ctx,
            "browser",
            "none found: vendor pages that need JavaScript cannot be read (install Chrome, Brave, Edge or Chromium)",
        ),
    }

    // LaunchAgents status
    let has_upgrade = agent_path(ctx).exists();
    let has_watch = watch_path(ctx).exists();
    let mut upgrade_loaded = has_upgrade && schedule::is_loaded(ctx, LABEL);
    let mut watch_loaded = has_watch && schedule::is_loaded(ctx, WATCH_LABEL);
    if fix {
        for lock_name in ["lock", "refresh.lock"] {
            if clean_stale_lock(&ctx.dirs.root.join(lock_name)) {
                fixed.push(format!("removed stale {lock_name}"));
            }
        }
        for name in saved::clean_corrupt(ctx) {
            fixed.push(format!("removed corrupt {name}"));
        }
        let grp_err = ctx.dirs.root.join("groups.error");
        if grp_err.exists() && std::fs::remove_file(&grp_err).is_ok() {
            fixed.push("cleared groups.error".into());
        }
        if has_watch && !watch_loaded && schedule::reload(ctx, WATCH_LABEL).unwrap_or(false) {
            watch_loaded = true;
            fixed.push(format!("reloaded {WATCH_LABEL}"));
        }
        if has_upgrade && !upgrade_loaded && schedule::reload(ctx, LABEL).unwrap_or(false) {
            upgrade_loaded = true;
            fixed.push(format!("reloaded {LABEL}"));
        }
    }
    let schedule_text = if has_upgrade {
        if upgrade_loaded && (!has_watch || watch_loaded) {
            "daily update check scheduled (kaika schedule status)"
        } else {
            "daily update check scheduled, agent not loaded (run `kaika doctor --fix` or `kaika schedule on`)"
        }
    } else {
        "not scheduled (kaika schedule on)"
    };
    line(ctx, "upgrade", schedule_text);

    let models_json = print_models(ctx);

    if fix && !fixed.is_empty() {
        for item in &fixed {
            line(ctx, "fixed", item);
        }
    }

    if ctx.json {
        println!(
            "{}",
            json!({
                "version": env!("CARGO_PKG_VERSION"),
                "home": ctx.dirs.root.display().to_string(),
                "bin_on_path": on_path,
                "backends": Value::Object(backend_json),
                "config": config_json,
                "state": manifest_json,
                "rules": rules_json,
                "groups": groups_json,
                "recipes": recipes_json,
                "browser": browser_path.map(|p| p.display().to_string()),
                "schedule": {
                    "scheduled": has_upgrade,
                    "watching": has_watch,
                    "upgrade_loaded": upgrade_loaded,
                    "watch_loaded": watch_loaded,
                },
                "models": models_json,
                "fixed": fixed,
                "problems": problems,
                "ok": problems.is_empty(),
            })
        );
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(KErr::fail("doctor found problems"))
    }
}

/// The decision layer's state. Reports only: nothing is started or called.
fn print_models(ctx: &Ctx) -> Value {
    if !ctx.cfg.models_enabled() {
        line(
            ctx,
            "models",
            "off (no model decisions, no web discovery of vendor downloads)",
        );
        return json!({ "enabled": false, "configured": false });
    }
    let configured = crate::gemini::KeySource::new(
        &ctx.dirs,
        ctx.cfg.key_command.as_deref(),
        ctx.cfg.key_store.as_deref() == Some("keychain"),
    )
    .configured();
    if configured {
        line(
            ctx,
            "models",
            format!(
                "Gemini API ({} first, {} as second opinion)",
                crate::gemini::DECIDER_MODEL,
                crate::gemini::FLASH_MODEL
            ),
        );
        json!({
            "enabled": true,
            "configured": true,
            "decider": crate::gemini::DECIDER_MODEL,
            "flash": crate::gemini::FLASH_MODEL,
        })
    } else {
        line(
            ctx,
            "models",
            "no Gemini key configured (free at aistudio.google.com/api-keys; run `kaika setup`)",
        );
        json!({ "enabled": true, "configured": false })
    }
}

/// Bytes under a folder (symlinks are counted as themselves, never followed).
fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else {
        return 0;
    };
    rd.filter_map(|e| e.ok())
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// Remove old downloads, staging folders and mount points from the cache. Fails (exit 1) if something stays.
pub(super) fn cleanup(ctx: &Ctx, dry_run: bool) -> KResult {
    let mut total = 0;
    let mut failed = vec![];
    let mut paths = vec![];
    for sub in ["downloads", "stage", "mnt"] {
        let p = ctx.dirs.cache.join(sub);
        let size = dir_size(&p);
        total += size;
        if size > 0 || p.exists() {
            paths.push(json!({ "path": p.display().to_string(), "bytes": size }));
            if dry_run {
                say(ctx, &format!("would remove {} ({size} bytes)", p.display()));
            } else if let Err(e) = std::fs::remove_dir_all(&p) {
                failed.push(format!("{}: {e}", p.display()));
            }
        }
    }
    if !failed.is_empty() {
        return Err(KErr::fail(format!(
            "could not remove {}",
            failed.join("; ")
        )));
    }
    if ctx.json {
        println!(
            "{}",
            json!({ "dry_run": dry_run, "bytes": total, "paths": paths })
        );
    } else {
        say(
            ctx,
            &format!(
                "{} {total} bytes",
                if dry_run { "would free" } else { "freed" }
            ),
        );
    }
    Ok(())
}

/// `config`, `config get KEY`, `config set KEY VALUE`, `config path`.
pub(super) fn config(ctx: &Ctx, args: &[String]) -> KResult {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    if a.as_slice() == ["path"] {
        let p = ctx.dirs.root.join("kaika.toml");
        if ctx.json {
            println!("{}", json!({ "path": p.display().to_string() }));
        } else {
            println!("{}", p.display());
        }
        return Ok(());
    }
    if let Some(err) = &ctx.cfg_err {
        return Err(KErr::fail(format!(
            "config file is invalid ({err}); fix or remove {}",
            ctx.dirs.root.join("kaika.toml").display()
        )));
    }
    match a.as_slice() {
        [] => {
            if ctx.json {
                let mut map = Map::new();
                for k in KEYS {
                    map.insert(k.into(), json!(ctx.cfg.get(k)?));
                }
                println!("{}", Value::Object(map));
            } else if !ctx.quiet {
                for k in KEYS {
                    println!("{k} = {}", ctx.cfg.get(k)?);
                }
            }
            Ok(())
        }
        ["get", k] => {
            let val = ctx.cfg.get(k)?;
            if ctx.json {
                println!("{}", json!({ "key": k, "value": val }));
            } else {
                println!("{val}");
            }
            Ok(())
        }
        ["set", k, v] => {
            let mut c = ctx.cfg.clone();
            c.set(k, v)?;
            c.save(&ctx.dirs)?;
            if ctx.json {
                println!("{}", json!({ "key": k, "value": c.get(k)? }));
            }
            Ok(())
        }
        _ => Err(KErr::usage(
            "usage: kaika config [get KEY | set KEY VALUE | path]",
        )),
    }
}
