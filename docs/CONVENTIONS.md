# YZKR shared conventions

Status: **active** · Updated: 2026-12-11

Shared rules and interfaces that YZKR tools follow so independent small projects fit together as one cohesive ecosystem without tight coupling. Individual tool docs inherit these conventions unless they note an exception.

## Core design principles (SoC · SRP · DRY)

Every YZKR tool, daemon, and UI surface is designed around three engineering rules:

- **Separation of Concerns (SoC):** Business logic, data pipelines, and machine mutations live strictly in single-purpose CLIs and local daemons. Visual views ([`yzkr-header`](design/terminal-home.md), Obsidian today, and the planned Chat/Agent TUI and Unified Visual GUI in [design/ai-os.md](design/ai-os.md)) stay **thin presentation layers** that invoke those CLIs/SDKs and read atomic status files — never duplicating domain logic, embedding API keys, or scraping fragile PTYs. The ecosystem splits by **medium** (Terminal Home Base vs. Unified Visual GUI), never by vendor.
- **Single Responsibility Principle (SRP):** Each tool owns one clear domain and never bleeds into a neighbor's boundary.
- **Don't Repeat Yourself (DRY):** Shared *contracts* — atomic JSON status IPC, CLI flags and exit codes, secret lookup order, path/ID layout, and the calm visual design language — are defined once here and reused everywhere, while tools remain **decoupled** (no tight runtime coupling, no mega-monolith).

### Ownership matrix

| Tool / Surface | Owns (single responsibility) | Spec / Tracker |
|---|---|---|
| **`kaika`** | Installing, upgrading, adopting, holding, and removing software, apps, extensions, and recipes (`kaika restart` stays until `miru` v0 ships) | [design/kaika.md](design/kaika.md) |
| **`fuda`** | Window deck, wallpaper margins, `YZKR` menu bar item & Zen-style popover (hidden-icon grid, header controls, YT Music mini-player), Dock & desktop chrome (framing both Ghostty and the Visual GUI) | [design/fuda.md](design/fuda.md) |
| **`kasumi`** | Clean-room Sine mod for Zen Browser (`1.25.1b`): Nebula glass/pill visual & motion engine, deep chrome coverage, unified `Cmd+T`/`Cmd+L` Spotlight launcher, and 1-layer Settings Studio + Unified Mods Manager inside Zen's standalone Settings window | [design/kasumi.md](design/kasumi.md) |
| **`miru`** | Running GUI apps (`open`/`quit`/`restart`/`kill`), background processes, declarative services, routines, logs, ports, deep live machine telemetry (`miru state`), and unified AI session/subagent monitoring | [design/miru.md](design/miru.md) |
| **`np`** | Passwords, secrets, and `key_command` provider for all tools (status-only outward; never leaks vault items) | [TOMAKE.md](TOMAKE.md) |
| **`kura`** | Personal library, archival, and vault memory source of truth (plain Markdown + assets, never rewrites content) | [design/kura.md](design/kura.md) |
| **`terminal/`** | Ghostty synthwave shell (`yzkr-lines` line counter & zero-leak keybind interceptor) and v3 calm single-column Home Base Dashboard (`yzkr-header`, `8 / 15 / 2` rows) | [design/terminal-home.md](design/terminal-home.md) |
| **File navigation** | Keyboard-first Finder replacement (`yazi`) + macOS Quick Look previews | [TOMAKE.md](TOMAKE.md) |
| **AI OS backend** | Local Context Backend (MCP + CLI), immutable `Inbox/sessions/` write-back, tiered ZDR model routing & spend guardrails | [design/ai-os.md](design/ai-os.md) · [design/ai-os-models.md](design/ai-os-models.md) |
| **Terminal editors & chat** *(planned)* | Neovim-based modal text/code editor; OpenCode-style Chat & Agent TUI (Claude Code, Antigravity, OpenRouter ZDR) | [design/ai-os.md](design/ai-os.md) · [TOMAKE.md](TOMAKE.md) |
| **Unified Visual GUI** *(planned)* | One calm visual shell for `.docx`/`.pdf`, Markdown×Excel tables, slides/media, and calm agent-first IDE workflows | [design/ai-os.md](design/ai-os.md) · [TOMAKE.md](TOMAKE.md) |

## 1. Atomic JSON status IPC

