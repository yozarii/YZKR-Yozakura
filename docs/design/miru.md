# miru: app lifecycle, background processes and services

Status: **design (no code yet)** · Updated: 2026-12-07

Companion CLI to [`fuda`](fuda.md) and [`terminal-home`](terminal-home.md). Follows [../CONVENTIONS.md](../CONVENTIONS.md).

## Intent and domain split

`miru` (見る, "to look, to watch") owns **running apps, background processes and local services** on the Mac, avoiding the Unix tool name `watch`. On 2026-12-03 no command on this Mac and no Homebrew formula or cask was named `miru`.

Clean boundary across YZKR tools:

| Tool | Owns | Does NOT own |
|---|---|---|
| [`kaika`](kaika.md) | Installing, upgrading, adopting and removing software | Running apps or long-lived process supervision |
| [`fuda`](fuda.md) | Windows, deck switching, layouts and macOS chrome (menu bar, Dock) | Starting/stopping processes, background jobs or services |
| **`miru`** | Running GUI apps (open/quit/restart/kill), background jobs, declarative services, logs, ports, deep live machine telemetry (`miru state`), and unified AI session/subagent monitoring | Window geometry or package installation |

`miru` absorbs two earlier pieces:
1. The background-process concept split off from [terminal-home.md](terminal-home.md).
2. App restarting currently in `kaika restart` and the ad-hoc `restart-focused-app.sh` macro. **`kaika restart` stays active in `kaika` until `miru` v0 ships**, after which app lifecycle commands live solely in `miru`.

## Goals

- Keep long-running tools (`desktop-commander`, local MCP servers, dev servers, persistent TUIs) alive off the main shell prompt and across Ghostty window closes.
- Manage GUI app lifecycle (`open`, `quit`, `restart`, `kill`) cleanly from the terminal or hotkeys, including `--focused` and `--all`.
- Define repeatable service groups (`~/.config/miru/services.toml`) that start and stop with one command (`miru up mcp`, `miru down`).
- Surface failures clearly (`● failed (exit 1)`) instead of letting background processes die silently.
- Give fast answers to everyday process questions: what is listening on a port, what is eating CPU/RAM, what is running — plus an interactive live terminal telemetry view (`miru state`) that owns all deep CPU/core/memory/network/top/app/service/agent inspection removed from `yzkr-header`.
- Track active AI sessions, threads, and subagents across providers (`Claude Code`, `Antigravity`, future `OpenRouter` Chat TUI) behind clean provider adapters.
- Feed [`yzkr-header`](terminal-home.md) live service and AI agent state via an atomic JSON status file with zero polling.

## Non-goals

