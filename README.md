# YZKR

A lifelong personal suite of macOS (Apple silicon) tools and workspace components — built to grow and adapt over time rather than be "finished" once.

## Philosophy

YZKR is organized around three invariants applied consistently across every tool and surface:

- **Single Responsibility Principle (SRP):** Each tool owns one clear domain (`kaika` installs and tracks software, `miru` supervises processes and running apps, `fuda` manages windows and macOS chrome, `kura` curates the personal library, `np` guards secrets). Nothing bleeds into another tool's job.
- **Separation of Concerns (SoC):** All real logic lives in small, composable CLIs and daemons; UIs stay thin and replaceable. Terminal work stays in a fixed-coordinate terminal home base, while visual documents (`.docx`, `.pdf`, tables, slides) share one calm visual language.
- **DRY (contracts, not coupling):** Shared schemas, CLI flags, exit codes, atomic JSON status IPC, and key lookup live once in [docs/CONVENTIONS.md](docs/CONVENTIONS.md). Tools stay independent and communicate through plain files rather than tight runtime coupling.
- **Invariant layouts & explicit boundaries:** Interfaces should never shift under your fingers as state changes. Writing down clean system boundaries, ownership tables, and invariants keeps the structure crisp even when translating structural ideas into linear words is lossy.

## Repository map

| Path | What lives here |
|---|---|
| `kaika/` | Universal macOS package manager in Rust (Homebrew, npm, uv, pip, cargo, App Store, vendor downloads, editor and browser extensions). See [kaika/README.md](kaika/README.md). |
| `terminal/` | Ghostty terminal home base with v3 calm single-column `8 / 15 / 2`-row `kqueue` header (`yzkr-header`), line-counting PTY & zero-leak keybind wrapper (`yzkr-lines`), two-line prompt, and installer. See [terminal/README.md](terminal/README.md). |
| `fuda/` | Native Swift/AppKit menu bar app for window deck switching, wallpaper margins, shapes, window actions, and 3-finger trackpad swipes. See [fuda/README.md](fuda/README.md). |
| `bin/` | Symlink-safe launchers (`bin/kaika`, `bin/yzkr-home`) that run the release binaries from this checkout. |
| `docs/CONVENTIONS.md` | Shared SoC/SRP/DRY contracts, ownership matrix, IPC, CLI flags, paths, key lookup, and Git tagging. See [docs/CONVENTIONS.md](docs/CONVENTIONS.md). |
| `docs/PLAN.md` | Living self-pruning lifelong roadmap across waves. See [docs/PLAN.md](docs/PLAN.md). |
| `docs/CURRENT.md` | Public-safe cold-resume snapshot and rolling activity log. See [docs/CURRENT.md](docs/CURRENT.md). |
| `docs/handoff/` | Multi-agent coordination mailbox protocol for parallel waves. See [docs/handoff/README.md](docs/handoff/README.md). |
| `docs/design/` | Tool design documents and implementation plans. See [docs/design/README.md](docs/design/README.md). |
| `docs/TOMAKE.md` | Backlog of future mini-project CLIs and surfaces. See [docs/TOMAKE.md](docs/TOMAKE.md). |

## Status

| Tool | Status | Purpose | Docs |
|---|---|---|---|
| `kaika` | Built (v0.1) | Universal package manager for macOS (`adopt`, 12-key `config`, updates, holds) | [README](kaika/README.md), [design](docs/design/kaika.md) |
| `terminal` | Built (v3) | Ghostty home base with calm single-column `8 / 15 / 2`-row `kqueue` header & zero-leak `⌥⌘1/2/3/H` switching | [README](terminal/README.md), [design](docs/design/terminal-home.md) |
| `fuda` | Built (v1) | Window deck, wallpaper margins, shapes, window actions, and 3-finger trackpad swipes (v2 chrome design pending adjustment) | [README](fuda/README.md), [design](docs/design/fuda.md), [plan](docs/design/fuda-plan.md) |
| `miru` | Designed | Companion CLI for running apps, `miru state` live telemetry view, background processes, services, ports & unified AI session/subagent monitoring | [design](docs/design/miru.md) |
| `kura` | Designed | Personal library CLI & memory source of truth | [design](docs/design/kura.md) |
| `AI OS` | Designed | Context backend, model tiers, privacy routing, and two-surface architecture | [design](docs/design/ai-os.md), [models](docs/design/ai-os-models.md) |
| `conventions` | Active | Shared SoC/SRP/DRY ownership matrix, IPC, CLI flags, paths, key lookup, and Git tagging | [conventions](docs/CONVENTIONS.md) |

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

### fuda

```bash
./fuda/build.sh test
./fuda/build.sh build
```

## Running from this checkout

- Run `bin/kaika` or `bin/yzkr-home` directly, or symlink them into a directory on your `PATH` (for example `~/.local/bin`).
- To install the terminal home screen as your default Ghostty setup, run `terminal/install` (`-n` shows the plan without making changes; `terminal/uninstall` undoes it).
