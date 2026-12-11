# TOMAKE

Backlog of planned YZKR tools and surfaces that do not have a standalone design doc yet. Every item follows the SoC, SRP, and DRY contracts in [CONVENTIONS.md](CONVENTIONS.md) and fits into the two-surface architecture in [design/ai-os.md](design/ai-os.md). Once an item gets its own design doc, it moves to [design/README.md](design/README.md) (as `kura` → [design/kura.md](design/kura.md) and `miru` → [design/miru.md](design/miru.md)).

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
- **Owns:** Passwords, secrets, and the shared `key_command` secret provider for all YZKR tools per [CONVENTIONS.md](CONVENTIONS.md).
- **Approach:** Builds on `np`, feeding lock/unlock status (never vault items) into the `system` line of [design/terminal-home.md](design/terminal-home.md).

### NordVPN CLI
- **Owns:** Connecting, disconnecting, and switching VPN servers from the terminal.
- **Approach:** Controls the existing NordVPN app and feeds live status into the `system` line of [design/terminal-home.md](design/terminal-home.md) (`gonzalopezgil/nordvpn-cli` rejected: OpenVPN-only and requires a root script).

### YT Music CLI
- **Owns:** Terminal YouTube Music playback and track controls.
- **Approach:** Emits atomic status JSON per [CONVENTIONS.md](CONVENTIONS.md) to drive the planned `music` line of [design/terminal-home.md](design/terminal-home.md).

### macOS System Control CLIs *(Control Terminal — not started)*
- **Owns:** Quiet, scriptable Rust CLIs for macOS hardware & OS toggles that belong in the Control Terminal rather than bloating [`fuda`](design/fuda.md): Sound (`CoreAudio` volume/mute/output device), Display Brightness & HiDPI Scale, Appearance (Light/Dark), Keep-Awake (`IOPMAssertion` Caffeine) & Lock Screen, Wi-Fi / Bluetooth power, Google Drive sync pause/resume, and Focus Shortcuts.
- **Approach:** Small, composable Rust CLIs (invocable directly in Ghostty or from a command palette like Vicinae/Asyar) emitting status where useful for `yzkr-header`.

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

### Spotlight / Command Palette Launcher *(candidate evaluation — not started)*
- **Owns:** Instant keyboard-first app/file search, fuzzy launching, and extensible command-palette workflows driving YZKR CLIs (`kaika`, `miru`, `kura`, `np`) without bloating [`fuda`](design/fuda.md) with filesystem indexing.
- **Candidates:**
  - **Vicinae** (`vicinaehq/vicinae`) — native lightweight Raycast-compatible launcher with React/TypeScript extensions and custom script commands.
  - **Asyar** (`Xoshbin/asyar`) — Rust backend + Tauri 2 / Svelte 5 local-first launcher with TypeScript/Svelte extensions (disable built-in window snapping so `fuda` stays sole window owner).
  - **Cling** (`FuzzyIdeas/Cling`) — Swift/SwiftUI `FSEvents` instant file finder (best strictly for raw file search).
