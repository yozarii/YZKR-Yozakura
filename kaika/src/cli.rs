//! Command-line definition. Flags keep their established meanings from brew, apt, npm and uv.

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

/// kaika's command line: the global flags, then one command.
#[derive(Parser)]
#[command(name = "kaika", version, about = "The universal package manager")]
pub struct Cli {
    /// Print less
    #[arg(short = 'q', long, global = true)]
    pub quiet: bool,
    /// Print more
    #[arg(short = 'v', long, global = true)]
    pub verbose: bool,
    /// Machine-readable output
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub cmd: Cmd,
}

/// The flags of commands that change something. `-f` alone never skips the confirmation prompt.
#[derive(Args, Clone, Copy, Debug, Default)]
pub struct Act {
    /// Print the plan and change nothing
    #[arg(short = 'n', long)]
    pub dry_run: bool,
    /// Skip the confirmation prompt
    #[arg(short = 'y', long)]
    pub yes: bool,
    /// Override safety: proceed past failed verification, conflicts or an existing install
    #[arg(short = 'f', long)]
    pub force: bool,
}

/// Subcommands of `kaika recipe`.
#[derive(Subcommand, Debug, Clone)]
pub enum RecipeCmd {
    /// List embedded and learned recipes
    List,
    /// Print the TOML definition of a recipe
    Show { name: String },
    /// Remove a learned or user recipe from ~/.kaika/recipes/
    #[command(visible_alias = "remove")]
    Rm { name: String },
}

/// The three things the user can ask kaika to hold back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Hide,
    Pin,
    Block,
}

/// The commands. Names and flags keep their established meanings from brew, apt, npm and uv.
#[derive(Subcommand)]
pub enum Cmd {
    /// Install packages (name, or source:name to force a backend)
    Install {
        #[arg(required = true)]
        names: Vec<String>,
        #[command(flatten)]
        act: Act,
    },
    /// Remove packages
    #[command(visible_alias = "remove")]
    Uninstall {
        #[arg(required = true)]
        names: Vec<String>,
        /// Also remove the app's support files, caches and preferences
        #[arg(long)]
        zap: bool,
        #[command(flatten)]
        act: Act,
    },
    /// Upgrade the named packages, or everything with --all
    Upgrade {
        names: Vec<String>,
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        act: Act,
    },
    /// Quit running apps, as their own Quit menu does, and open them again; the terminal this runs in stays
    Restart {
        /// Apps to restart, by name
        names: Vec<String>,
        /// Every running app
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        act: Act,
    },
    /// Refresh package indexes
    Update,
    /// Everything installed, in groups; name a group to see it in full
    List {
        /// A group to show, for example `developer`
        group: Vec<String>,
        /// Open every group
        #[arg(long)]
        all: bool,
        /// Ignore saved background results and scan live
        #[arg(long)]
        fresh: bool,
    },
    /// Look again and save the results; the background job and `list` start this
    #[command(hide = true)]
    Refresh,
    /// What is installed, what has updates and what is waiting to be adopted
    Status {
        /// Ignore saved background results and check live
        #[arg(long)]
        fresh: bool,
    },
    /// Take in what was installed without kaika, so that it can upgrade and uninstall it
    Adopt {
        names: Vec<String>,
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        act: Act,
    },
    /// Remove entries from kaika's manifest without uninstalling them
    Unadopt {
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Give an app installed from a vendor download another name
    Rename { old: String, new: String },
    /// Reinstall managed packages via their backend or direct source
    Reinstall {
        #[arg(required = true)]
        names: Vec<String>,
        #[command(flatten)]
        act: Act,
    },
    /// Leave items out of `list` and `status`; without names, show what is hidden
    Hide { names: Vec<String> },
    /// Show hidden items again
    Unhide {
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Keep items at their version: no updates offered or run; without names, show what is pinned
    Pin { names: Vec<String> },
    /// Allow updates of pinned items again
    Unpin {
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Refuse to install or upgrade, and point out when it appears; without names, show what is blocked
    Block { names: Vec<String> },
    /// Lift a block
    Unblock {
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Search every backend and the recipes
    Search { query: String },
    /// Show details for a package
    Info { name: String },
    /// Show packages with newer versions available
    Outdated {
        /// Post a macOS notification when the set of updates changed since the last one (for the daily check); installs nothing
        #[arg(long)]
        notify: bool,
        /// Ignore saved background results and check live
        #[arg(long)]
        fresh: bool,
    },
    /// Inspect or remove recipes in ~/.kaika/recipes/
    Recipe {
        #[command(subcommand)]
        action: Option<RecipeCmd>,
    },
    /// Export a TOML snapshot of managed packages and rules
    Export {
        /// Write snapshot to a file instead of stdout
        #[arg(short = 'o', long)]
        output: Option<PathBuf>,
    },
    /// Plan installing missing packages from an export snapshot
    Sync {
        /// Path to the TOML file produced by `kaika export`
        file: PathBuf,
        #[command(flatten)]
        act: Act,
    },
    /// Check this machine: backends, state, decision layer
    Doctor {
        /// Clean stale locks/corrupt cache files and reload the watcher if needed
        #[arg(long)]
        fix: bool,
    },
    /// Remove old downloads and caches
    Cleanup {
        #[arg(short = 'n', long)]
        dry_run: bool,
    },
    /// Daily update notification, and a watching job that keeps `list`, `status` and `outdated` ready (neither installs): `schedule on [--at HH:MM]`, `off`, `status`
    Schedule {
        /// on, off or status (default)
        #[arg(value_parser = ["on", "off", "status"], default_value = "status")]
        action: String,
        /// Time of day for `on`, 24-hour
        #[arg(long, default_value = "03:00")]
        at: String,
        #[arg(short = 'n', long)]
        dry_run: bool,
    },
    /// Get this Mac ready: Homebrew and the other missing tools, then your free Gemini key (kept in the Keychain)
    Setup {
        #[command(flatten)]
        act: Act,
    },
    /// Show or change configuration: `config`, `config get|set|unset KEY`, `config reset`, `config path`, `config edit`
    Config { args: Vec<String> },
    /// Print shell completions for zsh, bash, or fish
    Completions {
        #[arg(value_parser = ["zsh", "bash", "fish"])]
        shell: String,
    },
}
