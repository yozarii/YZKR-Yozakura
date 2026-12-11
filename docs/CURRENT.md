# YZKR Current State

Status: **living snapshot** · Updated: 2026-12-11

> **Public-Repo Privacy Boundary:** This repository is public. `docs/CURRENT.md` records **repository, tool, and architecture state only** — never personal machine state, credentials, local paths outside the repo, or private notes. Personal machine-wide state lives strictly outside git in `~/.local/state/yzkr/CURRENT.md` (and the future local Kura vault).

## Resume Snapshot

| Field | State |
|---|---|
| **Current Wave** | **Wave 4: `fuda` v1 shipped** → **`fuda` v2 spec approved & plan ready** |
| **Branch** | `main` |
| **Built: `kaika`** | **v0.1 shipped** (Rust, 436 tests passing) — cross-manager coordination, `desktopSoftware` App Store checks + ICU `@rg=` storefronts, TCC-safe browser tracking, sub-app reclassification, Gemini Google Search–grounded discovery ([design/kaika.md](design/kaika.md)) |
| **Built: `terminal/`** | **v3** (Rust + Ghostty, 45 tests passing) — calm single-column `8 / 15 / 2`-row `yzkr-header`, `kqueue` + `DEC ?2026`, `HH:MM` clock (no seconds), single-line `net`, generic `agents`, `yzkr-lines` zero-leak `⌥⌘1/2/3/H` keybind interceptor + `header` shell helper ([design/terminal-home.md](design/terminal-home.md)) |
| **Built: `fuda/`** | **v1 shipped** — Swift/AppKit menu bar app, 92 Core unit checks via `./fuda/build.sh test`, WindowServer `⌘Tab`/`⇧⌘Tab` MRU suppression + Carbon `RegisterEventHotKey` (`⌘Tab` 2-card swap, `⌥Tab`/`⇧⌥Tab` & 3-finger swipe deck flip), margins & shapes, window actions, Preferences window, vector stacked-cards menu bar & `.icns` app icon, persistent `fuda signing` codesign, macOS CI ([README](../fuda/README.md) · [design/fuda.md](design/fuda.md)) |
| **Designed (Next)** | **`fuda` v2** (approved — Spatial Slots `1..9` & layered Slots on Stage Manager, `⌥1..9`, 120Hz Spatial Overview, 6 layout modes with no tiling, proactive Space focus & Named Spaces, Deck Pill, Focus Curtain, lean 3-click Accessibility-only menu bar, reversible Dock/Desktop suppression, Quiet Hot Corners, cross-display toss, Monitor profiles: [design/fuda.md](design/fuda.md) · [design/fuda-plan.md](design/fuda-plan.md)), `kasumi` ([design/kasumi.md](design/kasumi.md)), `miru` ([design/miru.md](design/miru.md)), `kura` ([design/kura.md](design/kura.md)), `AI OS` ([design/ai-os.md](design/ai-os.md)) |
| **Open / Deferred** | 1. `kaika restart` stays in `kaika` until `miru` v0 ships (Wave 5).<br>2. macOS system-control CLIs (Control Terminal) and Spotlight/command-palette launcher candidates (`Vicinae`, `Asyar`, `Cling`) are tracked in [TOMAKE.md](TOMAKE.md).<br>3. SketchyBar is dropped. |
| **Next Pickup Step** | Review [design/fuda-plan.md](design/fuda-plan.md) and start **`fuda` v2.1** (Task 1: expanded layout modes & v2 settings schema). |

Operating docs: [CONVENTIONS.md](CONVENTIONS.md) (shared contracts) · [PLAN.md](PLAN.md) (forward-looking roadmap) · [handoff/README.md](handoff/README.md) (multi-agent mailbox) · [design/README.md](design/README.md) (specs).

---

## Recent Activity Log

*(Rolling cap: keep the last ~15–20 major milestones here; older commit-level history lives in `git log`.)*

