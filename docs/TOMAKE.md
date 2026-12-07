# TOMAKE

Backlog of future mini-project CLIs. Not designs: each gets its own doc in `docs/design/` and a GitHub issue when it starts.

## kura CLI (important)
The personal library CLI. Design: [design/kura.md](design/kura.md), tracked in issue #5.

## yt music CLI
YouTube Music player in the terminal. Should also feed the music line of the terminal home base ([design/terminal-home.md](design/terminal-home.md)).

## miru CLI
Background processes for the terminal home base. Split off from the terminal project into its own mini project. See [design/terminal-home.md](design/terminal-home.md).

## NordVPN CLI
Connect and switch servers by controlling the existing NordVPN app, plus detailed status. `gonzalopezgil/nordvpn-cli` was rejected: it only sees its own OpenVPN connections and relies on a root script.

## Extended NordPass CLI
Builds on `np`, the current NordPass CLI.

## File system CLI
A better file system tool to replace Finder.

## Quick edit CLI
Fast edits to files without opening a full editor.
