# Terminal home screen

Status: **steps 1, 2 & 4 built** in [`terminal/`](../../terminal/README.md) · Updated: 2026-12-07

Started with `bin/yzkr-home` or plain Ghostty after running `terminal/install`. Background processes and app lifecycle (`miru`) now live in their own design doc: [miru.md](miru.md). Shared IPC and path rules: [../CONVENTIONS.md](../CONVENTIONS.md).

## Intent

The terminal is the **Terminal Home Base** of YZKR (see [ai-os.md](ai-os.md)): the primary keyboard-first daily surface for software management (`kaika`), running apps and services (`miru`), personal library (`kura`), passwords (`np`), file navigation (`yazi` + macOS Quick Look), GitHub, music, and future modal editing and chat TUIs. It pairs a bespoke synthwave workstation aesthetic with an **invariant, fixed-coordinate dashboard** (zero layout shifts) and native macOS behavior.

## Goals

- It just works: native macOS scrolling, selection, copying and `⌘K` with zero `tmux` friction.
- Easy, idempotent updates (`terminal/install` and `terminal/uninstall`).
- Synthwave palette matching the wallpaper (purple dusk, hot pink, sun yellow, cyan).
- Transparent titlebar blending cleanly into the window (`macos-titlebar-style = transparent` until [`fuda`](fuda.md)'s `YZKR` menu bar item ships in v2.1, then flips to `hidden`).
- Flicker-free, **fixed-coordinate Home Base Dashboard (`yzkr-header` v3)** with a calm single-column layout (`DEFAULT = 8` rows, `EXPANDED = 15` rows, `STRIP = 2` rows), restrained lavender/muted-purple palette (`cyan` = active, `orange` = attention), `HH:MM` clock (no seconds), zero CPU/cores/top noise (moved to [`miru state`](miru.md)), and instant zero-leak mode switching (`⌥⌘1 / ⌥⌘2 / ⌥⌘3 / ⌥⌘H`).
- Seamless window geometry agreement with [`fuda`](fuda.md).

## Non-goals (for this piece)

- File manager, modal text editor, multi-agent chat TUI, notes, GitHub CLI, YouTube Music player (tracked in [../TOMAKE.md](../TOMAKE.md) or their own design docs).
- Background process supervision (`miru`, designed in [miru.md](miru.md)).
- Desktop window management and macOS chrome (`fuda`, designed in [fuda.md](fuda.md)).

## Anti-goals

- A traditional explorer-style file tree cluttering the shell.
- Dynamic/reflowing header widgets that jump or shift coordinates on tick.
- A header or closing line that corrupts ANSI colors, interactive programs, or full-screen TUIs.

## Layout (v3 calm single-column)

Default `8`-row calm single-column layout (expandable to `15` rows or collapsed to a `2`-row strip via `⌥⌘1 / ⌥⌘2 / ⌥⌘3 / ⌥⌘H` or the `header` shell helper):

```text
 ● ● ●
               YZKR / / home base     ●     おかえり                          21:41
    (6-row     macOS 27.2 · zsh · Apple silicon · up 1h 7m
     sinking   work     ~/YZKR/kaika · main !2 · 14f
      sun)     kaika    38a 89t 15x · 3 up · 1 adopt
               files    dl 4 · desk 0 · 309.5 GB free
               net      ↓ 1 KB/s · ↑ 1 KB/s · vpn on
   ⌥⌘ 1 2 3 H  system   np open · 100% ac · 5 apps · miru 2/2
               agents   ● 1 working · 1 idle · 2 subagents
 ──────────────────────────────────────────────────────────────────────────────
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

Everything above the divider is a pinned Ghostty split (`yzkr-header`); everything below scrolls natively in Ghostty (`yzkr-lines` + zsh). Subtle left-side shortcut hints (`⌥⌘ 1 2 3 H`) sit beneath the 6-row sinking sun.

## Live header architecture (`yzkr-header` v3)

Built in Rust (`terminal/lines/src/bin/yzkr-header/`) for minimal CPU and instant responsiveness. Uses **fixed-coordinate single-column rows** so values update in place without horizontal or vertical jitter, and immediately bounces focus/divider drags back to the shell.

- **Three explicit height modes (`STRIP = 2`, `DEFAULT = 8`, `EXPANDED = 15`):**
  - `STRIP` (`2` rows, `⌥⌘1`): compact brand/greeting/`HH:MM` clock + active status strip.
  - `DEFAULT` (`8` rows, `⌥⌘2`): calm single-column everyday view (`work`, `kaika`, `files`, `net`, `system`, `agents`) beside the 6-row sun and subtle shortcut hints.
  - `EXPANDED` (`15` rows, `⌥⌘3`): adds fuller session/service detail lines without reintroducing noisy CPU/core/top charts (which live in [`miru state`](miru.md)).
  - `Toggle` (`⌥⌘H`): cycles/hides between active and strip/collapsed state cleanly.
- **Instant zero-leak mode switching:** `yzkr-lines` intercepts `⌥⌘1`, `⌥⌘2`, `⌥⌘3`, and `⌥⌘H` before bytes ever reach zsh (zero escape-sequence leakage onto the prompt), atomically writes the per-shell `mode-<pid>` control file in `~/Library/Caches/yzkr-terminal/`, and notifies the Ghostty split resize. The `header` shell helper (`header strip|default|expanded|toggle`) writes the exact same `mode-<pid>` IPC file so keyboard shortcuts, CLI commands, and [`fuda`](fuda.md)'s `YZKR` popover controls share one single source of truth.
- **Calm visual discipline:** `HH:MM` clock with **no seconds** (eliminating 1 Hz visual ticking noise), restrained lavender/muted-purple chrome where **cyan** marks active/connected state and **orange** marks items needing attention, single-line `net` (`↓ / ↑ + vpn`), generic `agents` row (provider-agnostic, replacing the earlier Claude-only row), and **zero CPU / per-core / top-process graphs** (all deep machine telemetry belongs to [`miru state`](miru.md)).
- **Event-driven updates (`kqueue` + `SIGWINCH`):** watches external status and control files (`~/.kaika/status.json`, per-shell `ws-<pid>.json` and `mode-<pid>`, and `~/.local/state/miru/status.json`) via `kqueue` (`EVFILT_VNODE`) for immediate zero-polling refresh whenever state changes, and uses a non-blocking `SIGWINCH` self-pipe for instant redraw on resize.
- **Flicker-free rendering (`DEC ?2026`):** wraps every frame in Synchronized Output escape sequences (`\x1b[?2026h` … `\x1b[?2026l`) so Ghostty commits the entire header atomically with zero tearing or cursor flash.
- **Shared probe cache:** slower external probes (`np whoami`, `pmset`, VPN route check, Dock app count, `Downloads`/`Desktop` counts) run asynchronously off the render loop and share results across Ghostty windows via `~/Library/Caches/yzkr-terminal`.

### Data sources and `status.json` IPC

| Line | Source | Refresh trigger |
|---|---|---|
| Sun logo, `HH:MM` clock (no seconds), uptime | Read directly from macOS APIs/sysctl | Clock minute / calm frame tick |
| `work` | Live shell workspace state (`ws-<pid>.json`: `cwd`, git branch/status, folder counts) written atomically by zsh hooks | Instant via `kqueue` `EVFILT_VNODE` |
| `kaika` | `~/.kaika/status.json` — full inventory (`apps`/`tools`/`addons`), upgrades, `needs_adopting`, and `new` items (kept current by `kaika schedule on`) | Instant via `kqueue` `EVFILT_VNODE` |
| `files` | `Downloads` & `Desktop` clutter item counts + free disk space | Async probe / disk stat |
| `net` (`↓ / ↑ + vpn`) | Single-line macOS interface throughput counters + default-route VPN tunnel check | `PF_ROUTE` + calm counter sample |
| `system` (`np` · `power` · apps · `miru`) | `np whoami` status word only — never reads vault items — `pmset -g batt`, Dock apps, and [`miru`](miru.md) supervised services via `~/.local/state/miru/status.json` | Async probe cache + `kqueue` (`miru`) |
| `agents` | Generic AI session/subagent summary — reads `"agents"` from `~/.local/state/miru/status.json` once `miru` v1 ships (with direct local session-file fallback in the meantime) | Instant via `kqueue` `EVFILT_VNODE` |
| Header mode (`2` / `8` / `15` / toggle) | Per-shell `mode-<pid>` written atomically by `yzkr-lines` (`⌥⌘1/2/3/H`), `header` shell helper, or `fuda`'s `YZKR` popover | Instant via `kqueue` `EVFILT_VNODE` |
| Deep CPU / cores / memory / top hogs | **Not in header** — owned by [`miru state`](miru.md) live view | On demand (`miru state`) |

**`~/.kaika/status.json` layout** (produced atomically by `kaika`; follows additive evolution in [../CONVENTIONS.md](../CONVENTIONS.md)):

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

## Immediate Finder replacement (`yazi` + macOS Quick Look)

Everyday file browsing inside Ghostty pairs **`yazi`** (installed via `kaika install yazi`, themed to match the synthwave palette, using Ghostty's native image protocol for inline previews and shell-cd-on-exit wrapper) with **macOS Quick Look** for instant full-fidelity previews of PDFs, images, and documents without leaving the keyboard. Tracked in [../TOMAKE.md](../TOMAKE.md).

## Window, font and colors (`terminal/ghostty.conf`)

- **Size & `fuda` alignment:** Ghostty stays **Compact** in [`fuda`](fuda.md) (`1251 × 938` pt at 100% margin on the 1710 × 1112 MacBook screen). `terminal/ghostty.conf` is tuned to open at approximately this Compact size and centered, so Ghostty and `fuda` agree seamlessly without a post-launch resize jump.
- **Transparency, blur & titlebar:** `background-opacity = 0.82`, `background-blur = 30`. `macos-titlebar-style = transparent` stays as-is until [`fuda`](fuda.md)'s `YZKR` menu bar item ships (v2.1), at which point `terminal/ghostty.conf` flips to `macos-titlebar-style = hidden`.
- **Font:** Ghostty's built-in **JetBrains Mono** (`font-size = 13`), with Japanese glyphs (`おかえり`) falling back cleanly to the system font.
- **Colors (v3 restrained lavender/muted-purple palette):**

| Use | Color |
|---|---|
| Background | `#1a0f2b` |
| Primary text | `#f2dcff` |
| Brand accent (`YZKR / / home base`), folder highlight | `#ff4fa3` (hot pink, used sparingly) |
| Dot, sun yellow highlights, prompt arrows, `done` | `#ffe680` (sun yellow) |
| Restrained chrome (`おかえり`, labels, system line, prompt strokes) | `#b58cff` (lavender / purple) |
| Muted metadata (shortcut hints, line count, run time, idle state) | `#9c85b8` (muted purple) |
| Active / connected state (`vpn on`, working agents, links, running dot) | `#7ad7ff` (cyan) |
| Attention / warnings (dirty git, upgrades, `needs_you`, adopt alerts) | `#ffa45c` (orange) |
| Failed closing arrow, `failed`, `stopped` | `#ff4f7b` (red-pink) |

## Approaches

**Chosen: Ghostty with its own split as the header** (replaced an earlier Ghostty + `tmux` build on 2026-12-03 so scrolling, selection, and `⌘K` stay native to Ghostty). `session.zsh` asks `ghostty.js` to create the header split, `yzkr-lines` counts output lines transparently and intercepts `⌥⌘1/2/3/H` with zero leakage, and `yzkr-header` draws the live view. **SketchyBar is dropped** — menu bar chrome and the `YZKR` popover are owned natively by [`fuda`](fuda.md).

- **Future host fallback (Kitty):** Because `yzkr-header`, `yzkr-lines`, and `terminal/zsh/.zshrc` are terminal-agnostic (SoC), **Kitty** remains a clean fallback host if Ghostty ever hits a hard limit, though Ghostty stays the chosen host.
- **Future Zen Compact-Mode sidebar:** Recorded as a reusable zero-reflow floating overlay drawer in [fuda.md](fuda.md) (v2.4) rather than a tiling terminal split, so a file-tree navigator (or companion sidebars for apps like Antigravity / Claude Code Desktop) never shifts terminal text.

## Build status

| Step | Scope | Status |
|---|---|---|
| 1 | Window, colors, pinned header split, prompt and closing lines | **Built** |
| 2 | Live values (`work`, `kaika`, `files`, `net`, `system`, `agents`), v3 calm single-column `8 / 15 / 2` header & zero-leak `⌥⌘1/2/3/H` keybind interception | **Built** |
| 3 | `miru` background supervisor, `miru state` telemetry view & unified `agents` header feed | **Designed** ([miru.md](miru.md)) |
| 4 | `terminal/install` & `terminal/uninstall` scripts (via `kaika`, `-n`/`-y`, backups, `.command` association) | **Built** |
| 5 | Companion CLIs (NordPass/NordVPN wrappers, YT Music CLI / `fuda` popover player, etc.) | **Backlog** ([../TOMAKE.md](../TOMAKE.md)) |

## Install script (`terminal/install` & `terminal/uninstall`)

- Installs Ghostty, Rust toolchain, and dependencies strictly through `kaika` (bootstrapping `kaika` first if missing).
- Follows `-n` / `--dry-run` and `-y` / `--yes` per [../CONVENTIONS.md](../CONVENTIONS.md).
- Installs assets to `~/.local/share/yzkr-terminal`, backs up replaced configs, makes Ghostty open `.command` files and take Terminal's Dock slot (while leaving Terminal.app untouched as fallback). Idempotent on re-run; `terminal/uninstall` restores backups.

## Constraints

- Apple-silicon Mac, macOS 27, zsh, Homebrew.
- `np` line shows lock/unlock status only; never reads, displays or stores vault items.
- Header never blocks the prompt: slow probes run asynchronously and share cached results.
