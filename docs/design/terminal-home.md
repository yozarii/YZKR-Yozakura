# Terminal home screen and `miru` (design, 2026-12-03)

Status: **step 1 is built** in [`terminal/`](../../terminal/README.md) with Ghostty, started with `bin/yzkr-home`. The header is a live view of the Mac; The install script is `terminal/install`; `miru` is not built.

## Intent

The terminal becomes a main part of the daily tech routine, used for basically everything: opening and installing apps, GitHub, notes, files, passwords, music, and more. It should look as good as the customized terminals many Linux users have, and behave the way its owner wants.

## Goals

- It just works: no annoyances, nothing breaking because it was left unfinished, and the feel of a Mac app.
- Updates are easy and straightforward.
- A synthwave look that matches the current wallpaper ("Cyberpunk Aesthetic": purple dusk, pink, orange-yellow sun).
- A title bar (close, minimize, fullscreen) that blends into the window.
- A pinned top section that always shows the chosen information.
- Long-running processes that don't tie up the prompt, reachable through `miru`.

## Non-goals (for this piece)

- A file browser to replace Finder, notes, GitHub tools, a YouTube Music player. Each gets its own design later.
- Desktop window tiling and Zen Browser styling.

## Anti-goals

- A traditional explorer-style file view.
- A top section or closing line that breaks colors, interactive programs or full-screen apps.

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

Values are examples. Everything above the divider is pinned; everything below scrolls.

## Top section

| Item | Behavior |
|---|---|
| Sun logo | Left of the text, large, yellow to purple, its stripes sinking each second |
| First line | `YZKR / / home base`, five spaces, a large dot `●`, five spaces, `おかえり` |
| Time | 12-hour with seconds, far right of the first line |
| System | macOS version, shell, chip |
| `np` | NordPass CLI status, own line |
| `kaika` | Number of available upgrades, own line |
| `vpn` | VPN status (NordVPN is installed), own line |
| `running` | Number of apps and processes |
| `power`, `disk` | Battery and free space |
| Graphs | Processor, each core, memory, network down and up, busiest processes |
| `claude` | Running Claude Code sessions: needs you, working or idle, with title, folder and how long |
| Music | Current track; stays empty until the YouTube Music player exists |

The live view was asked for on 2026-12-05, and had to be as light and quick as possible, so the header is a Rust program. Ideas, undecided: next calendar event, GitHub notifications, processes `miru` tracks.

## Prompt and closing line

- Each command gets a two-line prompt: `╭─` with the user name, a middle dot `·`, the folder path (`~` for home) ending in `/`, and git details, then `╰─❯` with the command. The prompt scrolls with the output; the folder line is not pinned.
- Output prints plainly, with no side lines.
- A command that prints something ends with a closing line, `─❯` in the same columns as in `╰─❯`: `done` or `failed`, the line count and the run time (in milliseconds under a second).
- A command that prints nothing (such as `cd`) gets no closing line.
- A command that fails without printing anything still gets `─❯ failed`, so the failure is visible.
- Interactive and full-screen programs take over normally.

## Long-running processes and `miru`

`miru` (見る, "to look, to watch") is the command for processes running to the side. It avoids the Unix tool name `watch`. On 2026-12-03 no command on this Mac and no Homebrew formula or cask was named `miru`; other sources were not checked.

| Kind | Examples | On start |
|---|---|---|
| Background service | Desktop Commander | Goes to the side; the prompt stays free |
| Full-screen app | Claude Code, YouTube Music | Opens in its own tab; leaving the tab keeps it running |

- `miru` lists processes with name, status and running time, as plain output with a closing line.
- `miru <name>` fuzzy-matches the name and opens that process in a **new tab**. Several matches show a short pick list.
- `miru <name> side` opens it beside the current view instead (proposed).
- Which commands go to the side comes from a short list the owner controls, not from guessing by run time. A shortcut or prefix sends anything else there.
- Starting a service shows `started in the background · type "miru" to watch`.
- Statuses such as `waiting on you` need support per app; without it the status is just `running`.

```text
╭─ you · ~/YZKR/kaika/ on main !2
╰─❯ miru
NAME                STATUS       TIME
desktop commander   ● running    2h 14m
claude code         ● running    38m
 ─❯ done · 3 lines · 0.1s
```

## Window

- Size: 170 columns × 46 rows, always opened centered.
- Background 82% opaque with about 73% blur, carried over from the current Terminal.app profile.

## Colors

Picked by eye from a small preview of the wallpaper; sample exact shades when building.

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

| | Ghostty + `tmux` | WezTerm | Own program or app | Fork of a terminal |
|---|---|---|---|---|
| Pinned top | A `tmux` pane running a script | A WezTerm pane set up in Lua | Drawn by us | Drawn by the changed terminal |
| `miru` | `tmux` keeps processes alive after the window closes | Needs its own setup | Ours to build | Ours to build |
| Updates | Both tools update normally | Last stable release was February 2024 | Ours plus its libraries | Upstream changes must be merged |
| Risk | Copying and scrolling differ from other Mac apps unless configured | A header pane can be clicked or resized | Much more work | Most upkeep |

**Chosen: Ghostty with its own split as the header.** Ghostty + `tmux` was built first. Scrolling was awkward there because `tmux` holds the scrollback, so it was replaced on 2026-12-03: the header is a Ghostty split set up through Ghostty's scripting, scrolling and selecting are Ghostty's own, and a small Rust program (`terminal/lines`) counts output lines. The agreed look no longer needs output to be wrapped in brackets, so this needs little code of our own. How `miru` keeps processes alive is decided in its own project.

An earlier design wrapped all output in a continuous bracket with a pinned folder line. A throwaway Rust test showed that this could be built as an own program; the simpler prompt replaced it.

## First step

Build the window, colors, pinned header and prompt with closing lines. Test first:

- Counting output lines without altering output.
- Selecting, copying and scrolling.
- The header against clicks and divider dragging.

Terminal.app stays available throughout.

## Build order

1. Window, colors, pinned header, prompt and closing lines.
2. Real values for `np`, `kaika`, `vpn` and `running`.
3. `miru`.
4. The install script.
5. Later pieces, each with its own design: shortcuts for apps, installs and passwords; files; notes; GitHub; YouTube Music.

## Install script

`terminal/install` makes every change needed to use the new setup in place of Terminal.app; `terminal/uninstall` undoes it.

- All software (Ghostty, the Rust toolchain for the terminal's programs, the font and anything added later) is installed through `kaika`, not by calling Homebrew or downloading directly.
- If `kaika` is missing, the script builds it from `kaika/` and runs `kaika setup` first.
- It follows `kaika`'s flags: `-n` prints the plan and changes nothing, `-y` skips the confirmation. By default it shows the plan and asks.
- It puts the configuration in place, backing up any file it would replace, and makes Ghostty the everyday terminal: it takes Terminal's place in the Dock and opens `.command` files. A separate launcher so that Spotlight finds it as "term" or "Terminal" was tried on 2026-12-03 and dropped by the owner.
- Terminal.app is part of macOS and stays installed as a fallback.
- Running it again is safe and brings an existing setup up to date.
- `terminal/uninstall` restores the backups.

## Constraints

- Apple-silicon Mac, macOS 27, zsh, Homebrew.
- The `np` line shows status only. The home screen never reads, shows or stores vault items.
- The top section must not slow down the prompt: slow checks run in the background and are cached.

## Open questions

1. Do background processes survive closing the window? (Proposed: yes.)
2. Font (needs Japanese characters to line up; a Nerd Font if icons are used).

## Left to the builder

- Behavior in narrow or short windows.
