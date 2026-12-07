# Terminal home screen

Status: **steps 1, 2 & 4 built** in [`terminal/`](../../terminal/README.md) · Updated: 2026-12-07

Started with `bin/yzkr-home` or plain Ghostty after running `terminal/install`. Background processes and app lifecycle (`miru`) now live in their own design doc: [miru.md](miru.md). Shared IPC and path rules: [conventions.md](conventions.md).

## Intent

The terminal is the primary daily surface of YZKR: installing and updating software (`kaika`), managing apps and background services (`miru`), notes (`kura`), passwords (`np`), GitHub, files, and music. It should look as sharp as a bespoke synthwave workstation while behaving natively like a Mac app.

## Goals

- It just works: native macOS scrolling, selection, copying and `⌘K` with zero `tmux` friction.
- Easy, idempotent updates (`terminal/install` and `terminal/uninstall`).
- Synthwave palette matching the wallpaper (purple dusk, hot pink, sun yellow, cyan).
- Transparent titlebar blending cleanly into the window.
- Flicker-free, pinned live header showing Mac health, `np`, `kaika`, `vpn`, `claude` sessions, and (next) `miru` services and music.
- Seamless window geometry agreement with [`fuda`](fuda.md).

## Non-goals (for this piece)

- File manager, notes, GitHub CLI, YouTube Music player (tracked in [../TOMAKE.md](../TOMAKE.md) or their own design docs).
- Background process supervision (`miru`, designed in [miru.md](miru.md)).
- Desktop window management and macOS chrome (`fuda`, designed in [fuda.md](fuda.md)).

## Anti-goals

- A traditional explorer-style file tree cluttering the shell.
- A header or closing line that corrupts ANSI colors, interactive programs, or full-screen TUIs.

## Layout

```text
 ● ● ●
              YZKR / / home base     ●     おかえり                     9:41:07 PM
   (sun)      macOS 27.2 · zsh · Apple silicon · up 1h 7m

   striped    np       unlocked          cpu      ▃▂▃▂▂▇▅▂  10%
   stripes    kaika    3 upgrades        cores    ▄▃▂▁▁▁▁▁
   sinking    vpn      connected         memory   █████░░░  13.9 of 24 GB
              running  5 apps · 731 procs down    ▁▂█▁▁▁▁▁  1 KB/s
              power    100% · plugged in up       ▂▃█▃▁▂▁▁  1 KB/s
              disk     309.5 GB free     busiest  Zen 10%   NordVPN 6%

              claude   ● working    Fix the np line  YZKR · 4m 14s
                       ● idle       Fix kaika  YZKR · 28s
 ──────────────────────────────────────────────────────────────────────────
╭─ you · ~/YZKR/kaika/ on main !2
╰─❯ ls -1
CHANGELOG.md
Cargo.lock
Cargo.toml
README.md
 ─❯ done · 4 lines · 0.1s

╭─ you · ~/YZKR/kaika/ on main !2
╰─❯ cat nope.txt
cat: nope.txt: No such file or directory
 ─❯ failed · 1 line · 0.1s

╭─ you · ~/YZKR/kaika/ on main !2
╰─❯ █
```

Everything above the divider is a pinned Ghostty split (`yzkr-header`); everything below scrolls natively in Ghostty (`yzkr-lines` + zsh).

## Live header architecture (`yzkr-header`)

Built in Rust (`terminal/lines/src/bin/yzkr-header/`) for minimal CPU and instant responsiveness. Adapts height cleanly (`11` lines normal, `8` in shorter windows, `2` in very short windows) and immediately bounces focus/divider drags back to the shell.

- **Event-driven updates (`kqueue` + `SIGWINCH`):** watches external status files via `kqueue` (`EVFILT_VNODE`) for immediate zero-polling refresh whenever state changes, uses a non-blocking `SIGWINCH` self-pipe for instant redraw on resize, and ticks once per second for the clock, sinking sun logo, CPU/core/memory/network graphs, and uptime.
- **Flicker-free rendering (`DEC ?2026`):** wraps every frame in Synchronized Output escape sequences (`\x1b[?2026h` … `\x1b[?2026l`) so Ghostty commits the entire header atomically with zero tearing or cursor flash.
- **Shared probe cache:** slower external probes (`np whoami`, `pmset`, VPN route check, Dock app count) run asynchronously off the render loop and share results across Ghostty windows via `~/Library/Caches/yzkr-terminal`.

### Data sources and `status.json` IPC

| Line | Source | Refresh trigger |
|---|---|---|
| Sun logo, time, uptime, `cpu`, `cores`, `memory`, `disk`, `down`/`up` | Read directly from macOS APIs/sysctl | Every 1 s |
| `busiest` | Top user processes by CPU time | Every 3 s |
| `claude` | Running Claude Code sessions in `~/.claude/sessions` | Every 1 s |
| `running` | Dock apps (10 s) and process count (1 s) | 1 s / 10 s |
| `power` | `pmset -g batt` | Every 30 s |
| `vpn` | Default route tunnel check (any VPN) | Every 10 s |
| `np` | `np whoami` reduced to status word (never reads vault items) | After each `np` command + every 2 min |
| `kaika` | `~/.kaika/status.json` (kept current by `kaika schedule on`) | Instant via `kqueue` `EVFILT_VNODE` |
| `miru` *(planned)* | `~/.local/state/miru/status.json` (see [miru.md](miru.md)) | Instant via `kqueue` `EVFILT_VNODE` |
| Music *(planned)* | YouTube Music CLI (see [../TOMAKE.md](../TOMAKE.md)) | Instant via `kqueue` `EVFILT_VNODE` |