- **2026-12-11 · `fuda` v1 shipped:**
  - Built native Swift/AppKit window deck and wallpaper-margin app (`fuda/`, 92 Core unit checks, zero dependencies, SIP on) with vector stacked-cards menu bar & `.icns` icon, Preferences window, read-only system checks, and macOS CI workflow.
  - Replaced keystroke `CGEventTap` with WindowServer `CGSSetSymbolicHotKeyEnabled` (cleanly suppressing and restoring native `⌘Tab` / `⇧⌘Tab` MRU) + Carbon `RegisterEventHotKey` for all shortcuts (`⌘Tab` / `⇧⌘Tab` immediate 2-card swap, `⌥Tab` / `⇧⌥Tab` & 3-finger swipe deck flip, halves, reshape, toggle shape, panic chord), keeping `CGEventTap` strictly for the left-edge strip block.
  - Fixed self-window AX stalls (in-process AppKit fast path for Preferences), Electron/Chromium focus & launch placement races, prefixed Settings/Preferences window heuristics, and automated Keychain Code Signing trust in `fuda/build.sh signing` so Accessibility survives rebuilds.
- **2026-12-11 · `kaika` v0.1 shipped:**
  - Fixed Universal/Mac Catalyst App Store false positives by switching iTunes lookup to `entity=desktopSoftware` and honoring macOS `@rg=` locale region overrides.
  - Added TCC-safe browser profile scanning (preventing `launchd` refreshes from pruning adopted Chrome extensions under `com.apple.macl`), filtered Chromium themes and default pre-installed extensions, and reclassified adopted sub-apps (`part_of_app_in`) to `system`.
  - Shipped Gemini Google Search–grounded open-web discovery (`discovery/web.rs`) and wired it into `kaika install` and `kaika adopt` (including re-probing `direct` apps without an update source).
- **2026-12-07 · Wave 3 (Terminal v3, `kaika` polish & operating docs):**
  - Redesigned `yzkr-header` to the **v3 calm single-column layout** (`DEFAULT = 8`, `EXPANDED = 15`, `STRIP = 2` rows), restrained lavender/muted-purple palette (`cyan` active, `orange` attention), `HH:MM` clock without seconds, single-line `net` (`↓ / ↑ + vpn`), generic `agents` row, zero CPU/cores/top noise, and instant zero-leak `⌥⌘1/2/3/H` switching via `yzkr-lines` (`mode-<pid>`) + `header` shell helper.
  - Polished `kaika` v0.1 with 5 `adopt` fixes and a self-documenting 12-key `config` surface.
  - Updated `fuda` (`YZKR` left-side menu bar `NSPanel` next to `Help` + notch fallback, Zen-style frosted-glass popover, hidden-icon grid, YT Music Mini-Player with `MediaBridge` + Little Zen, SketchyBar dropped), `miru` (`miru state` interactive telemetry view + unified AI session/subagent monitoring via additive `"agents"` in `status.json`), `terminal-home`, and `conventions` design docs.
  - Added living operating docs: [PLAN.md](PLAN.md), [CURRENT.md](CURRENT.md), and [handoff/README.md](handoff/README.md).
- **2026-12-07 · Wave 2 (Foundations, Architecture & `kqueue` Upgrade):**
  - Expanded `fuda` design/plan, added `miru`, `conventions`, and `ai-os`/`ai-os-models` designs, and reconciled `kura` and `kaika` docs around SoC/SRP/DRY and the two-surface architecture (`1bde6f5`).
  - Retired `kaika`'s local model, fixed security/performance bugs, added CLI features, and split integration tests (`658f9aa`).
  - Aligned Ghostty sizing with `fuda`'s Compact frame, added OSC 7/133 shell integration, and migrated `yzkr-header` to an event-driven `kqueue` loop (`d2a971d`).
  - Cleaned repo scaffolds, added symlink-safe `bin/kaika` and `bin/yzkr-home` launchers, root `README.md`, and CI (`eae0dee`).
- **2026-12-03 – 2026-12-07 · Wave 1 (Initial `kaika` v0 & Ghostty Home Base):**
  - Shipped initial `kaika` v0 package manager (source update checks, hide/pin/block, `adopt`, `upgrade --all`, `restart --all`, `status.json`).
  - Shipped initial Ghostty Terminal Home Base (replaced earlier Ghostty + `tmux` build with native Ghostty split, Rust `yzkr-lines` + `yzkr-header`, and idempotent `terminal/install` & `terminal/uninstall`).
  - Approved `fuda` v1/v2 design and implementation plan and created `docs/TOMAKE.md` backlog.
