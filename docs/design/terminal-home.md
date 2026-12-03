# Terminal home screen and `miru` (design, 2026-12-03)

Status: **draft for review.** The look and behavior below are agreed. How to build it is **not decided** (see Approaches). No code yet.

## Intent

The terminal becomes a main part of the daily tech routine, used for basically everything: opening and installing apps, GitHub, notes, files, passwords, music, and more. It should look as good as the customized terminals many Linux users have, and behave the way its owner wants.

## Goals

- A synthwave look that matches the current wallpaper ("Cyberpunk Aesthetic": purple dusk, pink, orange-yellow sun).
- A title bar (close, minimize, fullscreen) with the same color and transparency as the rest of the window.
- A pinned top section that always shows the chosen information.
- A pinned folder line that starts a continuous bracket, with every command and its output hanging from it.
- Long-running processes that don't tie up the prompt, reachable through `miru`.

## Non-goals (for this piece)

- A file browser to replace Finder, notes, GitHub tools, a YouTube Music player. Each gets its own design later.
- Desktop window tiling and Zen Browser styling.

## Anti-goals

- A traditional explorer-style file view.
- A top section or bracket that breaks colors, interactive programs or full-screen apps.

## Layout

```text
 ● ● ●
  (sun)   YZKR / / home base     ●     おかえり        9:41 PM
          macOS 27.2 · zsh · Apple silicon
          np        locked
          kaika     3 upgrades
          vpn       connected
          running   3 · dc, claude code, yt music
          ♫ track · artist
 ──────────────────────────────────────────────────────────
 ╭─ ~/YZKR/kaika on main                 <- pinned
 │                                       <- scrolls from here
 ├─❯ ls -1
 ├─╮
 │ │  CHANGELOG.md
 │ │  Cargo.lock
 │ │  Cargo.toml
 │ │  README.md
 ├─╯ done · 4 lines
 │
 ├─❯ cat nope.txt
 ├─╮
 │ │  cat: nope.txt: No such file or directory
 ├─╯ failed · 1 line
 │
 ╰─❯ █
```

Values are examples.

## Top section

| Item | Behavior |
|---|---|
| Sun logo | Left of the text |
| First line | `YZKR / / home base`, five spaces, a large dot `●`, five spaces, `おかえり` |
| Time | 12-hour, far right of the first line |
| System | macOS version, shell, chip |
| `np` | NordPass CLI status, own line |
| `kaika` | Number of available upgrades, own line |
| `vpn` | VPN status (NordVPN is installed), own line |
| `running` | Only shown when something runs in the background; count and names. Turns into a red `stopped` if a process crashes |
| Music | Current track; stays empty until the YouTube Music player exists |

Battery was suggested and not added. Other ideas, undecided: free disk space, next calendar event, GitHub notifications.

## Folder line and bracket

- The folder line is pinned under the top section and is the start of the bracket. A divider separates it from the top section, nothing separates it from the bracket.
- The folder changes only when the directory changes. Git branch and changed-file count refresh after each command (proposed, so they don't go stale).
- Each command branches off the main line. All output goes in its own inner bracket, however short.
- The inner bracket closes with `done · N lines` or `failed · N lines`.
- A command that prints nothing (such as `cd`) gets no inner bracket.
- The bracket always closes at the prompt being typed in.
- Interactive and full-screen programs take over normally.

## Long-running processes and `miru`

`miru` (見る, "to look, to watch") is the command for processes running to the side. It avoids the Unix tool name `watch`. On 2026-12-03 no command on this Mac and no Homebrew formula or cask was named `miru`; other sources were not checked.

| Kind | Examples | On start |
|---|---|---|
| Background service | Desktop Commander | Goes to the side; the prompt stays free |
| Full-screen app | Claude Code, YouTube Music | Opens in its own tab; leaving the tab keeps it running |

- `miru` lists processes with name, status and running time.
- `miru <name>` fuzzy-matches the name and opens that process in a **new tab**. Several matches show a short pick list.
- `miru <name> side` opens it beside the current view instead (proposed).
- Which commands go to the side comes from a short list the owner controls, not from guessing by run time. A shortcut or prefix sends anything else there.
- Starting a service shows `started in the background · type "miru" to watch`.
- Statuses such as `waiting on you` need support per app; without it the status is just `running`.

```text
 ├─❯ miru
 ├─╮
 │ │  NAME                STATUS            TIME
 │ │  desktop commander   ● running         2h 14m
 │ │  claude code         ● waiting on you  38m
 │ │  yt music            ● playing         1h 02m
 ├─╯ done · 4 lines
```

## Colors

Picked by eye from a small preview of the wallpaper; sample exact shades when building.

| Use | Color |
|---|---|
| Background | `#1a0f2b` |
| Text | `#f2dcff` |
| `YZKR / / home base`, labels | `#ff4fa3` (hot pink) |
| Dot, time, `done` | `#ffe680` (sun yellow) |
| `おかえり`, main bracket line | `#b58cff` (purple) |
| Warnings such as upgrade count | `#ffa45c` (orange) |
| `failed`, `stopped` | `#ff4f7b` (red-pink) |
| Links, music, connected | `#7ad7ff` (cyan) |

## Approaches

| | A. Existing tools | B. Own program inside a terminal | C. Design fork of an existing terminal |
|---|---|---|---|
| How | Ghostty, `tmux`, Starship, scripts | A Rust program running zsh, inside Ghostty | Change an open-source terminal's own code |
| Top section and folder line | A fixed pane, limited layout | Drawn as sketched | Drawn as sketched, by the app itself |
| Bracket | Weak spot: output must be intercepted | Natural: output passes through the program | Can be drawn around output without altering it, if command boundaries are reported by the shell |
| Title bar | Ghostty settings | Ghostty settings | Fully ours |
| Cost | Least work | Much more work; scrolling, copy and resize are ours | Must learn the codebase and keep merging upstream changes |

**Current state:** B was recommended over A. C was raised afterwards as a possibility. **Nothing is chosen.**

Candidates for C (verify licenses and features before choosing):

- **Ghostty** (MIT): Zig core, Swift macOS app. Closest to the wanted title bar.
- **WezTerm** (MIT): Rust, scriptable in Lua. Closest to the `kaika` skill set; test how far scripting gets before forking.
- **kitty** (GPL-3.0): C and Python. A distributed fork must stay GPL.
- **Alacritty** (Apache-2.0): Rust, small, no built-in tabs.

## First step

A throwaway test of the hardest part, in the chosen approach: pinned top and folder line with bracketed output that keeps colors, scrolls correctly and lets full-screen apps work. If B or C fails it, fall back to A. Terminal.app stays available throughout.

## Constraints

- Apple-silicon Mac, macOS 27, zsh, Homebrew.
- The `np` line shows status only. The home screen never reads, shows or stores vault items.
- The top section must not slow down the prompt: slow checks run in the background and are cached.

## Open questions

1. Approach: A, B or C, and for C which terminal.
2. Do background processes survive closing the window? (Proposed: yes.)
3. Font (needs Japanese characters to line up; a Nerd Font if icons are used).

## Left to the builder

- How `np` and VPN status are detected (not yet verified).
- How often each item refreshes. `kaika outdated --json` needs the network.
- Behavior in narrow or short windows.
- How very long output and its line count are handled.

## Later pieces (proposed order)

1. This home screen, including shortcuts for opening apps, installs through `kaika` and passwords through `np`.
2. Files: a Finder replacement.
3. Notes: open, organize, quick edits.
4. GitHub: profile and repos, building on `gh`.
5. YouTube Music: custom TUI/CLI.