- Replacing `launchd` for system-wide root daemons or macOS system services.
- Full `tmux`-style pane multiplexing or window management (Ghostty owns splits/tabs; `fuda` owns windows).
- Container orchestration (Docker/OrbStack already handle containers).
- Installing software (that is `kaika`'s job).

## Anti-goals

- Orphaned child processes left behind after stopping a job.
- Unbounded log files filling the disk or memory buffers bloating the supervisor.
- Silently swallowing crashed jobs so the user assumes a service is still running.
- Killing the user's active terminal or forcing unsaved GUI documents closed without explicit intent.

## Architecture

One Rust workspace/crate (`miru/`) producing one binary `miru` (which also runs the lightweight background supervisor via `miru daemon`):

- **Supervisor (`miru daemon`):** lightweight per-user Rust daemon listening on a Unix domain socket (`~/.local/state/miru/miru.sock`, mode `0600`). Auto-started on demand by `miru` commands, or kept running from login by an optional `launchd` user agent (`local.yzkr.miru.daemon`).
- **PTY + process-group isolation:** every supervised job spawns in its own session (`setsid`) and process group (`pgid`) attached to a pseudo-terminal (PTY) for interactive/TUI tools or pipes for non-interactive services. Signals always target the entire process group (`-pgid`), preventing orphaned child trees.
- **Bounded output:** each job keeps a bounded in-memory ring buffer (default 256 KB) for instant `attach` replay plus size-capped rotating log files in `~/.local/state/miru/logs/<id>.log` (default 5 MB × 3 rotations).
- **Graceful stop:** send `SIGTERM` to `-pgid`, wait up to `stop_timeout` (default `5s`), then escalate to `SIGKILL` if any process in the group remains.
- **Terminal-independent lifetime:** supervised jobs belong to `miru daemon`, not to Ghostty or zsh, so closing a Ghostty tab or window leaves background services running.
- **No silent exits:** when a job exits or crashes, the supervisor retains its record (`● exited (0)` or `● failed (exit 1)`) with exit code, timestamp and tail logs until restarted or acknowledged (`miru ack <name>` / `miru clean`).
- **Instance disambiguation:** starting a second instance of the same command assigns an unambiguous handle (e.g. `dev` → `dev#2`, or explicit `--name <alias>`), and commands accepting a fuzzy name show a short numbered pick list on ambiguity (or exit `2` in `--json` / non-TTY mode).
- **Unified AI Session / Thread / Subagent Monitoring:** `miru daemon` runs lightweight, provider-specific read adapters (e.g. `Claude Code` session files, `Antigravity` session/subagent state, and the future `OpenRouter` Chat TUI) behind a single normalized `AgentSession` model. Adapters never leak secrets or prompt contents — they only report session identity, provider, state (`working` | `needs_you` | `idle`), short title, workspace folder, active subagent count, and start timestamp — publishing an additive `"agents"` object into `~/.local/state/miru/status.json` for `yzkr-header` and `miru state`.

## Commands

### 1. App lifecycle and restart

Migrates `kaika restart` and replaces `restart-focused-app.sh`.

| Command | Behavior |
|---|---|
| `miru open <app> [--background]` | Launch or focus a macOS GUI app (fuzzy-matched against installed apps). |
| `miru quit <app>` | Ask the app to quit cleanly (as `⌘Q` / Quit menu does). Apps prompting to save are left open and reported. |
| `miru kill <app\|job>` | Force-terminate (`SIGKILL` / `forceTerminate`). Prompts for confirmation unless `-y`; refuses system-critical macOS processes. |
| `miru restart <app...>` | Cleanly quit named GUI apps (or supervised services), wait for exit, and reopen them. |
| `miru restart --all` | Quit and reopen every running user GUI app in the background. Skips the terminal `miru` runs inside (and its ancestor app); leaves apps asking to save open. |
| `miru restart --focused` | Cleanly quit and reopen the currently frontmost GUI app (intended for direct CLI use or binding to a hotkey). |

Supports `-n` / `--dry-run`, `-y`, `--json` per [../CONVENTIONS.md](../CONVENTIONS.md).

### 2. Background jobs and inspection

| Command | Behavior |
|---|---|
| `miru` / `miru ps [--services\|--apps\|--all]` | List supervised services/jobs (default) and optionally active GUI apps with status, uptime, PID and instance handle. |
| `miru run [--name <alias>] [--cwd <dir>] -- <cmd...>` | Start an ad-hoc command in the background under the supervisor. Prints `started in the background · type "miru" to watch`. |
| `miru stop <name>` | Gracefully stop a supervised job (`SIGTERM` → grace period → `SIGKILL`). |
| `miru logs [-f] [--tail <n>] <name>` | Print or follow the rotating log of a supervised job. |
| `miru attach [--side] <name>` | Attach to a running job's PTY. Inside Ghostty, opens a new Ghostty tab (or side split with `--side` / `miru <name> side`) via Ghostty scripting; outside Ghostty, attaches cleanly in-place. Detach with `⌃]` without stopping the job. |
| `miru <name>` | Fuzzy-match shortcut for `miru attach <name>` (shows a short pick list if several match). |
| `miru ack <name>` / `miru clean` | Dismiss finished/failed job entries from `miru ps`. |

```text
╭─ you · ~/YZKR/ on main
╰─❯ miru ps
NAME                KIND      STATUS             UPTIME   PID
desktop-commander   service   ● running          2h 14m   4182
context-mcp         service   ● running          2h 14m   4199
vite-dev            job       ● failed (exit 1)  12m ago  —
 ─❯ done · 4 lines · 14ms
```

### 3. Declarative services and profiles

Services live in `~/.config/miru/services.toml`:

```toml
[service.desktop-commander]
cmd = ["npx", "-y", "@wonderwhy-er/desktop-commander"]
profiles = ["default", "mcp"]
restart = "on-failure"      # no | on-failure | always
autostart = true            # start when miru daemon starts at login
stop_timeout = "5s"
log_max_mb = 5

[service.dev-api]
cmd = ["cargo", "run", "--bin", "api"]
cwd = "~/YZKR/api"
profiles = ["dev"]
restart = "no"
pty = true                  # attachable interactive/color output
```

| Command | Behavior |
|---|---|
| `miru up [profile\|service]` | Start all services in the given profile (default: `default`) or a single named service. Idempotent: already-running services are left untouched. |
| `miru down [profile\|service]` | Gracefully stop all services in the profile or a single service. |
| `miru service status` | Show configured services vs live state, including crash-loop backoff status. |
| `miru daemon install \| uninstall \| status` | Install or remove the `local.yzkr.miru.daemon` login agent (asks confirmation, respects `-n`). |

**Restart policies:**
- `no`: stay stopped after exit; mark `● exited (0)` or `● failed (exit N)`.
- `on-failure`: restart on non-zero exit with exponential backoff (`1s`, `2s`, `4s`, `8s`, `16s`, capped at `30s`). If a service crashes 5 times within 60 s, trip a crash-loop breaker and mark `● crash-loop` instead of spinning CPU.
- `always`: restart on any exit except explicit `miru stop` / `miru down` (with the same crash-loop breaker).

**Auto-side list:** an optional `[shell]` section in `services.toml` lists commands the owner wants sent to `miru run` automatically from the zsh wrapper (never guessed by run time).

### 4. Live machine & agent telemetry (`miru state`)

`miru state` is a long-running interactive live terminal view (like `networkQuality` or `htop`) that runs directly inside the terminal below [`yzkr-header`](terminal-home.md) and exits cleanly on `q` or `Ctrl+C` (restoring the terminal screen cleanly).

To keep `yzkr-header` calm and uncluttered (single-column v3 layout), `miru state` owns all deep live machine and agent telemetry:

- **Hardware & system load:** aggregate CPU, per-core load bars, memory pressure and breakdown, live network throughput (`↓ / ↑`), and top CPU / RAM consumers.
- **Apps & services:** active GUI apps, supervised `miru` services and routines, crash-loop/failure alerts.
- **Unified AI sessions, threads & subagents:** every active session across `Claude Code`, `Antigravity`, and future `OpenRouter` Chat TUI providers, with live state (`working`, `needs_you`, `idle`), workspace folder, active subagent count, and elapsed time.

| Command | Behavior |
|---|---|
| `miru state` | Launch the interactive live view below the header (`q` or `Ctrl+C` to exit). |
| `miru state --once` | Render one snapshot and exit `0` cleanly (non-interactive friendly). |
| `miru state --json` | Emit one machine-readable JSON snapshot (hardware, apps, services, and `agents`) and exit `0`. |
| `miru state --filter <cpu\|services\|agents>` | Focus the live view (or `--once` / `--json` output) on a single telemetry slice (`cpu`, `services`, or `agents`). |

### 5. Port and resource utilities

| Command | Behavior |
|---|---|
| `miru port <port>` | Inspect what is listening on TCP/UDP `<port>`: PID, process/app name, user, command line, and whether `miru` supervises it. |
| `miru free <port>` | Stop the listener on `<port>` cleanly (`miru stop` if supervised, else `SIGTERM` → confirm/escalate). Prints the plan and asks confirmation (`-n` dry-run, `-y` skip prompt for processes owned by the current user). Refuses to kill root/system daemons. |
| `miru hogs [--cpu\|--mem\|--zombies] [--top N]` | Show top CPU consumers, top RAM consumers, and zombie/orphan processes in a compact table (or `--json`). |

## `yzkr-header` integration

Whenever a supervised job or tracked AI session changes state (starts, stops, crashes, enters crash-loop, needs input, spawns subagents, or is acknowledged), `miru daemon` atomically writes `~/.local/state/miru/status.json` using the temp-file + `rename(2)` pattern in [../CONVENTIONS.md](../CONVENTIONS.md). Provider adapters populate the additive `"agents"` object so `yzkr-header`'s `agents` row stays provider-agnostic:

```json
{
  "schema_version": 1,
  "updated_at": "2026-12-07T10:30:00Z",
  "daemon_pid": 4100,
  "counts": {
    "running": 2,
    "failed": 1,
    "attention": 0
  },
  "jobs": [
    {
      "id": "desktop-commander",
      "name": "desktop-commander",
      "kind": "service",
      "status": "running",
      "pid": 4182,
      "started_at": "2026-12-07T08:16:00Z",
      "exit_code": null
    },
    {
      "id": "vite-dev",
      "name": "vite-dev",
      "kind": "job",
      "status": "failed",
      "pid": null,
      "started_at": "2026-12-07T10:15:00Z",
      "ended_at": "2026-12-07T10:18:02Z",
      "exit_code": 1
    }
  ],
  "agents": {
    "working": 1,
    "needs_you": 0,
    "idle": 1,
    "subagents": 2,
    "sessions": [
      {
        "id": "antigravity-dbb9c54d",
        "provider": "Antigravity",
        "state": "working",
        "title": "Design docs and living roadmap",
        "folder": "YZKR",
        "subagents": 2,
        "since": 1796670000
      }
    ]
  }
}
```

`yzkr-header` watches `~/.local/state/miru/status.json` (or its parent directory) with `kqueue` `EVFILT_VNODE` and redraws immediately on change — zero polling. Statuses such as `attention` ("waiting on you") are opt-in per tool via hooks/adapters; without an adapter a supervised job status is simply `running`, `exited`, `failed`, or `crash-loop`, while `"agents"` cleanly aggregates whichever provider adapters are installed.

## Safety rules

- **Never kill the active terminal:** `miru restart --all` walks the process ancestor chain so the shell and terminal app hosting `miru` are never quit.
- **No root kills:** `miru free` and `miru kill` only signal processes owned by the current UID; system/root listeners are reported with their PID and owner, never `sudo`-killed automatically.
- **Secret hygiene:** `services.toml` may reference environment variable names or a `key_command` (following [../CONVENTIONS.md](../CONVENTIONS.md)); raw secrets are never stored in `status.json`, logs, or command-line previews.
- **Crash-loop protection:** `on-failure` and `always` policies always cap restarts so a broken binary cannot thrash CPU or disk.
- **Hermetic tests:** unit and integration tests run against temporary state directories and mock child processes, never touching live user GUI apps or `launchd`.

## Phased build order

1. **v0 — App lifecycle, `miru state` live view & port inspection:** `miru open`, `quit`, `kill`, `restart` (`<app>`, `--all`, `--focused`), **`miru state`** (`--once`, `--json`, `--filter <cpu|services|agents>` interactive live terminal view covering CPU, per-core load, memory pressure, network throughput, top CPU/RAM hogs, running GUI apps, and initial agent/service panels), `miru port`, `miru free`, `miru hogs`. Once v0 is verified, migrate `kaika restart` out of `kaika` and retire `restart-focused-app.sh`.
2. **v1 — Background process supervisor & unified AI session adapters:** `miru daemon` (Unix socket, PTY + `setsid` process groups, bounded ring buffer, rotating logs, graceful shutdown, crash retention), `miru run`, `ps`, `stop`, `logs`, `attach` (Ghostty tab/split + in-place fallback), `ack`/`clean`, **unified AI session/subagent adapters** (`Claude Code`, `Antigravity`, future `OpenRouter` Chat TUI), and atomic `~/.local/state/miru/status.json` (including the additive `"agents"` object) wired into `yzkr-header` and `miru state`.
3. **v2 — Declarative services and login agent:** `~/.config/miru/services.toml`, `miru up` / `down` / profiles, restart policies with crash-loop breaker, `miru daemon install` (`local.yzkr.miru.daemon`), and optional zsh auto-side wrapper.
