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

To try a checkout without installing: build the counter with
`cargo build --release --manifest-path terminal/lines/Cargo.toml`, then run `bin/yzkr-home` while no other
Ghostty is running.

| File | What it does |
|---|---|
| `ghostty.conf` | Window size and position, transparency, blur, colors |
| `session.zsh` | Starts one window: asks for the header split, then becomes your shell |
| `ghostty.js` | The few things asked of Ghostty through its scripting |
| `lines/` | The Rust programs: `yzkr-lines` passes the shell through and counts its output, `yzkr-header` is the live header |
| `install`, `uninstall`, `setup.zsh` | Set this up as the everyday terminal, or undo it |
| `zsh/.zshrc` | Loads your `.zshrc`, then the prompt and closing line |

## Using it

- Scrolling, selecting, copying and ⌘K are Ghostty's own.
- Clicking the header or moving the divider is undone at once.
- A new Ghostty window or tab gets its own header and shell.
- Ghostty stays running after the last window closes, so the next one opens faster. ⌘Q quits it.
- ⌘W closes the tab with its header, and `exit` does the same. Nothing asks for confirmation, also not while a command runs.
- ⌘↑ and ⌘↓ jump between prompts.

## Not done yet

- Background processes you start yourself and music (they come with `miru` and the player).
- `miru`.

## The header

It redraws each second, and at once when the window changes size. It is 11 lines high, 8 in a
lower window and 2 in a very low one.

| Line | Source | Looked up |
|---|---|---|
| time, uptime, `cpu`, `cores`, `memory`, free disk space | read from macOS directly | every second |
| `down`, `up` | traffic of the Ethernet and Wi-Fi interfaces | every second |
| `busiest` | your own processes that used the most processor time | every 3 seconds |
| `claude` | state, title and folder of running Claude Code sessions, from `~/.claude/sessions` | every second |
| `running` | apps in the Dock, and all processes | every 10 seconds, processes every second |
| `power` | battery from `pmset -g batt`, then the free disk space | every 30 seconds |
| `np` | `np whoami`, reduced to a state word; vault items are never read | after each `np` command, and every 2 minutes |
| `kaika` | how many are outdated or wait to be adopted, which ones, and the installed apps, from `~/.kaika/status.json`, which `kaika schedule on` keeps current | when the file changes |
| `vpn` | whether the default route is a tunnel (any VPN counts) | every 10 seconds |

Values that need another program are looked up on the side and cached in
`~/Library/Caches/yzkr-terminal`, shared by all windows.

## Known limits

- The `np` state is matched from the wording of `np whoami`.
- The `claude` line reads files in Claude Code's own format, which an update of it may change.
- `busiest` cannot see other users' processes, so system ones are missing.
- Line counts are printed lines, however often they wrap. Progress bars that redraw in place count as one.
- Full-screen programs run below the header, not over it.
- The header is found through Ghostty's scripting, which answers for one running Ghostty. If another
  instance answers, the window opens without a header and says so.
- Keys typed in the instant after clicking the header are lost.
