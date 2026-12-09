# kaika: the frictionless universal package manager

Status: **built (macOS v0.1, actively refined)** · Updated: 2026-12-07

Living design document for `kaika` (`kaika/`). Follows [conventions.md](conventions.md). Historical v0 drafts live in [archive/](archive/) ([spec](archive/kaika-v0-spec.md), [plan](archive/kaika-v0-plan.md), [review](archive/kaika-v0-review.md)).

## Goal and domain boundary

Throw something in, get the installed thing out. One CLI for installing, adopting, upgrading and removing software on a Mac across Homebrew (formulae & casks), `npm`, `uv`, Mac App Store (`mas`), editor extensions, browser extensions, and verified third-party vendor downloads — always showing its plan and output Homebrew-style (`==>`).

**Boundary with [`miru`](miru.md):** `kaika` owns **installing, updating, adopting and removing software**. Running app lifecycle (`restart`, `quit`, `open`, `kill`) belongs to [`miru`](miru.md). **`kaika restart` (`<app>` / `--all`) remains active in `kaika` until `miru` v0 ships**, after which it migrates to `miru`.

## Four inputs

| # | Input | Examples | Deterministic path | Uses Gemini key when | Status |
|---|---|---|---|---|---|
| 1 | **App or CLI name** | `obsidian`, `chome`, `Sublime Merge`, `ripgrep` | brew/cask/npm/uv/mas, recipes, Wikidata, GitHub, scored vendor downloads (~9 in 10 settle without AI) | several plausible vendor sites or downloads, no backend carries it | **Built** |
| 2 | **Plugin or free-form query** | `sine mod mgr`, `nordpass browser ext`, `prettier vscode ext` | Deterministic query split (product + host + kind + alias table) and registry lookup | ambiguous match among look-alikes or open-web lookup needed | **Built** (editor, browser, Sine; web researcher planned) |
| 3 | **Extension / add-on** | `vscode:ms-python.python`, `chrome:<id>`, AMO URL, `SKILL.md` | Marketplace APIs (VS Marketplace, Open VSX, Mozilla AMO v5), Chrome/Brave/Edge external extensions | picking among look-alikes; judging trustworthiness | **Built** (editors + browsers; MCP servers & AI skills planned) |
| 4 | **Follow instructions from a page** | `kaika from https://github.com/x/y` | Deterministic parser for fenced code blocks mapping into the fixed action vocabulary | prose steps or multi-step flows (unmapped steps stay T3 confirmed) | **Planned** |

Rule for all four: **the model reads and chooses; `kaika`'s own code acts.** A model never emits a command that runs.

## Shipped capabilities (macOS)

- **Core commands:** `install`, `uninstall` (`--zap`), `upgrade` (`--all`), `update`, `list` (`<group>` / `--all`), `search`, `info`, `outdated` (`--notify`), `status`, `setup`, `doctor` (`--fix`), `cleanup`, `schedule` (`on` / `off` / `status`), `config`, `completions`.
- **Upgraded adoption & inventory (`kaika adopt`):** discovers software installed outside `kaika` across apps (including subfolders and `extra_app_dirs`), `brew`, `npm`, `uv`, `mas`, `pip`, `cargo`, editors, local/symlinked CLI tools in `bin` directories (`extra_bin_dirs`), browser extensions, and Sine mods. `kaika adopt <name> | --all` brings items under management without mutating installed binaries or Homebrew state — detecting Electron updaters (`app-update.yml`), Sparkle feeds (`SUFeedURL`), `.pkg` and alias cask matches (mapping alternate app names/bundles to their canonical cask), symlinked CLI tools, and browser extensions. `kaika unadopt <name>` releases them without uninstalling; `kaika export` exports the managed inventory; `kaika recipe` inspects and manages curated/learned recipes.
- **Self-documenting configuration (`kaika config`):** manages `~/.kaika/kaika.toml` with built-in descriptions and defaults (`kaika config` / `list`, `get`, `set`, `unset`, `reset`, `path`, `edit`):
  - `order` — backend preference order (`brew,cask,uv,npm,mas,direct`)
  - `models` — enable/disable Gemini model calls (`on` / `off`)
  - `group_with_ai` — enable/disable AI grouping in `kaika list` (`on` / `off`)
  - `key_command` — shell command printing the Gemini API key on stdout (e.g. via `np`)
  - `key_store` — local secret storage (`keychain` / `none`)
  - `adopt` — auto-adopt outside software (`on` / `off`)
  - `default_browser` — default browser target for extension installs
  - `default_editor` — default editor target for extension installs
  - `zap_by_default` — default `--zap` cleanup behavior on uninstall (`on` / `off`)
  - `offline_check` — pre-flight offline check before network calls (`on` / `off`)
  - `extra_app_dirs` — additional directories scanned for `.app` bundles
  - `extra_bin_dirs` — additional directories scanned for local/symlinked CLI tools
