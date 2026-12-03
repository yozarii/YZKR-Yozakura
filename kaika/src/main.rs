//! The `kaika` binary: parse the command line, build the context, run one command, exit with its code.

use clap::Parser;
use kaika::auto::Auto;
use kaika::cli::Cli;
use kaika::commands::{self, Ctx};
use kaika::config::Config;
use kaika::gemini::{GeminiDecider, KeySource};
use kaika::model::LlamaDecider;
use kaika::paths::Dirs;
use kaika::runner::RealRunner;

/// Homebrew is found even before a shell profile adds it to PATH, for instance right after `kaika setup` installed
/// it. Appended, so whatever is on PATH already comes first.
fn add_homebrew_to_path() {
    let prefix = std::env::var_os("KAIKA_BREW_PREFIX").unwrap_or_else(|| "/opt/homebrew".into());
    let bin = std::path::PathBuf::from(prefix).join("bin");
    let mut path: Vec<_> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if path.contains(&bin) {
        return;
    }
    path.push(bin);
    if let Ok(joined) = std::env::join_paths(path) {
        // SAFETY: called first thing in `main`, before any other thread exists.
        unsafe { std::env::set_var("PATH", joined) };
    }
}

fn main() {
    add_homebrew_to_path();
    let cli = Cli::parse();
    let dirs = Dirs::from_env();
    let cfg = match Config::load(&dirs) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("kaika: {e:#}");
            std::process::exit(1);
        }
    };
    let runner = RealRunner;
    let keys = KeySource::new(
        &dirs,
        cfg.key_command.as_deref(),
        cfg.key_store.as_deref() == Some("keychain"),
    );
    let decider = if keys.configured() {
        Auto::Gemini(GeminiDecider::new(&runner, keys, cfg.models_enabled()))
    } else {
        Auto::Local(LlamaDecider::new(
            &runner,
            dirs.clone(),
            cfg.models_enabled(),
        ))
    };
    let ctx = Ctx {
        dirs,
        r: &runner,
        decider: &decider,
        cfg,
        json: cli.json,
        quiet: cli.quiet,
        verbose: cli.verbose,
    };
    let result = commands::dispatch(&ctx, cli.cmd);
    decider.shutdown(); // std::process::exit skips destructors, so stop the model explicitly
    if let Err(e) = result {
        eprintln!("{}", kaika::ui::fit(&format!("kaika: {}", e.msg)));
        std::process::exit(e.code);
    }
}
