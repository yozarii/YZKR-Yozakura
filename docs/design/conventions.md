# YZKR shared conventions

Status: **active** · Updated: 2026-12-07

Shared rules and interfaces that YZKR tools follow so independent small projects fit together without tight coupling. Individual tool docs inherit these conventions unless they note an exception.

## 1. Atomic JSON status IPC

Tools that expose live state to other tools (such as [`yzkr-header`](terminal-home.md)) write a plain JSON file rather than running a bespoke RPC daemon.

- **Required envelope fields:**
  - `schema_version` (integer, starting at `1`): bumped only on breaking changes.
  - `updated_at` (RFC 3339 UTC timestamp string or Unix epoch seconds; new files use RFC 3339 UTC string, e.g. `"2026-12-07T10:30:00Z"`).
- **Additive evolution:** keys may be added at any time; existing keys are never removed or renamed within a `schema_version`. Readers ignore unknown keys.
- **Atomic writes:** write to a sibling temporary file `<name>.tmp.<pid>` in the same directory, `fsync` if durability matters, then atomically `rename(2)` over the target path. Readers never observe half-written JSON.
- **Event-driven watching:** readers watch the file or parent directory with `kqueue` (`EVFILT_VNODE`) instead of polling, falling back gracefully if the file does not exist yet or is momentarily replaced.
- **Current producers:**
  - `kaika`: `~/.kaika/status.json` (kept current by `kaika schedule on`; note legacy `checked_at` epoch field stays for backward compatibility alongside additive fields).
  - `miru` (planned): `~/.local/state/miru/status.json`.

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
- **Distribution:** standalone tools keep a Homebrew formula and release checklist under `<tool>/packaging/` when ready to ship outside the repo.
- **Clean boundaries:** each tool owns one domain — e.g. [`kaika`](kaika.md) installs and updates software, [`fuda`](fuda.md) owns windows and macOS chrome, [`miru`](miru.md) owns running apps, background processes and services, and [`kura`](kura.md) owns personal notes and archives.
