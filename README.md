# YZKR

Personal suite of macOS (Apple silicon) tools and workspace components.

## Repository map

| Path | What lives here |
|---|---|
| `kaika/` | Universal macOS package manager in Rust (Homebrew, npm, uv, App Store, vendor downloads, editor and browser extensions). See [kaika/README.md](kaika/README.md). |
| `terminal/` | Ghostty terminal home screen with a pinned live header split (`yzkr-header`), line-counting PTY wrapper (`yzkr-lines`), two-line prompt, and installer. See [terminal/README.md](terminal/README.md). |
| `bin/` | Symlink-safe launchers (`bin/kaika`, `bin/yzkr-home`) that run the release binaries from this checkout. |
| `docs/design/` | Design documents and implementation plans. See [docs/design/README.md](docs/design/README.md). |
| `docs/TOMAKE.md` | Backlog of future mini-project CLIs. |

## Status

| Tool | Status | Purpose | Docs |
|---|---|---|---|
| `kaika` | Built | Universal package manager for macOS | [README](kaika/README.md), [design](docs/design/kaika.md) |
| `terminal` | Built | Ghostty home screen with live header and prompt | [README](terminal/README.md), [design](docs/design/terminal-home.md) |
| `fuda` | Designed (next) | Window deck and window manager with wallpaper margin | [design](docs/design/fuda.md), [plan](docs/design/fuda-plan.md) |
| `miru` | Designed | Background process manager for the terminal home screen | [design](docs/design/terminal-home.md), [TOMAKE](docs/TOMAKE.md) |
| `kura` | Designed | Personal library CLI | [design](docs/design/kura.md) |
| `AI OS` | Designed | Model tiers and routing layer | [design](docs/design/ai-os-models.md) |

## Quick build and test

Requires Rust 1.89 or newer on Apple-silicon macOS. If you installed `rustup` via Homebrew (where it is keg-only) and `cargo` is not on your `PATH`, add it first:

```bash
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
```

### kaika

```bash
cargo build --release --manifest-path kaika/Cargo.toml
cargo test --locked --manifest-path kaika/Cargo.toml
cargo fmt --check --manifest-path kaika/Cargo.toml
cargo clippy --all-targets --manifest-path kaika/Cargo.toml -- -D warnings
```

### terminal

```bash
cargo build --release --manifest-path terminal/lines/Cargo.toml
cargo test --locked --manifest-path terminal/lines/Cargo.toml
cargo fmt --check --manifest-path terminal/lines/Cargo.toml
cargo clippy --all-targets --manifest-path terminal/lines/Cargo.toml -- -D warnings
```

## Running from this checkout

- Run `bin/kaika` or `bin/yzkr-home` directly, or symlink them into a directory on your `PATH` (for example `~/.local/bin`).
- To install the terminal home screen as your default Ghostty setup, run `terminal/install` (`-n` shows the plan without making changes; `terminal/uninstall` undoes it).