**`~/.kaika/status.json` layout** (produced atomically by `kaika`; follows additive evolution in [conventions.md](conventions.md)):

```json
{
  "installed": { "total": 142, "apps": 38, "tools": 89, "addons": 15 },
  "updates": [ ... ],
  "needs_adopting": ["app:SomeApp"],
  "checked_at": 1796639400,
  "new": ["service:com.example.helper"],
  "hidden": 4,
  "pinned": ["brew:node"],
  "blocked": []
}
```

## Prompt and closing line

- Two-line scrolling prompt: `╭─` with user name, `·`, folder path (`~` for home) ending in `/`, and git status; `╰─❯` with the command.
- Output prints plainly without side bars, counted transparently by `yzkr-lines`.
- Non-empty commands end with `─❯ done · <N> lines · <time>` (milliseconds under 1 s) or `─❯ failed · ...`; silent failing commands still show `─❯ failed`; silent succeeding commands (`cd`) print no closing line.
- Interactive and full-screen programs run cleanly below the header.

## Background processes (`miru`)

Split into its own standalone design: **[miru.md](miru.md)**.
- Background processes are supervised by `miru daemon` (independent of Ghostty, so they **survive closing the terminal window**), inspectable via `miru ps` / `miru logs`, attachable in a Ghostty tab or side split (`miru attach [--side]`), and surfaced automatically in `yzkr-header` via `~/.local/state/miru/status.json`.

## Window, font and colors (`terminal/ghostty.conf`)

- **Size & `fuda` alignment:** Ghostty stays **Compact** in [`fuda`](fuda.md) (`1251 × 938` pt at 100% margin on the 1710 × 1112 MacBook screen). `terminal/ghostty.conf` is tuned to open at approximately this Compact size and centered, so Ghostty and `fuda` agree seamlessly without a post-launch resize jump.
- **Transparency & blur:** `background-opacity = 0.82`, `background-blur = 30`, `macos-titlebar-style = transparent`.
- **Font:** Ghostty's built-in **JetBrains Mono** (`font-size = 13`), with Japanese glyphs (`おかえり`) falling back cleanly to the system font.
- **Colors:**

| Use | Color |
|---|---|
| Background | `#1a0f2b` |
| Text | `#f2dcff` |
| `YZKR / / home base`, labels, folder | `#ff4fa3` (hot pink) |
| Dot, time, prompt arrows, `done` | `#ffe680` (sun yellow) |
| `おかえり`, system line, prompt and closing strokes | `#b58cff` (purple) |
| Git details, upgrade count and other warnings | `#ffa45c` (orange) |
| Failed closing arrow, `failed`, `stopped` | `#ff4f7b` (red-pink) |
| Links, music, connected, `running` dot | `#7ad7ff` (cyan) |
| Line count and run time | `#9c85b8` (muted purple) |

## Approaches

**Chosen: Ghostty with its own split as the header** (replaced an earlier Ghostty + `tmux` build on 2026-12-03 so scrolling, selection, and `⌘K` stay native to Ghostty). `session.zsh` asks `ghostty.js` to create the header split, `yzkr-lines` counts output lines transparently, and `yzkr-header` draws the live view.

## Build status

| Step | Scope | Status |
|---|---|---|
| 1 | Window, colors, pinned header split, prompt and closing lines | **Built** |
| 2 | Live values for `np`, `kaika`, `vpn`, `running`, `power`, `disk`, graphs, `claude` | **Built** |
| 3 | `miru` background supervisor + header integration | **Designed** ([miru.md](miru.md)) |
| 4 | `terminal/install` & `terminal/uninstall` scripts (via `kaika`, `-n`/`-y`, backups, `.command` association) | **Built** |
| 5 | Companion CLIs (YouTube Music player, NordVPN/NordPass wrappers, etc.) | **Backlog** ([../TOMAKE.md](../TOMAKE.md)) |

## Install script (`terminal/install` & `terminal/uninstall`)

- Installs Ghostty, Rust toolchain, and dependencies strictly through `kaika` (bootstrapping `kaika` first if missing).
- Follows `-n` / `--dry-run` and `-y` / `--yes` per [conventions.md](conventions.md).
- Installs assets to `~/.local/share/yzkr-terminal`, backs up replaced configs, makes Ghostty open `.command` files and take Terminal's Dock slot (while leaving Terminal.app untouched as fallback). Idempotent on re-run; `terminal/uninstall` restores backups.

## Constraints

- Apple-silicon Mac, macOS 27, zsh, Homebrew.
- `np` line shows lock/unlock status only; never reads, displays or stores vault items.
- Header never blocks the prompt: slow probes run asynchronously and share cached results.
