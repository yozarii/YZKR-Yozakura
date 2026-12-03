# YZKR terminal home screen

Ghostty with a pinned header split, a two-line prompt, and a closing line under each command.
Design: [../docs/design/terminal-home.md](../docs/design/terminal-home.md).

## Install

```bash
terminal/install
```

It shows its plan and asks first (`-n` only shows it, `-y` does not ask). It installs what is missing through
`kaika`, copies this folder to `~/.local/share/yzkr-terminal`, makes plain Ghostty open this terminal, adds
`~/Applications/Terminal.app` so Spotlight finds it as "Terminal" (Apple's Terminal stays, with the same name), hands `.command` files to Ghostty and puts Ghostty in
Terminal's place in the Dock. Run it again to update. `terminal/uninstall` undoes all of it except installed
software. Terminal.app itself stays.

To try a checkout without installing: build the counter with
`cargo build --release --manifest-path terminal/lines/Cargo.toml`, then run `bin/yzkr-home` while no other
Ghostty is running.

| File | What it does |
|---|---|
| `ghostty.conf` | Window size and position, transparency, blur, colors |
| `session.zsh` | Starts one window: asks for the header split, then becomes your shell |
| `header.zsh` | Draws the header, keeps its height and hands focus back to the shell |
| `ghostty.js` | The few things asked of Ghostty through its scripting |
| `lines/` | Two small Rust programs: `yzkr-lines` passes the shell through and counts its output; `yzkr-term` is what that Terminal.app runs |
| `status.zsh` | Looks up `np`, `kaika` and `vpn` in the background, cached in `~/Library/Caches/yzkr-terminal` |
| `install`, `uninstall`, `setup.zsh` | Set this up as the everyday terminal, or undo it |
| `zsh/.zshrc` | Loads your `.zshrc`, then the prompt and closing line |

## Using it

- Scrolling, selecting, copying and ⌘K are Ghostty's own.
- Clicking the header or moving the divider is undone at once.
- A new Ghostty window or tab gets its own header and shell.
- Ghostty stays running after the last window closes, so the next one opens faster. ⌘Q quits it.
- Spotlight orders results by what you pick: if Apple's Terminal comes first for "term", choose the other one.
- ⌘W closes the tab with its header, and `exit` does the same. Nothing asks for confirmation, also not while a command runs.
- ⌘↑ and ⌘↓ jump between prompts.

## Not done yet

- The `running` line (it comes with `miru`). Music is blank.
- `miru`.

## Status lines

| Line | Source | Looked up |
|---|---|---|
| `np` | `np whoami`, reduced to a state word; vault items are never read | every 2 minutes |
| `kaika` | `kaika outdated --json` | every 6 hours, and when kaika's manifest changes |
| `vpn` | whether the default route is a tunnel (any VPN counts) | every 10 seconds |

## Known limits

- `locked` and `unlocked` for `np` are matched from its wording and have only been seen signed out.

- Line counts are printed lines, however often they wrap. Progress bars that redraw in place count as one.
- Full-screen programs run below the header, not over it.
- The header is found through Ghostty's scripting, which answers for one running Ghostty. If another
  instance answers, the window opens without a header and says so.
- Keys typed in the instant after clicking the header are lost.
