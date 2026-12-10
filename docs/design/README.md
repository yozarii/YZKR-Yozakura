# Design docs

Status: **index** · Updated: 2026-12-10

All active YZKR design documents live here, grounded in **SoC · SRP · DRY** ([conventions.md](conventions.md)) and split cleanly across **two medium-based surfaces** — the **Terminal Home Base** and the planned **Unified Visual GUI** ([ai-os.md](ai-os.md)). Living project operating docs: [../PLAN.md](../PLAN.md) (self-pruning roadmap) · [../CURRENT.md](../CURRENT.md) (cold-resume snapshot) · [../handoff/README.md](../handoff/README.md) (multi-agent mailbox) · [../TOMAKE.md](../TOMAKE.md) (backlog).

## Active designs

| Doc | Scope | Status | Updated |
|---|---|---|---|
| [conventions.md](conventions.md) | SoC/SRP/DRY principles, ownership matrix, atomic JSON IPC, CLI flags & exit codes, paths, IDs, key lookup, Rust packaging | **Active** | 2026-12-07 |
| [kaika.md](kaika.md) | Universal macOS package manager (apps, extensions, upgraded `adopt`, self-documenting `config`, holds, updates) | **Built (v0.1, actively refined)** | 2026-12-07 |
| [terminal-home.md](terminal-home.md) | Ghostty Terminal Home Base, `yzkr-lines` keybind interceptor, v3 calm single-column `yzkr-header` (`8 / 15 / 2` rows), `yazi` + Quick Look | **Built (v3)** | 2026-12-07 |
| [fuda.md](fuda.md) · [fuda-plan.md](fuda-plan.md) | Window deck, margin shapes, `YZKR` left-side menu bar item & Zen-style popover (hidden-icon grid, header controls, YT Music mini-player), Dock/desktop chrome, profiles, scratchpads | **Approved (next to build)** | 2026-12-07 |
| [kasumi.md](kasumi.md) | Clean-room Sine mod for Zen Browser (`1.25.1b`): Nebula visual & motion engine, deep chrome coverage, unified Spotlight (`Cmd+T`/`Cmd+L`), 1-layer Settings Studio & Unified Mods Manager inside Zen Settings, local deterministic OKLCH Gradient Picker | **Approved (design)** | 2026-12-10 |
| [miru.md](miru.md) | Companion CLI for running apps (`restart`/`quit`), `miru state` live telemetry view, background processes, declarative services, logs, ports & unified AI session/subagent monitoring | **Design** | 2026-12-07 |
| [kura.md](kura.md) | Personal library CLI & Librarian v1 (`hitsu`), plain-Markdown vault schema, ZDR & restic backups (issue #5) | **Design** | 2026-12-07 |
| [ai-os.md](ai-os.md) | AI OS foundation, Context Backend, immutable session write-back, Terminal Home Base + Unified Visual GUI architecture & build order (issue #1) | **Design** | 2026-12-07 |
| [ai-os-models.md](ai-os-models.md) | Model tiers, OpenRouter gateway, ZDR privacy tiers (mandatory for personal/vault chats), fallbacks & circuit breaker (issue #1) | **Design** | 2026-12-07 |

## Ownership & two-surface architecture at a glance

Every tool owns one clear domain (full matrix in [conventions.md](conventions.md)):

- **Terminal Home Base (keyboard-first, invariant layout):**
  - **[`terminal/`](terminal-home.md):** Ghostty synthwave shell (`yzkr-lines`) + v3 calm single-column Home Base Dashboard (`yzkr-header`, `8 / 15 / 2` rows).
  - **[`kaika`](kaika.md):** Installs, updates, adopts, and removes software, extensions, and recipes (`kaika restart` stays until `miru` v0 ships).
  - **[`miru`](miru.md):** Manages running GUI apps, deep live telemetry (`miru state`), background processes, declarative services, logs, ports, and unified AI session/subagent monitoring.
  - **`np` ([../TOMAKE.md](../TOMAKE.md)):** Owns passwords, secrets, and `key_command` secret lookup for every tool.
  - **[`kura`](kura.md):** Files, links, and archives personal knowledge in plain Markdown + assets (readable by Obsidian today and the Visual GUI tomorrow).
  - **File navigation ([../TOMAKE.md](../TOMAKE.md)):** `yazi` + macOS Quick Look for immediate Finder replacement.
  - **Planned terminal surfaces ([ai-os.md](ai-os.md) · [../TOMAKE.md](../TOMAKE.md)):** Neovim-based modal text/code editor and OpenCode-style Chat & Agent TUI (wrapping Claude Code CLI, Antigravity CLI/SDK, and OpenRouter ZDR-pinned SDK).
- **Unified Visual GUI *(planned — [ai-os.md](ai-os.md) · [../TOMAKE.md](../TOMAKE.md))*:**
  - One calm visual shell with shared shortcuts and toolbar across `.docx`/`.pdf`, Markdown×Excel formula tables, presentations/visual media, and a calm agent-first IDE mode — thin UI backed by the exact same CLIs and SDKs.
- **Window & Chrome Layer ([`fuda`](fuda.md)):** Frames both Ghostty and the Unified Visual GUI cleanly inside the wallpaper margin, provides the left-side `YZKR` menu bar item & Zen-style popover (hidden-icon grid, header controls, YT Music mini-player), and suppresses the Dock.

**Build order** (living roadmap in [../PLAN.md](../PLAN.md), detailed in [ai-os.md](ai-os.md)): polish `kaika` & `terminal/` → `fuda` → `miru` → `kura` & Context Backend → Chat TUI & Modal Editor → Unified Visual GUI.

## Archive

Superseded historical v0 documents kept for reference in [archive/](archive/):

- [archive/kaika-v0-spec.md](archive/kaika-v0-spec.md) — original v0 spec (2026-11-21)
- [archive/kaika-v0-plan.md](archive/kaika-v0-plan.md) — original v0 implementation plan (2026-11-21)
- [archive/kaika-v0-review.md](archive/kaika-v0-review.md) — independent v0 review (2026-11-22)
