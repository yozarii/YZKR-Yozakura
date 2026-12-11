# YZKR Living Plan

Status: **active roadmap** · Updated: 2026-12-11

> **Living Plan Rule:** Mark steps `[x]` while a wave is active. When a wave completes, **remove the finished steps/wave** (recording the milestone in [CURRENT.md](CURRENT.md)) so this file stays strictly forward-looking with zero stale clutter.

Operating docs: [CONVENTIONS.md](CONVENTIONS.md) (shared contracts) · [CURRENT.md](CURRENT.md) (cold-resume snapshot) · [handoff/README.md](handoff/README.md) (multi-agent mailbox) · [design/README.md](design/README.md) (architecture specs) · [TOMAKE.md](TOMAKE.md) (backlog).

---

## Wave 4 — `fuda` v2 (Mac Visual Surface — Redesign Pending)

*`fuda` v1 shipped (recorded in [CURRENT.md](CURRENT.md)).* Spec to be revised in [design/fuda.md](design/fuda.md) · Task breakdown: [design/fuda-plan.md](design/fuda-plan.md)

### v2 — Pending Redesign (Before Phase 2 Implementation)
- [ ] **Redesign pass:** Revise [design/fuda.md](design/fuda.md) and [design/fuda-plan.md](design/fuda-plan.md) around: left-click extensions tray (persistent interactive collapsed menu bar icon row + context-aware YouTube/Music player; right-click keeps utility menu), expanded layout modes beyond `compact`/`wide`/`leave`, and universal Zen-style left-edge pop-out sidebars.
- [ ] **Task 8 (v2.1):** Left-click extensions tray, collapsed menu bar icon row, adaptive YouTube/Music player, and Ghostty titlebar flip.
- [ ] **Task 9 (v2.2):** Expanded layout modes + reversible Dock & desktop clutter suppression with saved-default rollback.
- [ ] **Task 10 (v2.3):** Monitor-aware profiles, quick-summon scratchpads, optional active-window focus indicator, and full panic-chord restore.
- [ ] **v2.4:** Universal Zen-style left-edge pop-out sidebar across apps with sidebars.

---

## Wave 5 — `miru` (App Lifecycle, `miru state`, Daemon & Unified AI Session Monitor)

Spec: [design/miru.md](design/miru.md)

- [ ] **v0 — App lifecycle, `miru state` & port utilities:** `miru open` / `quit` / `kill` / `restart` (`<app>`, `--all`, `--focused`), interactive **`miru state`** live telemetry view (`--once`, `--json`, `--filter <cpu|services|agents>` owning CPU, per-core load, memory pressure, network throughput, top hogs, GUI apps, services, and AI sessions), plus `miru port` / `free` / `hogs`. Migrate `kaika restart` out of `kaika` and retire `restart-focused-app.sh`.
- [ ] **v1 — Background supervisor & unified AI session/subagent adapters:** `miru daemon` (Unix socket, PTY + `setsid` process groups, bounded ring buffer, rotating logs, `run`/`ps`/`stop`/`logs`/`attach`/`ack`/`clean`) + clean provider adapters (`Claude Code`, `Antigravity`, future `OpenRouter` Chat TUI) emitting `~/.local/state/miru/status.json` with additive `"agents"` into `yzkr-header` and `miru state`.
- [ ] **v2 — Declarative services & login agent:** `~/.config/miru/services.toml`, profiles (`miru up` / `down`), restart policies with crash-loop breaker, `local.yzkr.miru.daemon` login agent, and optional zsh auto-side wrapper.

---

## Wave 6 — `kura` & AI OS Context Backend

Specs: [design/kura.md](design/kura.md) · [design/ai-os.md](design/ai-os.md) · [design/ai-os-models.md](design/ai-os-models.md)

- [ ] **`kura` CLI & Librarian v1 (`hitsu`):** plain-Markdown vault schema, immutable `Inbox/sessions/` write-back, asset filing, ZDR-compliant processing, and automated `restic` backups.
- [ ] **AI OS Local Context Backend:** MCP server + CLI exposing curated vault context cleanly without leaking raw secrets, paired with tiered OpenRouter ZDR model routing, fallbacks, and spend guardrails.

---

## Wave 7 — Terminal Workspace Tools

Tracker: [TOMAKE.md](TOMAKE.md) · [design/ai-os.md](design/ai-os.md)

- [ ] **Secrets & network CLIs:** extended `np` CLI (`key_command` provider for all YZKR tools; status-only outward) and NordVPN CLI wrapper.
- [ ] **File navigation (`yazi` + Quick Look):** synthwave-themed `yazi` (installed via `kaika`), Ghostty image previews, shell `cd`-on-exit wrapper, and instant macOS Quick Look trigger.
- [ ] **Modal Text & Code Editor:** custom Neovim distribution inside Ghostty with consistent modal shorthands.
- [ ] **Unified Chat & Agent TUI (OpenCode-style):** single keyboard-first terminal interface wrapping Claude Code CLI, Antigravity CLI/SDK, and OpenRouter ZDR-pinned SDK (mandatory ZDR for personal/vault chats) with immutable Kura session write-back.

---

## Wave 8 — Unified Visual GUI

Spec: [design/ai-os.md](design/ai-os.md) · Tracker: [TOMAKE.md](TOMAKE.md)

One calm visual shell framed by `fuda`, sharing one design language, shortcut map, and toolbar — strictly thin presentation over existing CLIs, Context Backend, and SDKs:

- [ ] **Documents (`.docx` + `.pdf`):** native `.docx` line-by-line editing (no lossy Markdown round-trips) alongside crisp `.pdf` viewing and annotation.
- [ ] **Tables (`.xlsx` / Markdown×Excel hybrid):** auto-growing readable cells paired with real Excel formulas, multiline cells, and `.xlsx` compatibility.
- [ ] **Presentations & visual media:** calm viewer/annotator plus live Markdown/Typst slide authoring.
- [ ] **Calm Agent-First IDE mode:** LSP code intelligence, diffs, test runner, and streamlined agent workflows driving the exact same underlying CLIs and SDKs.

---

## Beyond Wave 8 — Lifelong Horizon

- **Shuzen Upkeeper:** scheduled workspace, backup, dependency, and system-health maintenance routines built cleanly on `kaika`, `miru`, and `kura`.
- **Personal web surfaces:** personal domain, mail, and self-hosted API endpoints adhering to the same SoC/SRP/DRY contracts.
- **Cross-OS ports:** portable Linux / cross-platform support for standalone tools (`kaika`, `kura`) without compromising native macOS craft on macOS-only tools (`fuda`).
- **Continuous evolution:** prune completed waves, keep interfaces invariant, and adapt cleanly across decades of macOS, hardware, and AI-runtime shifts.
