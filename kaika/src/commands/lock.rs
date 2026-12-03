//! One kaika changes the records at a time: a lock on `~/.kaika/lock`, which the system drops when the process ends.

use super::{Ctx, KResult, say};
use anyhow::Context;
use std::fs::{File, TryLockError};

fn open(ctx: &Ctx) -> anyhow::Result<File> {
    std::fs::create_dir_all(&ctx.dirs.root)?;
    let path = ctx.dirs.root.join("lock");
    File::options()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))
}

/// The lock if nobody holds it.
pub(super) fn free(ctx: &Ctx) -> KResult<Option<File>> {
    let file = open(ctx)?;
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
    let file = open(ctx)?;
    file.lock().map_err(anyhow::Error::from)?;
    Ok(file)
}
