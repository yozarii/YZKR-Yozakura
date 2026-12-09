//! `kaika rename <old> <new>`: give a vendor-installed app another name in kaika. The name is only kaika's own label
//! (older installs took it from a download host), so everything that refers to it moves with it: the manifest entry,
//! the app's recipe, the hide/pin/block lists, its group and its place in the news ledger.

use super::{Ctx, KErr, KResult, say};
use crate::manifest::Manifest;
use crate::recipe;
use crate::rules::{Rules, names};
use crate::select;
use serde_json::json;
use std::collections::BTreeSet;

/// `list` with every entry that names `direct:old` rewritten to name `new`, in the form it was written in.
fn renamed(list: &BTreeSet<String>, old: &str, new: &str) -> BTreeSet<String> {
    list.iter()
        .map(|e| {
            if names(e, "direct", old) {
                match e.split_once(':') {
                    Some((s, _)) => format!("{s}:{new}"),
                    None => new.to_string(),
                }
            } else {
                e.clone()
            }
        })
        .collect()
}

fn usable(new: &str) -> bool {
    !new.trim().is_empty()
        && new == new.trim()
        && !new.starts_with('.')
        && !new.contains(['/', '\\', ':'])
        && !new.chars().any(char::is_control)
}

pub(super) fn rename(ctx: &Ctx, old: &str, new: &str) -> KResult {
    let _held = super::lock::wait(ctx)?;
    let target = select::parse_target(old).map_err(KErr::usage)?;
    let mut m = Manifest::load(&ctx.dirs)?;
    let found: Vec<String> = m
        .packages
        .iter()
        .filter(|e| {
            e.source == "direct"
                && e.name.eq_ignore_ascii_case(&target.name)
                && target.source.as_deref().is_none_or(|s| s == "direct")
        })
        .map(|e| e.name.clone())
        .collect();
    let Some(old) = found.first().cloned() else {
        return Err(KErr::fail(format!(
            "'{}' is not an app kaika installed from a vendor download; only those can be renamed",
            target.name
        )));
    };
    if !usable(new) {
        return Err(KErr::usage(format!("'{new}' is not usable as a name")));
    }
    if m.packages
        .iter()
        .any(|e| e.source == "direct" && e.name.eq_ignore_ascii_case(new) && e.name != old)
    {
        return Err(KErr::fail(format!("'{new}' is already taken")));
    }
    let entry = m.get("direct", &old).cloned().expect("found above");
    if !entry.path.ends_with(".app") {
        return Err(KErr::fail(format!(
            "{old} is a command-line program, whose files are kept under its name; reinstall it under the new name instead"
        )));
    }
    // A recipe is found by the app's name: a learned one moves with it, a built-in one cannot.
    let learned = recipe::learned_files(&ctx.dirs)
        .into_iter()
        .filter_map(|(_, r)| r.ok())
        .find(|r| r.name.eq_ignore_ascii_case(&old));
    if learned.is_none() && recipe::find(&ctx.dirs, &old).is_some() {
        return Err(KErr::fail(format!(
            "{old} follows a recipe that ships with kaika, which is found by that name; it cannot be renamed"
        )));
    }

    if let Some(mut r) = learned {
        recipe::remove_learned(&ctx.dirs, &old)?;
        r.name = new.to_string();
        recipe::save_learned(&ctx.dirs, &r)?;
    }
    let e = m
        .packages
        .iter_mut()
        .find(|e| e.source == "direct" && e.name == old)
        .expect("found above");
    e.name = new.to_string();
    if e.recipe_source()
        .is_some_and(|t| t.eq_ignore_ascii_case(&old))
    {
        e.update_source = format!("recipe:{new}");
    }
    m.save()?;

    let mut rules = Rules::load(&ctx.dirs)?;
    rules.hidden = renamed(&rules.hidden, &old, new);
    rules.pinned = renamed(&rules.pinned, &old, new);
    rules.blocked = renamed(&rules.blocked, &old, new);
    rules.save(&ctx.dirs)?;
    crate::groups::rename(&ctx.dirs, "direct", &old, new);
    super::news::rename(ctx, "direct", &old, new);

    say(ctx, &format!("renamed direct:{old} to direct:{new}"));
    if ctx.json {
        println!("{}", json!({ "renamed": { "from": old, "to": new } }));
    }
    Ok(())
}
