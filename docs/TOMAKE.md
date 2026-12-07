# TOMAKE

Backlog of future mini-project CLIs that do not have a design doc yet. Once a tool gets a full design, it moves to [design/README.md](design/README.md) (for example, `kura` → [design/kura.md](design/kura.md) and `miru` → [design/miru.md](design/miru.md)).

## yt music CLI
YouTube Music player in the terminal. Should also emit status JSON per [design/conventions.md](design/conventions.md) to feed the music line of the terminal home base ([design/terminal-home.md](design/terminal-home.md)).

## NordVPN CLI
Connect and switch servers by controlling the existing NordVPN app, plus detailed status feeding the `vpn` line of [design/terminal-home.md](design/terminal-home.md). `gonzalopezgil/nordvpn-cli` was rejected: it only sees its own OpenVPN connections and relies on a root script.

## Extended NordPass CLI
Builds on `np`, the current NordPass CLI, keeping vault status wired cleanly into the `np` line of [design/terminal-home.md](design/terminal-home.md) (status only, never exposing vault items) and `key_command` lookup in [design/conventions.md](design/conventions.md).

## File system CLI
A fast terminal file manager to replace everyday Finder browsing.
- *Evaluate existing tools first:* **`yazi`** (Rust, async previews, Ghostty image protocol support, Vim/custom keybinds) likely covers 95%+ of this with a custom synthwave theme and `kaika install yazi`. Build custom only if `yazi` hits a real gap.

## Quick edit CLI
Fast edits to files from the terminal without opening a full IDE.
- *Evaluate existing tools first:* **`hx` (Helix)** for modal speed with zero config, or **`micro`** for standard `⌘C`/`⌘V`/Mac-like keybinds. Adopt and theme one before writing an editor.
