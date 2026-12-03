//! The program inside ~/Applications/Terminal.app, so that Spotlight finds this terminal. It only asks
//! macOS for Ghostty: a window comes forward, or opens if Ghostty has none.

use std::os::unix::process::CommandExt;
use std::process::Command;

fn main() {
    let error = Command::new("/usr/bin/open").args(["-a", "Ghostty"]).exec();
    eprintln!("yzkr-term: {error}");
    std::process::exit(1);
}
