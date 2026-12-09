//! `kaika refresh`: what runs in the background, started by the watching job or by a command that answered from what
//! was saved. It looks at what is installed, saves it, asks for the groups of new items and checks for updates.

use super::outdated::current_updates;
use super::rows::{items, rows_from};
use super::{Ctx, KResult, additions, adopt, lock, news, saved, status};
use crate::groups;
use crate::net;
use crate::rules::Rules;

pub(super) fn refresh(ctx: &Ctx) -> KResult {
    let rows = {
        // Whatever is changing things finishes first, so what is saved is what it left behind.
        let _held = lock::wait(ctx)?;
        additions::keep_up(ctx);
        let scanned = adopt::adopt(ctx)?;
        saved::keep_scan(ctx, &scanned);
        let rows = rows_from(ctx, &scanned)?;
        status::keep(ctx, &rows)?;
        news::announce(ctx, &rows, &Rules::load(&ctx.dirs)?);
        rows
    };
    // What follows asks the network and takes a while; one at a time is enough.
    let Some(_alone) = lock::background(ctx)? else {
        return Ok(());
    };
    if ctx.cfg.group_with_ai_enabled() {
        let items = items(&rows);
        if groups::assign(&ctx.dirs, Some(ctx.decider), &items).pending > 0 {
            groups::learn(&ctx.dirs, ctx.decider, &items);
        }
    }
    if saved::watching(ctx)
        && saved::updates(ctx).is_none_or(|u| u.due())
        && net::online_with_check(ctx.r, ctx.cfg.offline_check_enabled())
    {
        let (updates, warnings) = current_updates(ctx, &rows)?;
        saved::keep_updates(ctx, &updates, &warnings);
        status::keep(ctx, &rows)?;
    }
    Ok(())
}
