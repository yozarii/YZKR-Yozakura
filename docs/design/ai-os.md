# AI OS: foundation

Status: design (2026-12-01), nothing built yet. Tracked in issue #1. Model choices live in [ai-os-models.md](ai-os-models.md); kaika and Kura inherit the decisions below.

## What the AI OS is

A thin shared layer that every small project plugs into, not one big app. The first deliverable is a **context backend**: any AI session asks "what do I need to know for this task?" and gets a small, right-sized bundle, and writes back what it learned when it ends. Cheap models do the sorting so the expensive ones don't waste tokens ("AI works for AI").

Judge every piece by one question: does it help get real work done, or is it a distraction? Layer first; the planes (screens) come later as views onto it.

## Core pieces

1. **Models and keys.** One gateway (OpenRouter), the tier setup in [ai-os-models.md](ai-os-models.md), one key lookup order: env var, then key command (`np`), then the OS keychain, then a local `.env`. Keys never appear in chat or logs.
2. **Memory.** One source of truth for what AI should remember: the library (Kura, later its AI-memory room). Git-backed `ai-memory/` holds system state only.
3. **Files.** Two homes that never mix:
   - **Obsidian vault** (synced folder): notes, AI logs, school and work files.
   - **GitHub:** projects and code. Code never goes in the synced folder.
4. **Tools.** MCP servers and CLIs (`kaika` installs them, `np` guards credentials).
5. **Planes.** The four views, see below.

## Context backend (first build)

- **Reads from:** the vault, each repo's `README.md` / `HANDOFF.md` / `TODO.md`, and a small store of preferences and decisions.
- **Serves through:** one local MCP server and a CLI over the same code, so every AI client gets the same answers.
- **Sorting:** plain rules first (this repo, these folders), then the Tier 1/2 models for what rules cannot settle.
- **Writes back:** each session appends its log or thread summary to the day's **daily note** in the vault (append-only), plus a `HANDOFF.md` update for code projects. The Librarian then files it from there, and it feeds memory. Nothing already written is rewritten.
- **Runs as:** a small local daemon, no cloud service. Cloud sessions cannot reach it and get context from repo files only.

Open (recommended answers in brackets): which sessions matter first [local Claude Code and Gemini/Antigravity]; write-back [decided: sessions append to the daily note, the Librarian files it into memory]; local daemon [yes].

## Planes

| Plane | Surface | Notes |
| :-- | :-- | :-- |
| 1 Editor and file browsing | **Obsidian** with our own plugins | Notes and files. Code editing stays in an IDE or Claude Code. |
| 2 Graph | Obsidian graph view | Mostly free. |
| 3 Control panel | Later | Health of the daemon, keys, budget. Could be an Obsidian pane or a card. |
| 4 Terminal and chat | Panes inside Obsidian, plus a standalone terminal | Web chat windows as web panes; Claude Code, Antigravity CLI and custom TUIs as terminal panes; Canvas with custom web and terminal cards (needs a plugin, to be tried). |

**Plugins stay thin.** They are UI only. Logic lives in the CLIs and the shared layer, so nothing is locked into Obsidian and the same logic can later drive a TUI. Plugins call the CLIs and never hold keys or models themselves.

## Agents

Two agents, each with one job:

- **Librarian (Kura):** files and renames, never rewrites. See [kura.md](kura.md).
- **Shuzen (修繕, the Upkeeper):** keeps the system itself healthy. Plugin and Obsidian updates, broken panes, key and budget checks, daemon health, stale `HANDOFF.md` or `TODO.md`.
  - Rules: the model reads and chooses, code acts; snapshot before any change; run a smoke test after; report what changed; ask before anything it cannot undo.
  - Why it exists: custom plugins and terminal panes are fragile (Obsidian and plugin updates break them), and fixing them by hand would eat the time the system is meant to save.

## Domain, mail and web front ends

Decided 2026-12-01. The owner gets a personal domain (written `<domain>` here; no personal details in this public repo).

- **Mail:** Google Workspace, one user with free aliases (one per identity: professional, online identity, temporary official). All land in one inbox; replies are sent from the matching alias. Sorting is by mail filters on the To address first; the Librarian handles what filters cannot.
- **School or work mail:** stays a separate account and is read through a connector if it cannot forward.
- **Subdomains** (`github.<domain>`, `yt.<domain>` and so on) host our own front ends, built on the services' official APIs (GitHub, Calendar, Gmail, YouTube, Gemini, Claude). They are not proxied copies of other sites. Restyling a site like YouTube or Netflix happens in place, with a browser extension or the Obsidian web viewer.
- **Hosting (open):** not Colab. Candidates: a free e2-micro VM, Cloud Run, or a home machine. Work on local files stays on the Mac.
- **Auth:** every front end sits behind a login (no public endpoints that hold keys); keys stay with the backend, never in the page.

## Rules every project inherits

- Rules first, model second.
- The model chooses, code acts. A model never emits a command that runs.
- Config files instead of hard-coded personal paths; prompts and rules are plain data.
- No secrets in chat, logs or the repo. This repo is public.
- Docs live in the code, plus `README.md`, `HANDOFF.md` and `TODO.md` per project. Big designs stay in `docs/design/`.
- Append-only logs, snapshots for history, nothing silently rewritten.

## What kaika and Kura inherit

- **kaika:** key lookup order above; Gemini key stays kaika's own free path for now; it is the installer the Upkeeper calls to install tools and plugins.
- **Kura:** is the Librarian and the memory source of truth; its vault is the Obsidian vault; its judgment model comes from the tier setup instead of its own choice (open: Gemini or the Tier 1 decider).

## Build order

1. Context backend: read vault and repo files, serve bundle over MCP and CLI, write back log.
2. Obsidian plugin: thin UI (search, bundle preview, panes).
3. Upkeeper, starting with read-only health checks.
4. Control panel and Canvas cards.
