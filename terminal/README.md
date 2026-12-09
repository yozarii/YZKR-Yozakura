# YZKR terminal home screen

Ghostty with a pinned calm Home Base header split, a two-line prompt, and a closing line under each command.
Design: [../docs/design/terminal-home.md](../docs/design/terminal-home.md).

## Install

```bash
terminal/install
```

It shows its plan and asks first (`-n` only shows it, `-y` does not ask). It installs what is missing through
`kaika`, copies this folder to `~/.local/share/yzkr-terminal`, makes plain Ghostty open this terminal, hands
`.command` files to Ghostty and puts Ghostty in Terminal's place in the Dock. Run it again to update.
`terminal/uninstall` undoes all of it except installed software. Terminal.app itself stays.

To try a checkout without installing: build `yzkr-lines` and `yzkr-header` with
`cargo build --release --manifest-path terminal/lines/Cargo.toml`, then run `bin/yzkr-home` while no other
Ghostty is running.

| File | What it does |
|---|---|
| `ghostty.conf` | Window size and position (centered inside `fuda`'s `1251 × 938` pt Compact frame), transparency, blur, colors, and header height keybinds (`⌥⌘1`/`2`/`3`/`H`) |
| `session.zsh` | Starts one window: asks for the header split, then becomes your shell |
| `ghostty.js` | The few things asked of Ghostty through its scripting |
| `lines/` | The Rust programs: `yzkr-lines` passes the shell through, counts output lines, and intercepts header shortcuts; `yzkr-header` is the event-driven live header |
| `install`, `uninstall`, `setup.zsh` | Set this up as the everyday terminal, or undo it (including clearing the cache) |
| `zsh/.zshrc` | Loads your `.zshrc`, emits OSC 7 / OSC 133 shell integration, writes the per-tab workspace feed, provides the `header` command, and draws the prompt and closing line |

## Using it

- Scrolling, selecting, copying and ⌘K are Ghostty's own.
- Clicking the header or moving the divider is undone at once.
- A new Ghostty window or tab (`⌘N`, `⌘T`) gets its own header and inherits the current working directory via OSC 7.
- Ghostty stays running after the last window closes, so the next one opens faster. ⌘Q quits it.
- ⌘W closes the tab with its header, and `exit` does the same. Nothing asks for confirmation, also not while a command runs.
- ⌘↑ and ⌘↓ jump between prompts (via OSC 133 `A`/`B`/`C`/`D`).
- Switch header height anytime via keyboard shortcuts (intercepted by `yzkr-lines` so they never reach the shell) or the `header` shell command:
  - `⌥⌘1` / `header strip` / `header 2` — 2-row pulse strip (`STRIP`)
  - `⌥⌘2` / `header default` / `header 8` — 8-row calm default (`DEFAULT`)
  - `⌥⌘3` / `header expand` / `header 15` — 15-row detail drawer (`EXPANDED`)
  - `⌥⌘H` / `header` / `header toggle` — toggle between `DEFAULT` and `EXPANDED` (or return from `STRIP` to `DEFAULT`)

## The header (v3)

`yzkr-header` is a calm, single-column **Home Base** dashboard driven by a single macOS `kqueue` event
loop (monitoring shell exit via `EVFILT_PROC`, window resizes via `SIGWINCH`, directory changes via
`EVFILT_VNODE`, power source changes via `notify_register_file_descriptor`, routing changes via `PF_ROUTE`,
and background worker completion). Every frame is wrapped in DEC Synchronized Output and emits only lines
that changed.

By Single Responsibility Principle (SRP), deep live CPU/core/process telemetry lives in `miru state` rather
than the always-visible header; `yzkr-header` stays calm and lightweight with an `HH:MM` clock (no seconds),
a restrained lavender/muted palette (cyan only for active/connected states, orange only for items needing
attention), and three fixed heights: `DEFAULT` (8 rows), `EXPANDED` (15 rows), and `STRIP` (2 rows,
automatic when a window is under 16 rows tall).

| Row | Mode | Source | Looked up |
|---|---|---|---|
| title + clock | all | `YZKR / / home base · おかえり` and local `HH:MM AM/PM` clock | minute change (1 s loop) |
| `work` | default, expanded | active shell `cwd`, git branch/dirty/ahead-behind, last exit code (`ws-<pid>.json`), and immediate file/dir counts (skipping `.git`) | instant via `EVFILT_VNODE` on cache dir; folder counts refreshed every 15 s |
| `kaika` | default, expanded | outdated/adopt health and installed inventory from `~/.kaika/status.json` (`kaika schedule on`) | on directory change (`EVFILT_VNODE`) |
| `agents` | default, expanded | provider-agnostic active AI sessions (`working`, `needs you`, `idle`, subagent count): prefers `miru`'s unified `agents` feed, falling back to local `~/.claude/sessions` (mtime-cached) | on directory change (`EVFILT_VNODE`), active sessions checked every second |
| `net` | default, expanded | smoothed Ethernet/Wi-Fi down/up rates and default-route VPN tunnel state | ~500 ms (counters) / `PF_ROUTE` (VPN) |
| `files` | default, expanded | visible (non-dotfile) counts in `~/Downloads` and `~/Desktop`, plus free space on `$HOME` volume | every 15 seconds |
| `system` | default, expanded | battery (`pmset -g batt`), memory used/total (Mach VM stats), and `np whoami` vault state (vault items are never read) | `notify_register_file_descriptor` / ~500 ms (RAM) / `np.poke` |
| `sessions` | expanded | top 2 active AI agent sessions/threads with provider, subagents, and age | same as `agents` |
| `updates` | expanded | exact `kaika` outdated and to-adopt package names | same as `kaika` |
| `services` | expanded | supervised services and failed/attention jobs from `~/.local/state/miru/status.json` (`MIRU_STATE` override) | on directory change (`EVFILT_VNODE`) |
| `apps` | expanded | open Dock app count (`lsappinfo`) and pointer to `miru state` | every 10 seconds |
| `host` | expanded | macOS version, shell, architecture, uptime, and process count | 1 s (uptime) / 5 s (process count) |

Values that need another program are looked up on background threads with atomic lock files and
cached in `~/Library/Caches/yzkr-terminal`, shared across all windows so multiple windows never
duplicate subprocesses and all windows redraw immediately when any cache file updates.

## Known limits

- The `np` state is matched from the wording of `np whoami`.
- The local Claude fallback reads files in Claude Code's own format, which an update of it may change.
- Line counts are printed lines, however often they wrap. Progress bars that redraw in place count as one.
- Full-screen programs run below the header, not over it.
- The header is found through Ghostty's scripting, which answers for one running Ghostty. If another
  instance answers, the window opens without a header and says so.
- Keys typed in the instant after clicking the header are lost.
