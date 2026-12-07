# AI OS: foundation

Status: **design (no code yet)** · Updated: 2026-12-07

Tracked in issue #1. Model tiers, privacy rules and circuit breakers live in [ai-os-models.md](ai-os-models.md); shared CLI/IPC/key rules live in [conventions.md](conventions.md). `kaika` and `Kura` inherit the decisions below.

## What the AI OS is

A thin shared layer that every small project plugs into, not one big app. The first deliverable is a **context backend**: any AI session asks "what do I need to know for this task?" and gets a small, right-sized bundle, and writes back what it learned when it ends. Cheap models do the sorting so the expensive ones don't waste tokens ("AI works for AI").

Judge every piece by one question: does it help get real work done, or is it a distraction? Layer first; the planes (screens) come later as views onto it.

## Core pieces

1. **Models, keys and guardrails.** One gateway (OpenRouter), the tier setup, ZDR privacy tiers and local spend circuit breaker in [ai-os-models.md](ai-os-models.md), and the unified key lookup order in [conventions.md](conventions.md) (`env > key_command > macOS Keychain > local .env`). Keys never appear in chat or logs.
2. **Memory.** One source of truth for what AI should remember: the library ([Kura](kura.md), later its `Kioku` AI-memory room). Git-backed `ai-memory/` holds system state only.
3. **Files.** Two homes that never mix:
   - **Obsidian vault** (Google Drive synced folder): notes, AI logs, school and work files. No live `.git` directories inside it.
   - **GitHub:** projects and code. Code never goes in the synced folder.
4. **Tools.** MCP servers and CLIs (`kaika` installs them, `miru` supervises local background services and MCPs, `np` guards credentials).
5. **Surfaces and planes.** Terminal-first for daily action, Obsidian for reading/writing/graph, optional web views only where official APIs shine (see below).

## Context backend (first build)

- **Reads from:** the Kura vault (relying on Kura's locked YAML frontmatter schema in [kura.md](kura.md)), each repo's `README.md` / `HANDOFF.md` / `TODO.md`, and a small store of preferences and decisions.
- **Serves through:** one local MCP server and a CLI over the same code, so every AI client gets the same answers.
- **Sorting:** plain rules first (this repo, these folders, frontmatter tags), then Tier 1/2 models (under the **Personal vault** ZDR privacy tier) for what rules cannot settle.
- **Writes back (concurrency-safe):** each session writes **one immutable file per session** into `Inbox/sessions/YYYY-MM-DD-HHMMSS-<id>.md` via atomic write-then-rename (never concurrent appends to one shared daily note, which would race across parallel agent sessions and corrupt Google Drive sync), plus a `HANDOFF.md` update for code projects. The Librarian ([Kura](kura.md)) then files session logs from `Inbox/sessions/` and links them into the vault; daily notes can embed or link the day's sessions cleanly without lock contention. Nothing already written is silently rewritten.
- **Runs as:** a small local daemon (supervised by [`miru`](miru.md)), no cloud service. Cloud sessions cannot reach it and get context from repo files only.

Decisions settled:
- First sessions targeted: local Claude Code and Gemini/Antigravity.
- Write-back: one immutable session file per session in `Inbox/sessions/`, filed by Kura.
- Deployment: local daemon only.

## Surfaces: terminal-first, Obsidian for knowledge, web optional

YZKR deliberately separates **action surfaces** from **reading/visual surfaces** so every capability remains composable:

- **Terminal-first (primary daily action surface):** [`terminal-home.md`](terminal-home.md), `kaika`, `miru`, `kura`, and the future CLIs in [`../TOMAKE.md`](../TOMAKE.md) handle installs, processes, notes ingestion, media, VPN, and quick lookups directly from Ghostty. Every tool exposes a clean CLI (`--json`, standard exit codes) so both the owner and AI agents drive the exact same commands.
- **Obsidian planes (knowledge, graph and visual workspace):**
  | Plane | Surface | Notes |
  | :-- | :-- | :-- |
  | 1 Editor and file browsing | **Obsidian** with thin plugins | Reading, long-form notes, and vault browsing. Code editing stays in an IDE or Claude Code. |
  | 2 Graph | Obsidian graph view | Mostly free; powered by Kura's one-way links and Obsidian Backlinks. |
  | 3 Control panel | Later (TUI or Obsidian pane) | Health of the daemon, keys, circuit breaker, budget, and `miru` services. |
  | 4 Terminal and chat | Ghostty (`terminal-home.md`) + optional Obsidian panes | Standalone Ghostty is primary; Obsidian web/terminal panes and Canvas cards are optional views when working visually inside the vault. |
- **Web front ends (optional, secondary):** personal-domain subdomains (`<domain>`) are built only when a dedicated visual UI over official APIs beats a terminal or native client — never as a replacement for local CLIs.

**Plugins stay thin.** They are UI only. Logic lives in the CLIs and the shared context backend, so nothing is locked into Obsidian or a browser and the same logic drives terminal TUIs and agents. Plugins call the CLIs and never hold keys or models themselves.

## Agents

Two agents, each with one job:

- **Librarian ([Kura](kura.md)):** files, links and archives, never rewrites.
- **Shuzen (修繕, the Upkeeper):** keeps the system itself healthy. Plugin and Obsidian updates, broken panes, key and budget checks, daemon health, stale `HANDOFF.md` or `TODO.md`.
  - Rules: the model reads and chooses, code acts; snapshot before any change; run a smoke test after; report what changed; ask before anything it cannot undo.
  - Why it exists: custom plugins and terminal panes are fragile (Obsidian and plugin updates break them), and fixing them by hand would eat the time the system is meant to save.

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

## How kaika, miru and Kura fit in

- **[`kaika`](kaika.md):** inherits the unified key lookup order; keeps its own free Gemini key path (Public privacy tier) for package resolution; serves as the installer Shuzen calls to install tools and plugins.
- **[`miru`](miru.md):** supervises the local Context Backend daemon and MCP servers, reporting live health to `yzkr-header`.
- **[`Kura`](kura.md):** built as a standalone CLI usable by anyone outside YZKR, yet inside this AI OS it **is** the Librarian and the sole memory/vault source of truth. Its vault is the Obsidian vault, its locked YAML frontmatter schema is the contract the Context Backend reads, and its judgment model plugs into the swappable decider interface in [ai-os-models.md](ai-os-models.md) under the **Personal vault** ZDR privacy tier.

## Build order

1. Context backend: read Kura vault (via locked frontmatter schema) and repo files, serve bundle over MCP and CLI, write immutable session files to `Inbox/sessions/`.
2. Thin UI: CLI/TUI bundle preview + optional Obsidian plugin (search, bundle preview).
3. Shuzen (Upkeeper), starting with read-only health, budget, and `HANDOFF.md` staleness checks.
4. Control panel and Canvas cards (if still warranted after daily terminal + Obsidian use).
