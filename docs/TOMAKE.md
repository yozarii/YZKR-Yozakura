# TOMAKE

Backlog of planned YZKR tools and surfaces that do not have a standalone design doc yet. Every item follows the SoC, SRP, and DRY contracts in [design/conventions.md](design/conventions.md) and fits into the two-surface architecture in [design/ai-os.md](design/ai-os.md). Once an item gets its own design doc, it moves to [design/README.md](design/README.md) (as `kura` → [design/kura.md](design/kura.md) and `miru` → [design/miru.md](design/miru.md)).

## Terminal Home Base — Planned Surfaces & Companion CLIs

### Modal Text & Code Editor *(Neovim-based — not started)*
- **Owns:** Keyboard-first modal editing for Markdown, code, configs, and scripts inside Ghostty.
- **Approach:** Custom Neovim distribution carrying the owner's own modal shorthands and workflows (never a raw C fork of Vim). See [design/ai-os.md](design/ai-os.md).

### Unified Chat & Agent TUI *(OpenCode-style — not started)*
- **Owns:** Single keyboard-first terminal chat and coding-agent interface.
- **Approach:** Wraps **Claude Code CLI** and **Antigravity CLI/SDK** via structured JSON streaming / official SDKs (never fragile PTY scraping) for heavy coding/agent work, plus **OpenRouter SDK / Antigravity SDK** for everyday/personal chats (shows, life, quick Q&A). Uses Tier 1 deciders for smart cheap routing under the strict privacy rule in [design/ai-os-models.md](design/ai-os-models.md) (**OpenRouter ZDR mandatory** for personal life/vault chats — never trainable free tiers) and writes immutable summaries to Kura (`Inbox/sessions/YYYY-MM-DD-HHMMSS-<id>.md`). See [design/ai-os.md](design/ai-os.md).

### File Navigation (`yazi` + macOS Quick Look)
- **Owns:** Immediate keyboard-first Finder replacement and instant file preview inside Ghostty.
- **Approach:** Pair **`yazi`** (installed via `kaika install yazi`, synthwave-themed, Ghostty native image protocol, shell `cd`-on-exit wrapper) with **macOS Quick Look** for PDFs/images/docs. Build custom only if `yazi` hits a real gap. See [design/terminal-home.md](design/terminal-home.md).

### Extended NordPass CLI (`np`)
- **Owns:** Passwords, secrets, and the shared `key_command` secret provider for all YZKR tools per [design/conventions.md](design/conventions.md).
- **Approach:** Builds on `np`, feeding lock/unlock status (never vault items) into the `system` line of [design/terminal-home.md](design/terminal-home.md).

### NordVPN CLI
- **Owns:** Connecting, disconnecting, and switching VPN servers from the terminal.
- **Approach:** Controls the existing NordVPN app and feeds live status into the `system` line of [design/terminal-home.md](design/terminal-home.md) (`gonzalopezgil/nordvpn-cli` rejected: OpenVPN-only and requires a root script).

### YT Music CLI
- **Owns:** Terminal YouTube Music playback and track controls.
- **Approach:** Emits atomic status JSON per [design/conventions.md](design/conventions.md) to drive the planned `music` line of [design/terminal-home.md](design/terminal-home.md).

## Unified Visual GUI — Planned Surface *(not started)*

One calm visual design language, one shortcut map, and one shared toolbar across all visual file types — framed by [`fuda`](design/fuda.md) and backed strictly by existing CLIs, the Context Backend, and SDKs (thin UI, zero duplicated logic; see [design/ai-os.md](design/ai-os.md)):

### Documents, Tables, Presentations & Visual Media
- **Owns:** Calm, ribbon-free viewing and authoring across non-plain-text visual formats:
  - **Documents (`.docx` + `.pdf`):** Native `.docx` line-by-line editing (`Enter` for new line, calm styling — no lossy Markdown round-trips) alongside crisp `.pdf` viewing and annotation.
  - **Tables (`.xlsx` / Markdown×Excel hybrid):** Auto-growing, readable cells like Markdown tables paired with real Excel power (formulas, multiline cells, structured sheets) stored `.xlsx`-compatibly.
  - **Presentations & visual media:** Calm viewer/annotator + live Markdown/Typst slide authoring (avoiding a multi-year WYSIWYG PowerPoint reimplementation).

### Calm Agent-First IDE Surface
- **Owns:** Visual project and code workflow inside the same Unified Visual GUI shell.
- **Approach:** Combines IntelliJ-class code intelligence (LSP, diff, test runner), Claude Code / Antigravity Desktop's simple agent flow, and Obsidian's calm layout — driving the exact same CLIs and SDKs underneath with zero duplicated business logic. See [design/ai-os.md](design/ai-os.md).
