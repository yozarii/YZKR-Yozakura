//! What was added to an app after it shipped (a mod loader's start-up files, for one) is lost when an update replaces
//! the app, and whatever depends on it quietly stops loading. kaika keeps a copy and puts it back.
//!
//! macOS can tell which files those are: an app's signature seals what it shipped with, and `codesign` names anything
//! else as `file added`. The copies are kept in `~/.kaika/additions/<bundle id>/`. Taking the files out again while
//! the app stays the same (an uninstaller, or by hand) also drops the copy.

use super::check::bundles;
use super::{Ctx, say};
use crate::paths::{InfoPlist, write_atomic};
use crate::runner::{Runner, argv};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Loaders add small text files; anything bigger or more numerous is something else and is left alone.
const MAX_FILES: usize = 50;
const MAX_BYTES: u64 = 1 << 20;

#[derive(Serialize, Deserialize, Default)]
struct Record {
    /// Which copy of the app the files were seen in: its version and the identity of its `Info.plist`.
    copy: String,
    /// Paths inside the app.
    files: Vec<PathBuf>,
}

/// The files in `app` that its signature does not know, among the ones worth carrying over.
fn added(r: &dyn Runner, app: &Path) -> Vec<PathBuf> {
    let said = r
        .run(&argv(&[
            "codesign",
            "--verify",
            "--verbose=2",
            &app.to_string_lossy(),
        ]))
        .map(|o| format!("{}\n{}", o.stdout, o.stderr))
        .unwrap_or_default();
    said.lines()
        .filter_map(|l| l.strip_prefix("file added: "))
        .filter_map(|p| Path::new(p).strip_prefix(app).ok())
        .filter(|rel| carried(app, rel))
        .map(Path::to_path_buf)
        .collect()
}

/// Only plain, small files under `Contents/Resources`: not programs, caches or what Finder leaves behind.
fn carried(app: &Path, rel: &Path) -> bool {
    let plain = rel.components().all(|c| match c {
        Component::Normal(n) => {
            let n = n.to_string_lossy();
            !n.starts_with('.') && n != "__pycache__"
        }
        _ => false,
    });
    plain
        && rel.starts_with("Contents/Resources")
        && std::fs::symlink_metadata(app.join(rel))
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES && m.mode() & 0o111 == 0)
}

fn copy_into(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::copy(from, to).map(|_| ())
}

/// Bring one app and what is kept for it in line. Returns whether files were put back.
fn sync(r: &dyn Runner, store: &Path, app: &Path) -> Result<bool, String> {
    let info_plist = InfoPlist::read(r, app);
    let id = info_plist.get("CFBundleIdentifier");
    if id.is_empty() || id.starts_with('.') || id.contains('/') || id.starts_with("com.apple.") {
        return Ok(false);
    }
    let Ok(plist) = std::fs::metadata(app.join("Contents/Info.plist")) else {
        return Ok(false);
    };
    let copy = format!("{} {}", info_plist.get("CFBundleVersion"), plist.ino());
    let home = store.join(id);
    let kept: Option<Record> = std::fs::read_to_string(home.join("record.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let mut restored = false;
    // Another copy of the app than the files were seen in: it was updated or reinstalled.
    if let Some(kept) = kept.as_ref().filter(|k| k.copy != copy) {
        for rel in &kept.files {
            let to = app.join(rel);
            if !to.exists() {
                copy_into(&home.join("files").join(rel), &to)
                    .map_err(|e| format!("could not put back {}: {e}", to.display()))?;
                restored = true;
            }
        }
    }
    let files = added(r, app);
    if files.is_empty() || files.len() > MAX_FILES {
        if kept.is_some() {
            let _ = std::fs::remove_dir_all(&home);
        }
        return Ok(restored);
    }
    let fail = |e: std::io::Error| format!("could not keep a copy of what was added: {e}");
    for rel in &files {
        copy_into(&app.join(rel), &home.join("files").join(rel)).map_err(fail)?;
    }
    let record = serde_json::to_string(&Record { copy, files }).map_err(|e| e.to_string())?;
    write_atomic(&home.join("record.json"), record.as_bytes()).map_err(fail)?;
    Ok(restored)
}

/// Keep a copy of what was added to every app, and put back what an update removed. Called around upgrades that
/// touch apps, and by the background job for apps that update themselves.
pub(super) fn keep_up(ctx: &Ctx) {
    let store = ctx.dirs.root.join("additions");
    let r = ctx.r;
    let apps = bundles(ctx);
    if apps.is_empty() {
        return;
    }
    // Checking a signature reads the whole app, so use bounded concurrency (up to 6 worker threads).
    let next = AtomicUsize::new(0);
    let workers = apps.len().min(6);
    let results: Vec<(PathBuf, Result<bool, String>)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let apps = &apps;
                let store = &store;
                let next = &next;
                s.spawn(move || {
                    let mut out = vec![];
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= apps.len() {
                            break;
                        }
                        let a = &apps[i];
                        out.push((a.clone(), sync(r, store, a)));
                    }
                    out
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    for (app, result) in results {
        let name = app.file_stem().unwrap_or_default().to_string_lossy();
        match result {
            Ok(true) => {
                let text = format!(
                    "{name}: put back files its update removed; `kaika restart {name}` loads them"
                );
                say(ctx, &text);
                let _ = r.run(&argv(&["osascript", "-e", &super::outdated::banner(&text)]));
            }
            Ok(false) => {}
            Err(why) => eprintln!("warning: {name}: {why}"),
        }
    }
}
