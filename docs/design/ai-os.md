# AI OS: foundation

Status: **design (no code yet)** · Updated: 2026-12-07

Tracked in issue #1. Model tiers, privacy rules and circuit breakers live in [ai-os-models.md](ai-os-models.md); shared CLI/IPC/key rules live in [../CONVENTIONS.md](../CONVENTIONS.md). `kaika` and `Kura` inherit the decisions below.

## What the AI OS is

A thin shared layer that every small project plugs into, not one big app. The first deliverable is a **context backend**: any AI session asks "what do I need to know for this task?" and gets a small, right-sized bundle, and writes back what it learned when it ends. Cheap models do the sorting so the expensive ones don't waste tokens ("AI works for AI").

Judge every piece by one question: does it help get real work done, or is it a distraction? Layer first; the planes (screens) come later as views onto it.

## Core pieces

1. **Models, keys and guardrails.** One gateway (OpenRouter), the tier setup, ZDR privacy tiers and local spend circuit breaker in [ai-os-models.md](ai-os-models.md), and the unified key lookup order in [../CONVENTIONS.md](../CONVENTIONS.md) (`env > key_command > macOS Keychain > local .env`). Keys never appear in chat or logs.
2. **Memory.** One source of truth for what AI should remember: the library ([Kura](kura.md), later its `Kioku` AI-memory room). Git-backed `ai-memory/` holds system state only.
3. **Files.** Two homes that never mix:
   - **Obsidian vault** (Google Drive synced folder): notes, AI logs, school and work files. No live `.git` directories inside it.
   - **GitHub:** projects and code. Code never goes in the synced folder.
4. **Tools.** MCP servers and CLIs (`kaika` installs them, `miru` supervises local background services and MCPs, `np` guards credentials).
5. **Two clean surfaces (split by medium, not by vendor).** A keyboard-first **Terminal Home Base** and a calm **Unified Visual GUI**, both framed by [`fuda`](fuda.md) and backed by the exact same single-purpose CLIs, Context Backend, and SDKs (see below).

## Context backend (first build)

