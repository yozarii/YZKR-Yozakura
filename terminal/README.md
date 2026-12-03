# YZKR terminal home screen

Ghostty with a pinned header split, a two-line prompt, and a closing line under each command.
Design: [../docs/design/terminal-home.md](../docs/design/terminal-home.md).

## Run

```bash
kaika install cask:ghostty
cargo build --release --manifest-path terminal/lines/Cargo.toml
bin/yzkr-home
```

It reads only the files in this folder (plus your own zsh files) and changes no settings. Terminal.app is untouched.

| File | What it does |
|---|---|
| `ghostty.conf` | Window size and position, transparency, blur, colors |
| `session.zsh` | Starts one window: asks for the header split, then becomes your shell |
| `header.zsh` | Draws the header, keeps its height and hands focus back to the shell |
| `ghostty.js` | The few things asked of Ghostty through its scripting |
| `lines/` | `yzkr-lines`, a small Rust program that passes the shell through and counts its output |
| `status.zsh` | Looks up `np`, `kaika` and `vpn` in the background, cached in `~/Library/Caches/yzkr-terminal` |
| `zsh/.zshrc` | Loads your `.zshrc`, then the prompt and closing line |

## Using it

- Scrolling, selecting, copying and ⌘K are Ghostty's own.
- Clicking the header or moving the divider is undone at once.
- A new Ghostty window or tab gets its own header and shell.
- ⌘W closes the tab with its header, and `exit` does the same. Nothing asks for confirmation, also not while a command runs.
- ⌘↑ and ⌘↓ jump between prompts.

## Not done yet

- The `running` line (it comes with `miru`). Music is blank.
- `miru` and the install script.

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
