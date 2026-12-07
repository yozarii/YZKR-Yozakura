# YZKR terminal home screen

Ghostty with a pinned header split, a two-line prompt, and a closing line under each command.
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
| `ghostty.conf` | Window size and position (centered inside `fuda`'s `1251 × 938` pt Compact frame), transparency, blur, colors |
| `session.zsh` | Starts one window: asks for the header split, then becomes your shell |
| `ghostty.js` | The few things asked of Ghostty through its scripting |
| `lines/` | The Rust programs: `yzkr-lines` passes the shell through and counts its output; `yzkr-header` is the event-driven live header |
| `install`, `uninstall`, `setup.zsh` | Set this up as the everyday terminal, or undo it (including clearing the cache) |
| `zsh/.zshrc` | Loads your `.zshrc`, emits OSC 7 / OSC 133 shell integration, and draws the prompt and closing line |

## Using it

- Scrolling, selecting, copying and ⌘K are Ghostty's own.
- Clicking the header or moving the divider is undone at once.
- A new Ghostty window or tab (`⌘N`, `⌘T`) gets its own header and inherits the current working directory via OSC 7.
- Ghostty stays running after the last window closes, so the next one opens faster. ⌘Q quits it.
- ⌘W closes the tab with its header, and `exit` does the same. Nothing asks for confirmation, also not while a command runs.
- ⌘↑ and ⌘↓ jump between prompts (via OSC 133 `A`/`B`/`C`/`D`).

## Not done yet

- Background processes you start yourself and music (they come with `miru` and the player).
- `miru`.

## The header

`yzkr-header` runs on a single macOS `kqueue` event loop (monitoring shell exit via `EVFILT_PROC`,
window resizes via `SIGWINCH`, directory changes via `EVFILT_VNODE`, power source changes via
`notify_register_file_descriptor`, routing changes via `PF_ROUTE`, and background worker completion).
Every frame is wrapped in DEC Synchronized Output and emits only lines that changed. It is 11 lines
high, 8 in a lower window and 2 in a very low one, and adapts its column widths cleanly down to ~110 columns.

| Line | Source | Looked up |
|---|---|---|
| `cpu`, `cores`, `memory`, `down`, `up` | read from macOS Mach / interface counters directly (smoothed) | every ~333 ms (3 Hz) |
| time, uptime | system clock and boot time | every second |
| `busiest`, process count | your own processes that used the most processor time | every 3 seconds |
| `disk` (on `power` line) | free space on `$HOME` volume | every 15 seconds |
| `claude` | state, title and folder of running Claude Code sessions, from `~/.claude/sessions` (mtime-cached) | on directory change (`EVFILT_VNODE`), active sessions checked every second |
| `running` | apps in the Dock (`lsappinfo`), and process count | every 10 seconds (apps), every 3 seconds (processes) |
| `power` | battery from `pmset -g batt`, then free disk space | on power-source notification (`notify_register_file_descriptor`), 60 s fallback |
| `np` | `np whoami`, reduced to a state word; vault items are never read | on `np.poke` after each `np` command (`EVFILT_VNODE`), and every 2 minutes |
| `kaika` | how many are outdated or wait to be adopted, which ones, and the installed apps, from `~/.kaika/status.json`, which `kaika schedule on` keeps current | on directory change (`EVFILT_VNODE`) |
| `vpn` | whether the default route is a tunnel (any VPN counts) | on routing table change (`PF_ROUTE`), 60 s fallback (10 s if unavailable) |

Values that need another program are looked up on background threads with atomic lock files and
cached in `~/Library/Caches/yzkr-terminal`, shared across all windows so multiple windows never
duplicate subprocesses and all windows redraw immediately when any cache file updates.

## Known limits

- The `np` state is matched from the wording of `np whoami`.
- The `claude` line reads files in Claude Code's own format, which an update of it may change.
- `busiest` cannot see other users' processes, so system ones are missing.
- Line counts are printed lines, however often they wrap. Progress bars that redraw in place count as one.
- Full-screen programs run below the header, not over it.
- The header is found through Ghostty's scripting, which answers for one running Ghostty. If another
  instance answers, the window opens without a header and says so.
- Keys typed in the instant after clicking the header are lost.
