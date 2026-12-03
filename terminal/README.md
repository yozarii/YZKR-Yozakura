# YZKR terminal home screen

Ghostty with `tmux` inside: a pinned header, a two-line prompt, and a closing line under each command.
Design: [../docs/design/terminal-home.md](../docs/design/terminal-home.md).

## Run

```bash
kaika install cask:ghostty
kaika install brew:tmux
bin/yzkr-home
```

It reads only the files in this folder (plus your own zsh files) and changes no settings. Terminal.app is untouched.

| File | What it does |
|---|---|
| `ghostty.conf` | Window size and position, transparency, blur, colors |
| `tmux.conf` | Pinned header, mouse selection and scrolling |
| `session.zsh` | Builds one window: header pane above the shell pane |
| `header.zsh` | Draws the header |
| `zsh/.zshrc` | Loads your `.zshrc`, then the prompt and closing line |

## Using it

- Selecting with the mouse copies. Typing while scrolled up returns to the prompt.
- Hold Shift while dragging for Ghostty's own selection.
- A new Ghostty window or tab gets its own header and shell.

## Not done yet

- `np`, `kaika`, `vpn` and `running` show `—`. Music is blank.
- `miru` and the install script.

## Known limits

- Line counts are screen rows, so a wrapped line counts more than once.
- Counts for very long output can be too low, since only about 100,000 rows are kept. Near that size they show `+`.
  Once the scrollback is full, counts above about 10,000 rows can also be too low.
- Full-screen programs run below the header, not over it.
