# Design docs

Status: **index** · Updated: 2026-12-07

All active YZKR design documents live here. Future CLI ideas without designs yet are tracked in [../TOMAKE.md](../TOMAKE.md).

## Active designs

| Doc | Scope | Status | Updated |
|---|---|---|---|
| [conventions.md](conventions.md) | Shared IPC (`status.json`), CLI flags & exit codes, paths, IDs, key lookup, Rust packaging | **Active** | 2026-12-07 |
| [kaika.md](kaika.md) | Universal macOS package manager (apps, extensions, adoption, holds, updates) | **Built (v0.1, actively refined)** | 2026-12-07 |
| [terminal-home.md](terminal-home.md) | Ghostty synthwave terminal home screen, `yzkr-header` & `yzkr-lines` | **Steps 1, 2 & 4 built** | 2026-12-07 |
| [fuda.md](fuda.md) · [fuda-plan.md](fuda-plan.md) | Window deck, margin shapes, menu bar hiding, Dock/desktop chrome, profiles, scratchpads | **Approved (next to build)** | 2026-12-07 |
| [miru.md](miru.md) | Companion CLI for running apps (`restart`/`quit`), background services, logs & ports | **Design** | 2026-12-07 |
| [kura.md](kura.md) | Personal library CLI & Librarian v1 (`hitsu`), vault schema, ZDR & restic backups (issue #5) | **Design** | 2026-12-07 |
| [ai-os.md](ai-os.md) | Thin AI OS foundation, Context Backend, immutable session write-back & planes (issue #1) | **Design** | 2026-12-07 |
| [ai-os-models.md](ai-os-models.md) | Model tiers, OpenRouter gateway, privacy tiers, fallbacks & circuit breaker (issue #1) | **Design** | 2026-12-07 |

## Domain boundaries at a glance

- **`kaika`** installs, updates, adopts, and removes software.
- **`fuda`** manages windows, deck switching, and macOS chrome (menu bar, Dock, desktop clutter).
- **`miru`** manages running GUI apps, background processes, declarative services, logs, and ports (absorbing `kaika restart` once `miru` v0 ships).
- **`kura`** files and retrieves personal knowledge in the Obsidian vault without rewriting content.
- **`ai-os`** connects `kura`, repos, and local AI sessions through a thin Context Backend over the shared model gateway.

## Archive

Superseded historical v0 documents kept for reference in [archive/](archive/):

- [archive/kaika-v0-spec.md](archive/kaika-v0-spec.md) — original v0 spec (2026-11-21)
- [archive/kaika-v0-plan.md](archive/kaika-v0-plan.md) — original v0 implementation plan (2026-11-21)
- [archive/kaika-v0-review.md](archive/kaika-v0-review.md) — independent v0 review (2026-11-22)