Tools that expose live state to other tools (such as [`yzkr-header`](design/terminal-home.md)) write a plain JSON file rather than running a bespoke RPC daemon.

- **Required envelope fields:**
  - `schema_version` (integer, starting at `1`): bumped only on breaking changes.
  - `updated_at` (RFC 3339 UTC timestamp string or Unix epoch seconds; new files use RFC 3339 UTC string, e.g. `"2026-12-07T10:30:00Z"`).
- **Additive evolution:** keys may be added at any time; existing keys are never removed or renamed within a `schema_version`. Readers ignore unknown keys.
- **Atomic writes:** write to a sibling temporary file `<name>.tmp.<pid>` in the same directory, `fsync` if durability matters, then atomically `rename(2)` over the target path. Readers never observe half-written JSON.
- **Event-driven watching:** readers watch the file or parent directory with `kqueue` (`EVFILT_VNODE`) instead of polling, falling back gracefully if the file does not exist yet or is momentarily replaced.
- **Current producers:**
  - `kaika`: `~/.kaika/status.json` (kept current by `kaika schedule on`; note legacy `checked_at` epoch field stays for backward compatibility alongside additive fields).
  - `terminal/` (`yzkr-header` v3): per-shell atomic files in `~/Library/Caches/yzkr-terminal/` — `ws-<pid>.json` (live workspace snapshot: `cwd`, git branch/dirty/ahead-behind, folder counts, written by zsh hooks) and `mode-<pid>` (header height mode `strip` / `default` / `expanded` / `toggle`, written by `yzkr-lines`, the `header` shell helper, or `fuda`'s `YZKR` popover), both watched via `kqueue` `EVFILT_VNODE`.
  - `miru` (planned): `~/.local/state/miru/status.json` — supervised services/jobs plus the additive `"agents"` object aggregating active AI sessions, threads, and subagents across providers (`Claude Code`, `Antigravity`, future `OpenRouter` Chat TUI) for `yzkr-header` and `miru state`.

## 2. CLI flags, output and exit codes

All CLIs follow established meanings from `brew`, `apt`, `npm` and `uv`.

### Flags

| Flag | Meaning |
|---|---|
| `-n`, `--dry-run` | Print the plan; change nothing |
| `-y`, `--yes` | Skip confirmation prompts (never overrides safety or judgment calls) |
| `-f`, `--force` | Override safety checks (failed verification, conflicts, existing state); never implies `-y` |
| `-q`, `--quiet` | Suppress non-essential output |
| `-v`, `--verbose` | Print full step output and diagnostic detail |
| `--json` | Machine-readable JSON on stdout; never prompts |

### Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage or argument error |
| `3` | Verification or integrity check failed; nothing changed |
| `4` | Confirmation required, but stdin is not an interactive terminal (agent/script) |
| `69` | Offline / upstream unavailable (`sysexits` `EX_UNAVAILABLE`) |

### Interaction and output style

- **Plan first:** stateful commands show what they will do before changing the machine, using Homebrew-style `==>` step headings, followed by a concise summary and undo command when applicable.
- **One-key confirmation:** interactive prompts accept `y` or `n` without requiring Return (except destructive or high-risk actions where explicit confirmation is warranted).
- **Agent-safe non-interactive mode:** when stdin is not a TTY and `-y` is not given, print the plan and exit `4` without mutating state.
- **Privacy in logs:** never log secrets, API keys, vault contents, or sensitive user window titles.

## 3. Paths and app locations

| Category | Convention | Examples |
|---|---|---|
| Standalone CLIs (built to stand alone / for others) | `~/.<tool>/` (override with `<TOOL>_HOME`) | `~/.kaika/` (`KAIKA_HOME`), `~/.kura/` (`KURA_HOME`) |
| YZKR suite configs | `~/.config/<tool>/` or `~/.config/yzkr/` | `~/.config/miru/services.toml` |
| YZKR suite installed assets | `~/.local/share/<tool>/` | `~/.local/share/yzkr-terminal/` |
| YZKR suite runtime state & status IPC | `~/.local/state/<tool>/` | `~/.local/state/miru/status.json` |
| Caches (disposable) | `~/Library/Caches/<tool>/` | `~/Library/Caches/yzkr-terminal/` |
| Native macOS `.app` bundles (build output) | `<tool>/build/<tool>.app` (gitignored) | `fuda/build/fuda.app` |
| Native macOS `.app` bundles (installed) | `~/Applications/<tool>.app` | `~/Applications/fuda.app` |
| Native macOS app settings | `~/Library/Application Support/<tool>/` | `~/Library/Application Support/fuda/settings.json` |
| Installed CLI binaries | `~/.cargo/bin`, `/opt/homebrew/bin`, or `~/.local/bin` | `kaika`, `miru`, `kura` |

Installing native `.app` bundles to `~/Applications/` (rather than running from a repo `bin/` folder) keeps `SMAppService.mainApp` login-item registration and macOS Accessibility TCC grants stable across repo moves and rebuilds.

## 4. Reverse-DNS identifiers

- **YZKR macOS apps and launchd agents:** `local.yzkr.<tool>` (e.g. `local.yzkr.fuda`, `local.yzkr.miru.daemon`).
- **Standalone tools meant for outside users:** their own namespace (e.g. `kaika` uses `io.kaika.watch` and `io.kaika.outdated`).
- **Code signing (local macOS apps):** sign with a persistent local self-signed Code Signing certificate in Keychain (e.g. `fuda signing`) with an explicit designated requirement so TCC permissions survive rebuilds.

## 5. Unified key and secret lookup

Every tool that needs an API key resolves it in one order, stopping at the first match:

1. **Environment variable** (e.g. `GEMINI_API_KEY`, `OPENROUTER_API_KEY`)
2. **`key_command`** configured by the user (e.g. an `np` / NordPass CLI command that prints the key on stdout; run lazily only when needed, once per invocation; a locked vault reports clearly instead of failing silently)
3. **macOS Keychain** (entered via hidden prompt, stored via `security` / Security framework)
4. **Local `.env` file** inside the tool's home/config dir (e.g. `~/.kaika/.env`, chmod `600`, never committed)

Rules:
- Secrets are never passed on a subprocess command line (visible in `ps`); pass via stdin, environment, or a pipe/fd.
- Secrets never appear in stdout, stderr, logs, chat transcripts, or git commits. This repository is public.

## 6. Rust packaging and test strategy

Rust is the default language for YZKR CLIs and daemons (`kaika`, `terminal/lines`, `miru`). Swift (Command Line Tools only, no Xcode) is used for native macOS UI/Accessibility apps (`fuda`).

- **Build:** `cargo build --release` for local development; `cargo install --path .` (or a tool's `install` script) for local installation.
- **Quality gate:** `cargo fmt --check`, `cargo clippy --all-targets` with zero warnings, and `cargo test` green before merge.
- **Hermetic tests:** default `cargo test` runs against temporary directories and stub runners — never touching the real `$HOME`, `/Applications`, live network, focus, passwords, or hosted models. Real-world integration tests are marked `#[ignore]`.
- **Distribution:** standalone tools keep a Homebrew formula and release checklist under `<tool>/packaging/` when ready to ship outside the repo, using the per-tool tag convention in [§7](#7-versioning-and-git-tags).
- **Clean boundaries:** every tool follows the [Ownership matrix](#ownership-matrix) above — never duplicating another tool's domain or coupling runtimes directly.

## 7. Versioning and Git tags

YZKR is a single monorepo containing independent tools (`kaika/`, `terminal/`, `fuda/`, `miru/`, `kura/`, etc.). Git tags are namespaced per tool so tools never collide in the repository's tag space:

- **Per-tool tag format:** `<tool>-v<semver>` (e.g. `kaika-v0.1.0`, `fuda-v0.1.0`, `terminal-v1.0.0`). Hyphen-separated (`-v`) rather than slash-separated (`/v`) so GitHub Release download URLs and Homebrew formulas never require percent-encoding (`%2F`).
- **Root tag namespace:** bare `v<semver>` tags are **never** used for individual tools (reserved only for whole-YZKR snapshots, if ever needed).
- **When to tag:** skip tags during local-only iteration (running from checkout / `bin/`); cut a `<tool>-v<semver>` tag only when publishing a GitHub Release, distributing a package/Homebrew tarball, or pinning an explicit rollback point. Pre-1.0 (`0.x.y`) releases are fine when distributing; tagging is a distribution/rollback contract, not a v1 maturity badge.
- **CI scoping:** each tool's release workflow under `.github/workflows/<tool>.yml` matches only its own `<tool>-v[0-9]+.[0-9]+.[0-9]+` tag pattern and verifies the stripped `<semver>` against the tool's manifest version.