- **Holds (`~/.kaika/rules.toml`):** `hide`/`unhide` (omit from `list`/`status`/notifications), `pin`/`unpin` (freeze version, syncing Homebrew pins), `block`/`unblock` (refuse install/upgrade and flag if present).
- **Source-accurate update checks:** checks App Store receipts, embedded Sparkle (`SUFeedURL`) / `electron-updater` (`app-update.yml`) feeds, Homebrew casks (including self-updating casks), vendor GitHub releases, `mas`, and `rustup check`. Preserves mod-loader additions (e.g. Sine inside Zen) across upgrades.
- **Fast status & IPC (`~/.kaika/status.json`):** `kaika schedule on` runs a daily update check and a `launchd` watcher (`io.kaika.watch`) that keeps `list`, `status`, and `outdated` cached and atomically writes `~/.kaika/status.json` (read via `kqueue` by [`yzkr-header`](terminal-home.md)). Passing `--fresh` bypasses the cache and re-queries live state.
- **Single-writer locking:** only one `kaika` process mutates `~/.kaika` state at a time.
- **Bootstrap (`kaika setup`):** detects missing prerequisites on first run and installs Xcode Command Line Tools, Homebrew, Node, `mas`, `uv` from one consolidated plan, asks about Python/pip (recommending `uv`), and runs the guided free Gemini key flow.
- **Temporary app restart:** `kaika restart <app> | --all` quits running GUI apps cleanly (skipping the terminal `kaika` runs inside and apps prompting to save) and reopens them in the background. Migrates to [`miru`](miru.md) once `miru` v0 ships.

## Browser extensions (shipped)

Goal: zero browser policy (`Managed by your organization`) by default, and the minimum clicks each browser allows.