- **Reads from:** the Kura vault (relying on Kura's locked YAML frontmatter schema in [kura.md](kura.md)), each repo's `README.md` / `HANDOFF.md` / `TODO.md`, and a small store of preferences and decisions.
- **Serves through:** one local MCP server and a CLI over the same code, so every AI client gets the same answers.
- **Sorting:** plain rules first (this repo, these folders, frontmatter tags), then Tier 1/2 models (under the **Personal vault** ZDR privacy tier) for what rules cannot settle.
- **Writes back (concurrency-safe):** each session writes **one immutable file per session** into `Inbox/sessions/YYYY-MM-DD-HHMMSS-<id>.md` via atomic write-then-rename (never concurrent appends to one shared daily note, which would race across parallel agent sessions and corrupt Google Drive sync), plus a `HANDOFF.md` update for code projects. The Librarian ([Kura](kura.md)) then files session logs from `Inbox/sessions/` and links them into the vault; daily notes can embed or link the day's sessions cleanly without lock contention. Nothing already written is silently rewritten.
- **Runs as:** a small local daemon (supervised by [`miru`](miru.md)), no cloud service. Cloud sessions cannot reach it and get context from repo files only.

Decisions settled:
- First sessions targeted: local Claude Code and Gemini/Antigravity (plus personal OpenRouter ZDR chats once the Chat TUI ships).
- Write-back: one immutable session file per session in `Inbox/sessions/`, filed by Kura.
- Deployment: local daemon only.

## Two clean surfaces (split by medium, not by vendor)

Following the SoC, SRP, and DRY principles in [../CONVENTIONS.md](../CONVENTIONS.md), YZKR avoids cramming everything into fragile Obsidian plugins or ad-hoc web front ends. Instead, every workflow lives on one of **two medium-based surfaces**, while all business logic stays in single-purpose CLIs, the local Context Backend, and official SDKs:

### 1. Terminal Home Base (keyboard-first, invariant layout)

Everything text-, code-, CLI-, and chat-driven runs inside Ghostty with zero layout shifts:

- **Home Base Dashboard (`terminal/`):** Ghostty + `yzkr-lines` + fixed-coordinate [`yzkr-header`](terminal-home.md) showing live workspace state (`cwd`, git, folder counts), full `kaika` inventory (`apps`/`tools`/`addons`/updates/adopt/new), file clutter (`Downloads`/`Desktop`/disk), system (`vpn`/`np`/power), running apps/procs/services (`miru`), hardware sparklines, and active agent sessions (`claude`).
- **Core single-purpose CLIs:** [`kaika`](kaika.md) (packages, apps, extensions, adoption, recipes), [`miru`](miru.md) (running apps, background processes, services, routines, ports), `np` (passwords, secrets, and `key_command` provider), [`kura`](kura.md) (personal library, archival, vault memory), and **`yazi` + macOS Quick Look** for immediate keyboard-first Finder replacement (see [../TOMAKE.md](../TOMAKE.md)).
- **Modal Text & Code Editor *(planned, not started)*:** Custom Neovim-based distribution carrying the owner's own modal shorthands and workflows (never a raw C fork of Vim) covering Markdown, code, configs, and scripts.
- **Unified Chat & Agent TUI *(planned, not started — OpenCode-style)*:**
  - Wraps **Claude Code CLI** and **Antigravity CLI/SDK** via structured JSON streaming and official SDKs (never fragile PTY scraping) for heavy coding and agent work.
  - Wraps **OpenRouter SDK** (and Antigravity SDK) for everyday and personal chat sessions (shows, life, quick Q&A).
  - Uses Tier 1 deciders for cheap smart routing, with one **strict privacy routing rule:** all personal life and vault chats **must** route through **OpenRouter with Zero Data Retention (ZDR)** pinned (`data_collection: "deny"`, ZDR-verified providers only) — **never** Google AI Studio's free tier, which may train on prompts (see [ai-os-models.md](ai-os-models.md)).
  - Atomically writes session summaries into Kura (`Inbox/sessions/YYYY-MM-DD-HHMMSS-<id>.md`).

### 2. Unified Visual GUI *(planned, not started)*

One calm visual design language, one shortcut map, and one shared toolbar across every visual file type so switching between documents, spreadsheets, slides, media, and code never triggers the jarring context switch of Word / Excel / PowerPoint / Google Workspace. Built as **one thin rendering shell** backed by the exact same CLIs, Context Backend, and SDKs — zero duplicated business logic:

| Mode / File Type | Purpose & UX | Format / Backing |
| :-- | :-- | :-- |
| **Documents (`.docx` + `.pdf`)** | `.docx` lives natively alongside `.pdf` (no lossy Markdown round-trips). Clean, ribbon-free page view with natural line-by-line editing (`Enter` for new line, calm styling) for `.docx` and crisp viewing/annotation for `.pdf`. | Native `.docx` & `.pdf` |
| **Tables (`.xlsx` / Markdown×Excel hybrid)** | Auto-growing, readable cells like Markdown tables combined with real Excel power (formulas, multiline cells, structured sheets). | `.xlsx`-compatible |
| **Presentations & visual media** | Calm viewer/annotator plus live Markdown/Typst slide authoring (avoiding a multi-year WYSIWYG PowerPoint reimplementation). | Markdown / Typst + media |
| **Calm Agent-First IDE mode** | IntelliJ-class code intelligence (LSP, diff, tests) + Claude Code / Antigravity Desktop's simple agent flow + Obsidian's calm layout. | Backed directly by the same CLIs & SDKs |

- **Window & Chrome Layer ([`fuda`](fuda.md)):** Frames both Ghostty (Terminal Home Base) and the Unified Visual GUI cleanly inside the wallpaper margin, hides menu-bar clutter, and suppresses the Dock.

### Role of Kura & Obsidian (zero lock-in)

- **[`Kura`](kura.md)'s vault** stays plain Markdown + `_img/` assets + locked YAML frontmatter inside Google Drive.
- **Obsidian** serves as the day-one visual reader, writer, and graph view over that vault. Any Obsidian plugins stay strictly thin (UI only — calling CLIs, never holding keys or models).
- Because files are plain Markdown and all logic lives in CLIs and the Context Backend, the future **Unified Visual GUI** opens the exact same vault seamlessly with zero migration and zero lock-in.
- **Optional web front ends** (`<domain>`) remain strictly secondary, used only when a dedicated visual UI over official APIs beats a local native or terminal client — never as a replacement for local CLIs.

## Agents

Two agents, each with one job:

- **Librarian ([Kura](kura.md)):** files, links and archives, never rewrites.
- **Shuzen (修繕, the Upkeeper):** keeps the ecosystem healthy across tools, configs, keys and budget checks, daemon health (`miru`), and stale `HANDOFF.md` or `TODO.md`.
  - Rules: the model reads and chooses, code acts; snapshot before any change; run a smoke test after; report what changed; ask before anything it cannot undo.
  - Why it exists: maintaining configs, hooks, daemons, and thin UI integrations by hand eats the time the system is meant to save.

## Domain, mail and web front ends

Decided 2026-12-01. The owner gets a personal domain (written `<domain>` here; no personal details in this public repo).

- **Mail:** Google Workspace, one user with free aliases (one per identity: professional, online identity, temporary official). All land in one inbox; replies are sent from the matching alias. Sorting is by mail filters on the To address first; the Librarian handles what filters cannot.
- **School or work mail:** stays a separate account and is read through a connector if it cannot forward.
- **Subdomains** (`github.<domain>`, `yt.<domain>` and so on) optionally host personal front ends built on official APIs (GitHub, Calendar, Gmail, YouTube, Gemini, Claude). They are not proxied copies of other sites. Restyling sites like YouTube or Netflix happens in place, with a browser extension or the Obsidian web viewer.
- **Hosting (open):** not Colab. Candidates: a free e2-micro VM, Cloud Run, or a home machine. Work on local files always stays on the Mac.
- **Auth:** every front end sits behind a login (no public endpoints that hold keys); keys stay with the backend, never in the page.

## Rules every project inherits

- Rules first, model second.
- The model chooses, code acts. A model never emits a command that runs.
- Config files instead of hard-coded personal paths; prompts and rules are plain data.
- No secrets in chat, logs or the repo. This repo is public.
- Docs live in the code, plus `README.md`, `HANDOFF.md` and `TODO.md` per project. Big designs stay in `docs/design/`.
- Append-only logs, snapshots for history, nothing silently rewritten.

## How kaika, fuda, miru and Kura fit in

- **[`kaika`](kaika.md):** inherits the unified key lookup order; keeps its own free Gemini key path (Public privacy tier) for package resolution; serves as the installer Shuzen calls to install tools and extensions.
- **[`fuda`](fuda.md):** frames both Ghostty (Terminal Home Base) and the Unified Visual GUI cleanly inside the wallpaper margin and keeps macOS chrome quiet.
- **[`miru`](miru.md):** supervises the local Context Backend daemon, MCP servers, and background routines, reporting live health to `yzkr-header`.
- **[`Kura`](kura.md):** built as a standalone CLI usable by anyone outside YZKR, yet inside this AI OS it **is** the Librarian and the sole memory/vault source of truth. Its vault is plain Markdown + assets readable by Obsidian today and the future Unified Visual GUI tomorrow, its locked YAML frontmatter schema is the contract the Context Backend reads, and its judgment model plugs into the swappable decider interface in [ai-os-models.md](ai-os-models.md) under the **Personal vault** ZDR privacy tier.

## Build order

Ship one milestone cleanly before starting the next — never build five surfaces in parallel:

1. **Polish live tools:** [`kaika`](kaika.md) and [`terminal/`](terminal-home.md) (plus immediate `yazi` + macOS Quick Look Finder replacement).
2. **[`fuda`](fuda.md):** Window deck, wallpaper margins, menu bar hiding, and Dock/desktop chrome.
3. **[`miru`](miru.md):** Running app lifecycle (absorbing `kaika restart`), background process supervisor, declarative services, and ports.
4. **[`kura`](kura.md) & Context Backend:** Vault schema + Librarian v1, local MCP/CLI context daemon (supervised by `miru`), immutable `Inbox/sessions/` write-back, and read-only Shuzen health/budget checks.
5. **Terminal Chat/Agent TUI & Modal Editor:** OpenCode-style Chat & Agent TUI (Claude Code CLI, Antigravity CLI/SDK, OpenRouter ZDR personal chat) and Neovim-based modal text/code editor.
6. **Unified Visual GUI:** Single calm visual shell for `.docx`/`.pdf`, Markdown×Excel tables, presentations/media, and calm agent-first IDE mode — built on top of the proven CLIs and Context Backend.
