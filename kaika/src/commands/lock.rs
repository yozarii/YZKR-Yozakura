//! One kaika changes the records at a time: a lock on `~/.kaika/lock`, which the system drops when the process ends.

use super::{Ctx, KResult, say};
use anyhow::Context;
use std::fs::{File, TryLockError};

fn open(ctx: &Ctx, name: &str) -> anyhow::Result<File> {
    std::fs::create_dir_all(&ctx.dirs.root)?;
    let path = ctx.dirs.root.join(name);
    File::options()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))
}

/// The lock if nobody holds it.
pub(super) fn free(ctx: &Ctx) -> KResult<Option<File>> {
    held_by_nobody(open(ctx, "lock")?)
}

/// The lock of the slow background work, which changes none of the records, if nobody holds it.
pub(super) fn background(ctx: &Ctx) -> KResult<Option<File>> {
    held_by_nobody(open(ctx, "refresh.lock")?)
}

fn held_by_nobody(file: File) -> KResult<Option<File>> {
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(anyhow::Error::from(e).into()),
    }
}

/// The lock, after waiting for whoever holds it.
pub(super) fn wait(ctx: &Ctx) -> KResult<File> {
    if let Some(file) = free(ctx)? {
        return Ok(file);
    }
    say(ctx, "waiting for another kaika to finish");
    let file = open(ctx, "lock")?;
    file.lock().map_err(anyhow::Error::from)?;
    Ok(file)
}