- **Firefox & Zen (AMO API v5 + profile drop):** resolved via Mozilla's Add-ons API v5, downloaded as `.xpi`, verified against the store's published SHA-256, and dropped into the browser's active profile (quitting and reopening the browser around the write; user enables it inside the browser). `kaika uninstall` moves the extension (or Sine mod) to Trash around a clean quit/reopen.
- **Chrome, Brave & Edge (External Extensions JSON):** writes `External Extensions/<id>.json` pointing at the Chrome Web Store update URL. The browser picks it up on next start and prompts with a single native Enable dialog — no admin rights, no policy banner. Fallback: focused `--app=<store URL>` window. `kaika uninstall` removes the external-extension JSON (and opens the browser's extensions page when the browser protects user-enabled extensions).
- **Safari:** installs the host macOS app (`cask` / `mas`) and opens Safari Settings → Extensions.
- **Policy (opt-in only):** `ExtensionInstallForcelist` / Firefox `policies.json` remain off by default (`kaika config set browser_policy on`).

## AI path and privacy disclosure

**Retired local-model stack:** the original v0 local fallback (`H2O-Lightning-4B` / `llama-server` / `model.rs`) has been retired. `kaika` now has **one AI path: a free Gemini API key**, resolved via the shared lookup order in [conventions.md](conventions.md) (`GEMINI_API_KEY` > `key_command` > macOS Keychain > `~/.kaika/.env`).

Order of use: **deterministic resolution first → Gemini key → ask the user.**

- **Decision calls:** `gemini-decision-1` (typed closed choice with calibrated probabilities, no free text) answers first; unsure answers fall back to `gemini-3.8-flash` constrained strictly to option keys. Untrusted web text passes through `quarantine` before reaching any model.
- **`kaika list` grouping:** when a Gemini key is configured and `group_with_ai` is enabled, `kaika list` sends **`source:name` pairs of your installed software** to `gemini-3.8-flash` in the background to assign display groups (cached per item in `~/.kaika/groups.toml`). Browser and editor extensions are never sent. Setting `kaika config set group_with_ai off` disables list grouping while keeping model-assisted install resolution available.
- **Privacy disclosure:** Google's free Gemini API tier may be used by Google to improve its products (falling under the **Public** privacy tier in [ai-os-models.md](ai-os-models.md)). `kaika setup` discloses this upfront: candidate package/page texts, installed `source:name` pairs for `list` grouping, and (when input 4 ships) public README/page text are sent to Google. Setting `KAIKA_MODELS=off` (or `kaika config set models off`, or omitting a key) keeps everything 100% local — `list` falls back to grouping by source and ambiguous installs ask you directly.

## Architecture and safety tiers

```text
input (app | query | extension | page URL)
  1. parse     deterministic: classify input, split queries into product/host/kind
  2. resolve   deterministic: backends, recipes, registries (VS Marketplace, Open VSX, AMO v5, Web Store, npm, GitHub, Wikidata)
  3. research  only if 2 is empty/ambiguous: candidate fetch with evidence
  4. decide    typed choice over closed candidate list (gemini-decision-1 → gemini-3.8-flash); unsure → ask user
  5. plan      deterministic compile to fixed action vocabulary (no free-form shell)
  6. show      print ==> plan; ask only when consent is required (-n stops here; non-TTY without -y exits 4)
  7. execute   streamed ==> output; verify signature/notarization/Team ID/checksum; record in manifest with undo
```

- **T0 read-only** (`search`, `info`, `status`, `-n`): no prompt.
- **T1 user-scope, reversible** (`brew` formula, `npm`/`uv` tool, verified IDE extension, external-extension JSON): plan shown, no prompt when explicitly named.
- **T2 apps** (cask, vendor download): verified signature, Apple notarization, Team ID, and published checksum; failure aborts with exit `3` (`-f` overrides).
- **T3 beyond the named thing** (`sudo`, first-run bootstrap, browser policy, login items / launch agents, rc-file edits, MCP servers, unmapped README steps): explicit confirmation required; non-TTY exits `4`.
- **Flags & exit codes:** `-n`, `-y`, `-f`, `-q`, `-v`, `--json`, `--fresh`, and exit codes `0, 1, 2, 3, 4, 69` per [conventions.md](conventions.md).

## Remaining roadmap

1. **Migrate `kaika restart`** to [`miru`](miru.md) once `miru` v0 ships.
2. **Input 4 (`kaika from <url>`):** deterministic README/docs code-block parser into the fixed action vocabulary, with quarantine and T3 confirmation for unmapped steps.
3. **AI skills & local MCP servers:** copy `SKILL.md` bundles into host skill directories and patch client MCP configs (`write_config`) with mandatory T3 confirmation.
4. **Web researcher:** open-web candidate discovery feeding the quarantined decider when registries miss.
5. **Cross-platform builds (later):** Linux `kaika` and Windows `kaika` as separate OS-native builds sharing recipes, corpus, action vocabulary, safety tiers, and `==>` output conventions.
