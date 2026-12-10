# kasumi: clean-room Nebula visual engine, Spotlight launcher & 1-layer Settings Studio for Zen Browser

Status: **approved (v1 scope; no code yet)** · Updated: 2026-12-10

Follows [conventions.md](conventions.md) (SoC · SRP · DRY, invariant layouts, explicit boundaries, public-repo safety). Target runtime: **Zen Browser `1.25.1b`** (developed on Apple-silicon macOS, architected cross-platform for Linux and Windows public release via **Sine**).

---

## 1. Intent and Why

Zen Browser gives Firefox a modern vertical-tab foundation, native workspace gradients, and a standalone Settings window (introduced in `1.25`). Three gaps keep it from feeling like a cohesive, lifelong daily driver:

1. **Visual polish vs. coverage trade-off:** Existing mods either deliver lush Nebula-style glass/pill visuals across only the most visible surfaces (leaving popups, folders, extensions, and the new `1.25` Settings window half-styled) or achieve deep chrome coverage in an aesthetic (Dia / Arc 2.0) that clashes with Zen's translucent gradient identity.
2. **Multi-layer settings friction:** Zen `1.25`'s standalone Settings window is fast and clean, yet clicking **Mods** (`[data-action="open-mods"]`) still closes the Settings window and detours through a 2–3 layer `about:preferences#paneZenMarketplace` tab. Configuring a visual mod should never require leaving the Settings window or hunting through nested tabs while trying to see changes behind it.
3. **Predictable color authoring & launcher ergonomics:** Raw CSS hex/text inputs break contrast, lose harmony with Zen's workspace gradients, and feel clumsy. And pressing `Cmd+T` should open a keyboard-first, macOS Spotlight-caliber floating glass launcher — not an under-styled address bar.

`kasumi` (霞, "mist / haze") solves all three in a **clean-room, public-repo-ready Sine mod** with zero forked code from Nebula, Arc 2.0, or Zia.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals (Locked v1 Scope)

1. **Nebula Visual & Motion Engine:** 100% Nebula visual philosophy — pill-shaped geometry everywhere, layered translucent glass, live harmony with Zen's workspace gradients (`--zen-primary-color` / `--zen-main-browser-background`), and fluid expressive motion curves with `prefers-reduced-motion` respect.
2. **Deep Chrome Coverage:** Arc 2.0 / Zia-grade engineering thoroughness across every Zen chrome surface — sidebar, vertical/pinned/Essential tabs, tab folders, pinned extensions, workspaces strip, URL bar & omnibox popups, context/app menus & panels, split-view separators, and Zen's standalone Settings window — styled strictly in Nebula's glass/pill language.
3. **Spotlight `Cmd+T` Launcher:** Centered floating glass launcher built by augmenting Zen `1.25`'s native `gURLBar[zen-newtab]` engine (`ZenUrlbarController`) with a Spotlight glass shell and custom `UrlbarProvider`s — inheriting Firefox frecency, search engines, switch-to-tab, containers, IME, and `ZenUBGlobalActions` while adding `kasumi` commands, quick toggles, and workspace jumps.
4. **1-Layer Settings Studio + Unified Mods Manager:** Hook directly into Zen `1.25`'s standalone Settings window (`chrome://browser/content/zen-components/windows/zen-settings-window.xhtml`) so both **Kasumi** (mod settings) and **Mods** (unified Sine + native Zen Mods manager) are 1-click top-level sidebar categories. Dragging sliders or color dots updates `:root` CSS variables and `Services.prefs` live at 60–120fps across all open browser windows visible behind the floating Settings window.
5. **Local Deterministic Zen-Style Gradient Picker:** A uniform, reusable color & gradient picker for every color setting, backed by a 100% pure local OKLCH/OKLab constraint & converter engine (mode locks such as 1-dot solid vs. multi-stop gradient, lightness/chroma/contrast clamping, deterministic outputs to `hex`, `rgba()`, `linear-gradient()`, and `light-dark()`).

### Non-Goals (Deferred to Post-v1 Phases)

- Zia-style utility widgets (media/PiP floating cards, drag-to-split helpers, custom tab-audio equalizers) — deferred to post-v1 modules on top of v1's module boundaries.
- Website content theming (`userContent.css` site-specific skins) — v1 ships a minimal `content.css` reserved strictly for Zen's own internal `about:` pages (`about:preferences` fallback, `about:newtab` if enabled); arbitrary third-party websites are untouched.
- Replacing Zen's native workspace gradient engine (`ZenGradientGenerator`) — `kasumi` reads and harmonizes with it, never fights it.
- Custom mod store / marketplace browser UI inside v1 — the Unified Mods Manager handles local lifecycle (list, search, toggle, configure, check/apply updates, uninstall) and offers an explicit 1-click escape hatch to legacy `about:preferences#paneZenMarketplace` / Sine store when installing new mods.

### Anti-Goals (Failure Even If Technically Working)

- **No forked upstream mod code:** Zero copy-paste from Nebula, Arc 2.0, or Zia. Clean-room CSS, JS/TS, and icons/assets only.
- **No 2–3 layer settings detours:** Reopening `about:preferences` as the primary way to configure `kasumi` or toggle mods violates the core invariant.
- **No jank or frame drops during live tuning:** Writing `Services.prefs` synchronously on every `pointermove` without `requestAnimationFrame` coalescing or triggering full stylesheet rebuilds while dragging a slider/color dot is unacceptable.
- **No LLM / network calls in the picker or runtime UI loop:** Color math, clamping, harmony, and conversion are 100% local and deterministic.
- **No personal machine data in repo:** Public-repo safe; dev sync resolves the Zen profile dynamically at runtime (CLI arg / env var / auto-discovery) and never commits local profile paths.
- **No silent breakage on Zen beta DOM churn:** Missing Settings window DOM hooks must degrade cleanly to Sine's generated `preferences.json` without throwing uncaught exceptions into browser startup.

---

## 3. Approaches Considered

| Approach | Summary | Trade-offs | Verdict |
|---|---|---|---|
| **A. Schema-Driven Modular Mod + `esbuild` Pipeline** *(Chosen)* | TypeScript source organized by strict SoC (`schema/`, `core/`, `styles/`, `modules/`, `build/`). Single schema drives runtime Settings Studio UI, `:root` CSS var binding, `Services.prefs` defaults, validation/clamping, and generated Sine `preferences.json` + `theme.json`. Pure `core/` tested hermetically with `node:test`. `esbuild` outputs flat Sine artifacts (`chrome.css`, `content.css`, `index.uc.js`, `theme.json`, `preferences.json`). | Adds a lightweight Node 26 + `esbuild` build step, but guarantees DRY between runtime controls, prefs, CSS vars, and Sine fallback manifest; enables real unit tests for color math and pref logic. | **Selected** — best fit for lifelong YZKR maintainability and public Sine release. |
| **B. Raw Hand-Authored Sine Files (No Build Step)** | Author `chrome.css`, `index.uc.js`, `theme.json`, and `preferences.json` directly as plain files. | Pref names, bounds, defaults, CSS vars, and picker constraints must be duplicated across 4 files; no modular TypeScript types; hard to unit-test OKLCH clamping without a custom harness. | Rejected — violates DRY and scales poorly across deep chrome + custom UI modules. |
| **C. Standalone Custom Spotlight + Standalone Settings Window** | Build an independent `kasumi`-owned XUL/HTML window for settings and a fully custom `Cmd+T` overlay that queries `PlacesUtils` / `SearchService` directly. | Reimplements Firefox URL autocomplete, IME, search engine switching, and Zen's existing Settings window chrome; feels bolted-on rather than native to Zen `1.25`. | Rejected — duplicates platform internals and breaks the 1-layer native Zen Settings invariant. |

---

## 4. YZKR Placement & Ownership Boundary

| Aspect | Specification |
|---|---|
| **Repository directory** | `kasumi/` (top-level YZKR subproject; self-contained `package.json`, zero coupling to Rust/Swift tools) |
| **Design doc** | `docs/design/kasumi.md` (indexed in `docs/design/README.md` and `docs/design/conventions.md` once approved) |
| **Single Responsibility (SRP)** | Owns Zen Browser visual chrome (`Nebula` theme/motion), `Cmd+T` Spotlight launcher augmentation, and 1-layer Settings Studio + Unified Mods Manager inside Zen. Never manages OS windows (`fuda`), app lifecycle (`miru`), or package installation (`kaika`, which tracks Sine via `kaika/recipes/sine.toml`). |
| **Pref namespace** | `uc.kasumi.*` (follows Sine's `uc.<mod>.*` convention) |
| **CSS custom property prefix** | `--kasumi-*` |
| **Sine mod ID** | `kasumi` |
| **Distribution layout** *(design call)* | `kasumi/dist/` stays gitignored in `YZKR` (matching `fuda/build/` and `target/`); public Sine releases publish `dist/` via GitHub Releases or a dedicated orphan release branch rather than committing bundled build output to `main`. |
| **Toolchain** | Node `>=22` (developed on `/opt/homebrew/bin/node` `v26.15.0`), TypeScript (strict), `esbuild`, native `node:test` (zero heavy test runner), `prettier`/Biome or `tsc --noEmit` quality gate. |

---

## 5. Verified Platform Contracts (Zen `1.25.1b` & Sine)

Verified directly against `/Applications/Zen.app/Contents/Resources/browser/omni.ja` (`1.25.1b`) and `/Applications/Zen.app/Contents/Resources/config.js`:

### 5.1 Zen `1.25.1b` Standalone Settings Window

| Contract Element | Verified Value in Zen `1.25.1b` |
|---|---|
| Window chrome URI | `chrome://browser/content/zen-components/windows/zen-settings-window.xhtml` |
| Window type & root ID | `windowtype="Zen:Settings"`, `#zen-settings-window`, `#zen-settings-root` |
| Controller global | `window.gZenSettingsWindow` (`nsZenSettingsWindow`) |
| Sidebar category list | `#zen-settings-categories` containing `<button class="zen-settings-category" role="tab" data-pane="<id>" aria-controls="zen-settings-pane-<id>">` |
| Pane host container | `#zen-settings-panes` containing `<section id="zen-settings-pane-<id>" class="zen-settings-pane" role="tabpanel" data-pane="<id>">` |
| Pane title header | `#zen-settings-title` |
| Footer Mods link | `#zen-settings-links > button[data-action="open-mods"]` (stock behavior calls `window.openPreferences("paneZenMarketplace"); window.close();`) |
| Search filter (`Cmd+F`) | `ZenSettingsFilter` dynamically scans `.zen-settings-category[data-pane]`, `#zen-settings-pane-<id>`, `.zen-settings-group > h2`, and `.zen-settings-row` |
| Document CSP | `<?csp default-src chrome: resource:; img-src chrome: resource: moz-icon: blob: https: data:; object-src 'none'; ?>` |

**Verified integration invariants:**
1. **`showPane()` Fluent guard:** `ZenSettingsWindow.mjs#showPane()` runs `document.l10n.setAttributes(titleEl, selected.querySelector("[data-l10n-id]").dataset.l10nId)`. Calling stock `showPane` on an injected category without a `[data-l10n-id]` child throws a `TypeError`. `settings-bridge` must wrap `gZenSettingsWindow.showPane` (idempotently, once per window) so `kasumi`-owned panes update `#zen-settings-title` directly from schema labels without touching Fluent, while delegating all built-in panes untouched to the original `showPane`.
2. **CSP-safe styling:** Because `zen-settings-window.xhtml` enforces `default-src chrome: resource:`, injecting `<style>` tags or `data:` stylesheets is blocked. All Settings window CSS (both Nebula styling for Zen's native panes and layout styles for `kasumi`'s injected panes & Gradient Picker) loads via `chrome.css` (scoped with `@-moz-document url("chrome://browser/content/zen-components/windows/zen-settings-window.xhtml")`) or `nsIStyleSheetService` (`USER_SHEET`), with dynamic visual values updated exclusively via CSSOM `element.style.setProperty(...)`.
3. **Native `Cmd+F` search compatibility:** Injected panes render using Zen's `.zen-settings-group`, `<h2>`, `.zen-settings-card`, and `.zen-settings-row` class hierarchy so `ZenSettingsFilter` indexes every `kasumi` setting and every installed mod automatically.

### 5.2 Zen `1.25.1b` URL Bar & Native Mods APIs

| Subsystem | Verified Contract |
|---|---|
| `Cmd+T` floating URL bar | `ZenUrlbarController` (`zen.urlbar.replace-newtab`, `gURLBar[zen-newtab]`), `ZenUBActionsProvider`, `ZenUBGlobalActions` |
| Custom `UrlbarProvider` registration | `ChromeUtils.importESModule("moz-src:///browser/components/urlbar/UrlbarProvidersManager.sys.mjs")` → `ProvidersManager.getInstanceForSap("urlbar").registerProvider(provider)` |
| Native Zen Mods API | `window.gZenMods` (`getMods()`, `getModPreferences(mod)`, `enableMod(id)`, `disableMod(id)`, `removeMod(id, true)`, `checkForModsUpdates()`, `updateMods()`, `triggerModsUpdate()`) |
| Zen design tokens | `zen-theme.css` (`--zen-space-*`, `--zen-size-*`, `--zen-border-radius-*`, `--zen-primary-color`, `--zen-main-browser-background`, `--zen-themed-toolbar-bg`) |

### 5.3 Sine Mod & Loader Contract

- **Loader:** `config.js` registers `<profile>/chrome/utils/chrome.manifest` and imports `chrome://userscripts/content/sine.sys.mjs`.
- **Mod directory:** `<profile>/chrome/sine-mods/<id>/` with profile-level registry `<profile>/chrome/sine-mods/mods.json`.
- **Emitted Sine package (`dist/`):**

```text
dist/
├── theme.json          # Sine manifest (id, name, version, author, homepage, style, scripts, preferences)
├── preferences.json    # Generated from src/schema/ — complete fallback controls in Sine/about:preferences
├── chrome.css          # Bundled per-surface Nebula CSS (browser.xhtml + zen-settings-window.xhtml)
├── content.css         # Minimal internal about: page styling
└── index.uc.js         # Single bundled IIFE/ESM runtime script loaded by Sine across chrome windows
```

`theme.json` script entry targets `chrome://browser/content/browser.xhtml` (primary browser window), from which `settings-bridge` attaches a process-wide singleton `Services.ww` observer (`domwindowopened`) plus scans `Services.wm.getEnumerator("Zen:Settings")` so the Settings window is hooked whether it is opened before or after a browser window. Using a single process-wide bootstrap guard (keyed on `Services` / global symbol) prevents duplicate observers when multiple browser windows are open.

---

## 6. Architecture (Approach A — Schema-Driven Modular Mod)

Strict SoC / SRP / DRY across five layers:

```text
kasumi/
├── package.json
├── tsconfig.json
├── src/
│   ├── schema/
│   │   ├── index.ts                # Exports unified KasumiSchema + SchemaVersion
│   │   ├── tokens.schema.ts        # Visual tokens: glass, blur, pill radii, spacing, motion, accents
│   │   ├── chrome.schema.ts        # Per-surface toggles & density controls
│   │   ├── spotlight.schema.ts     # Spotlight launcher layout, providers, shortcuts
│   │   ├── presets.ts              # Built-in curated Nebula presets (e.g. Nebula Mist, Deep Glass, Crisp Pill)
│   │   └── types.ts                # Strict discriminated unions for SettingDef, ColorConstraint, PresetDef
│   ├── core/
│   │   ├── color-engine/
│   │   │   ├── oklab.ts            # Pure sRGB ↔ Linear RGB ↔ OKLab ↔ OKLCH math
│   │   │   ├── constraints.ts      # Mode locks (solid/gradient), L/C/H bounds, WCAG contrast clamping
│   │   │   ├── converters.ts       # Deterministic serializers: hex, rgba(), linear-gradient(), light-dark()
│   │   │   ├── harmony.ts          # Optional derivation from Zen's workspace accent (--zen-primary-color)
│   │   │   └── index.ts
│   │   ├── prefs-store.ts          # Typed schema-validated PrefAdapter (abstracts Services.prefs for unit tests)
│   │   ├── css-sync.ts             # Schema → CSS custom property map + rAF-coalesced multi-window broadcaster
│   │   └── mod-registry.ts         # Unified pure model & merge/sort/filter logic for Sine + Zen Mods
│   ├── styles/
│   │   ├── tokens.css              # --kasumi-* default variables + Zen token harmony fallbacks
│   │   ├── motion.css              # Shared easing curves, springs, reduced-motion overrides
│   │   ├── primitives.css          # Pill geometry, layered glass surfaces, specular borders, focus rings
│   │   ├── surfaces/
│   │   │   ├── sidebar.css         # Sidebar container, compact mode, hover reveal, workspaces strip
│   │   │   ├── tabs.css            # Vertical tabs, pinned tabs, Essentials grid, tab groups/folders
│   │   │   ├── toolbar.css         # Toolbar buttons, pinned extensions, window controls (macOS/Win/Linux)
│   │   │   ├── urlbar.css          # Standard URL bar + Spotlight Cmd+T floating glass shell
│   │   │   ├── popups.css          # Menupopups, panels, context menus, unified extensions, site data
│   │   │   ├── split-view.css      # Split-view dividers, active pane rings, Glance overlay
│   │   │   └── settings-window.css # Scoped @-moz-document styling for zen-settings-window.xhtml + Gradient Picker
│   │   ├── chrome.entry.css        # Ordered import entry bundled into dist/chrome.css
│   │   └── content.entry.css       # Minimal internal about: page entry bundled into dist/content.css
│   ├── modules/
│   │   ├── runtime.ts              # Entry point: singleton guard, PrefsStore init, multi-window CSS sync, module mount
│   │   ├── gradient-picker/
│   │   │   ├── picker-view.ts      # Reusable Zen-style 2D canvas + dot handles + lightness/alpha/angle/mode controls
│   │   │   └── picker-popover.ts   # Anchored floating picker popover usable on any color setting row
│   │   ├── settings-bridge/
│   │   │   ├── window-hook.ts      # Services.ww domwindowopened + Zen:Settings detection + fallback detection
│   │   │   ├── kasumi-pane.ts      # Schema-driven renderer for 1-layer "Kasumi" Settings Studio pane
│   │   │   ├── mods-pane.ts        # 1-layer Unified Mods Manager pane (Sine + Zen adapters)
│   │   │   ├── sine-adapter.ts     # Reads/mutates Sine mods via SineAPI / chrome/sine-mods/mods.json
│   │   │   └── zen-mods-adapter.ts # Bridges window.gZenMods for native Zen Mods
│   │   └── spotlight/
│   │       ├── spotlight-shell.ts  # Augments gURLBar[zen-newtab] with Spotlight backdrop, glass frame, category hints
│   │       └── kasumi-provider.ts  # Custom UrlbarProvider (Kasumi actions, quick toggles, presets, workspaces, open Settings)
│   └── build/
│       ├── build.ts                # esbuild JS + CSS bundling + manifest/preferences.json generator
│       ├── emit-manifests.ts       # Pure schema → theme.json + preferences.json emitter
│       └── dev-sync.ts             # Copies dist/ to discovered Zen profile's chrome/sine-mods/kasumi/ (with --profile / --dry-run)
└── tests/
    ├── color-engine.test.ts        # OKLCH round-trip, gamut clamping, contrast floor, mode locks, serializers
    ├── prefs-store.test.ts         # Schema validation, clamping, defaults, preset application, dirty-diffing
    ├── css-sync.test.ts            # CSS variable generation, rAF coalescing, multi-window broadcast
    ├── mod-registry.test.ts        # Unified Sine + Zen Mods merge, filtering, state transitions
    └── emit-manifests.test.ts      # Determinism & Sine schema conformance for theme.json + preferences.json
```

---

## 7. Core Subsystems & Data Flows

### 7.1 Single-Source Schema (`src/schema/`)

Every configurable knob is defined **once** as a typed `SettingDef`:

| Field | Purpose | Consumed By |
|---|---|---|
| `id` | Stable key (e.g. `glass.blur`, `accent.surface`) | Pref key (`uc.kasumi.<id>`), DOM `data-setting-id` |
| `section` | Studio group (`Presets & Theme`, `Glass & Surfaces`, `Geometry & Pills`, `Motion`, `Chrome Surfaces`, `Spotlight`, `Advanced`) | Settings Studio grouping, Zen `Cmd+F` search, `preferences.json` headers |
| `kind` | `"boolean" \| "number" \| "enum" \| "color"` | Control renderer, pref type, Sine fallback type |
| `default` | Typed default value (or `light-dark` / gradient object for `color`) | `PrefsStore`, `css-sync`, `preferences.json` |
| `constraints` | Numeric `{ min, max, step, unit }` or `ColorConstraint` (Section 7.2) | Slider/stepper, Gradient Picker, `PrefsStore` sanitizer |
| `cssVar` | Optional `--kasumi-*` CSS variable name + formatter | `css-sync` live `:root` updates |
| `rootAttr` | Optional `[kasumi-<attr>="..."]` attribute on `:root` for structural CSS toggles (e.g., compact pills, animations off, spotlight enabled) | `css-sync` + `styles/surfaces/*.css` |
| `requiresRestart` | Default `false` (v1 invariant: **0 visual settings require restart**; only deep provider toggles if any) | Settings Studio badge + Sine `preferences.json` |
| `livePreview` | `"instant"` (60–120fps CSSOM) or `"commit"` | Controls pointermove vs. pointerup pref write behavior |

### 7.2 Local Deterministic Color & Gradient Engine (`src/core/color-engine/`)

Every color setting uses the same reusable **Zen-style Gradient Picker** backed by `core/color-engine`:

1. **Canonical internal representation (`ColorValue`):**
   - `mode`: `"solid" | "gradient"`
   - `stops`: 1 stop (when `solid`) or 2–3 stops (when `gradient`), each in OKLCH `{ l: 0..1, c: 0..0.4, h: 0..360, alpha: 0..1, pos: 0..100 }`
   - `angle`: `0..360` degrees (gradient mode)
   - `harmony`: `"custom" | "zen-accent"` (optional live link to Zen's current workspace `--zen-primary-color` with deterministic L/C/alpha offset)
2. **Light/Dark authoring & pref serialization** *(design call)*:
   - **Single-source light/dark derivation:** Users author a single `ColorValue` in the Gradient Picker (no separate light/dark tabs). When `outputFormat: "light-dark"`, `color-engine` deterministically derives both the light and dark variants from that `ColorValue` using each setting's per-theme `lightnessRange` and `minContrastAgainst` bounds.
   - **Single pref key with lenient parser:** Each color setting persists as canonical `ColorValue` JSON in its single `uc.kasumi.<id>` string pref. `PrefsStore` also accepts raw CSS color strings (`#rrggbb`, `rgba(...)`, `linear-gradient(...)`) if edited manually via `about:config` or Sine's fallback `preferences.json`, normalizing them through `color-engine`. `emit-manifests.ts` emits Sine `preferences.json` string controls without relying on Sine CSS auto-binding — `css-sync.ts` owns all `--kasumi-*` CSSOM injection.
3. **Per-window Zen accent harmony (`harmony: "zen-accent"`)** *(design call)*:
   - Because different Zen browser windows can sit on different workspaces simultaneously (each with its own `--zen-primary-color`) and pure CSS relative colors cannot enforce WCAG contrast floors, `harmony: "zen-accent"` is computed **per window in JS**: `css-sync.ts` reads each browser window's resolved `--zen-primary-color`, subscribes to Zen workspace-switch changes (`ZenWorkspaces` / root style/attribute changes), and runs full OKLCH gamut + WCAG contrast clamping before writing `--kasumi-*`.
   - The floating `Zen:Settings` window (which has no workspace of its own) mirrors the last-active browser window's resolved `--zen-primary-color`.
4. **Per-setting deterministic `ColorConstraint`:**
   - `allowedModes`: e.g. `["solid"]` (1-dot lock for borders/text) or `["solid", "gradient"]` (multi-stop unlocked for glass tints/surfaces)
   - `maxStops`: `1 | 2 | 3`
   - `lightnessRange`: `[minL, maxL]` (or `{ light: [minL, maxL], dark: [minL, maxL] }` when emitting `light-dark()`)
   - `chromaRange`: `[minC, maxC]` (prevents neon/muddy blowouts on translucent glass)
   - `alphaRange`: `[minA, maxA]`
   - `minContrastAgainst`: optional reference surface + WCAG ratio floor (`3.0` UI / `4.5` text) — deterministically nudges OKLCH `l` toward higher contrast while preserving hue `h`
   - `outputFormat`: `"hex" | "rgba" | "linear-gradient" | "light-dark"`
5. **Zero external calls:** Pure synchronous TypeScript functions (`<0.1ms` per drag frame) with gamut-mapped OKLCH → OKLab → linear sRGB → sRGB conversion.
6. **Picker UX (`src/modules/gradient-picker/`):**
   - Visual style mirrors Zen's native workspace gradient picker: frosted circular/rounded 2D color field with draggable glowing dot handles, `+`/`-` dot buttons (hidden when `allowedModes` locks 1-dot), angle dial (hidden in solid mode), lightness/opacity pill sliders, `"Follow Zen Accent"` toggle, hex input field (validates & clamps on blur/Enter), and preset swatches.
   - Keyboard accessible: arrow keys nudge active dot (`Shift+Arrow` for fine 1% steps), `Esc` reverts or closes cleanly.

### 7.3 60–120fps Live Update Pipeline (`src/core/css-sync.ts`)

```text
User drags slider / color dot in Zen Settings window
        │
        ├─ pointermove (every frame, 60–120Hz)
        │     └─ requestAnimationFrame coalesce (1 flush per display frame)
        │           └─ iterate Services.wm.getEnumerator("navigator:browser")
        │              + Zen:Settings window (mirroring last-active browser accent)
        │              ├─ color-engine.clampAndFormat(value, constraint, windowZenAccent) [<0.1ms, pure]
        │              ├─ doc.documentElement.style.setProperty("--kasumi-...", formatted)
        │              └─ doc.documentElement.setAttribute("kasumi-...", ...) [if changed]
        │           (ZERO Services.prefs disk writes during active drag!)
        │
        └─ pointerup / change / debounced 150ms idle
              └─ PrefsStore.set(prefKey, serializedCanonicalValue)
                    └─ single Services.prefs write → persisted across restarts
```

**Why this guarantees zero jank:**
- During active dragging, only CSSOM custom properties mutate inside a single `rAF` tick per window — no pref-file flushing, no `ZenMods` stylesheet rebuilds, no DOM tree reflows.
- External pref changes (e.g., via `about:config` or Sine's fallback UI) still notify `Services.prefs.addObserver("uc.kasumi.", ...)` and flow back through `css-sync` to update all open windows and any open Settings Studio controls.
- Preset switching applies all changed `--kasumi-*` vars in one `rAF` batch (with a subtle 180ms glass transition) and commits prefs in one pass.

### 7.4 1-Layer Settings Bridge & Unified Mods Manager (`src/modules/settings-bridge/`)

```text
Zen Browser starts (browser.xhtml loads index.uc.js)
        │
        ├─ Register singleton Services.ww observer ("domwindowopened")
        ├─ Check already-open windows via Services.wm.getEnumerator("Zen:Settings")
        │
        ▼ (When zen-settings-window.xhtml finishes DOMContentLoaded + gZenSettingsWindow ready)
Verify required DOM anchors:
  #zen-settings-categories, #zen-settings-panes, #zen-settings-title, gZenSettingsWindow.showPane
        │
        ├── [Anchors present] ──► Mount 1-Layer Bridge:
        │     1. Wrap gZenSettingsWindow.showPane() safely for kasumi-owned pane IDs
        │     2. Inject top-level category button: "Kasumi" (data-pane="kasumi")
        │     3. Inject top-level category button: "Mods"   (data-pane="kasumi-mods")
        │     4. Inject corresponding <section> panes using Zen's .zen-settings-group/.zen-settings-row DOM
        │        (auto-indexed by ZenSettingsFilter for Cmd+F search)
        │     5. Intercept #zen-settings-links [data-action="open-mods"] in capture phase
        │        → routes to showPane("kasumi-mods") instead of closing window & opening about:preferences
        │     6. Cleanup all observers/listeners on window "unload"
        │
        └── [Anchors missing / Zen beta DOM changed] ──► Graceful Fallback:
              - Log single structured warning ("[kasumi] Settings window anchors changed; falling back to Sine preferences")
              - Zero thrown errors; core chrome styling, Spotlight, and Sine's generated preferences.json remain 100% functional
              - Expose a "Kasumi: Open Legacy Preferences" command in Spotlight
```

**Top-level Pane 1 — `Kasumi` (Settings Studio):**
- **Preset Ribbon** at top: one-click Nebula presets + `Export / Import JSON` + `Reset to Defaults` (with confirmation).
- **Schema-generated sections** rendered with Zen's native card/row anatomy: pill toggles (`moz-toggle`), live 60–120fps pill sliders with numeric readout, segmented pill selectors for enums, and inline color swatch pills opening the anchored Zen-style Gradient Picker popover.
- **Per-row reset** button appears when a setting differs from the active preset/default.

**Top-level Pane 2 — `Mods` (Unified Mods Manager):**
- **Header strip:** Search/filter box (synced cleanly with window filter), source filter pills (`All` · `Sine` · `Zen`), `Check Updates` button, and subtle `Open Marketplace (about:preferences)` escape hatch for discovering/installing new mods.
- **Unified Mod Cards** (driven by `core/mod-registry.ts`):
  - Each row shows: mod name, version, author, source badge (`Sine` or `Zen`), live toggle switch (`moz-toggle`), inline **Configure** disclosure/sub-panel, update badge (when newer version available), and remove button (with `gZenSettingsWindow.confirm(...)`).
  - **Sine adapter (`sine-adapter.ts`)** *(offline boundary — design call)*: Calls Sine's exported runtime API (`chrome://userscripts/content/sine.sys.mjs` / `SineAPI`) when present for listing, toggling, updating, and removing Sine mods. When an operation (such as update download or mod uninstall) is not exposed by Sine's runtime module, `kasumi` **never** implements its own network downloader or recursive folder deleter — it stays strictly offline/SRP-clean, reads `<profile>/chrome/sine-mods/mods.json` + per-mod `preferences.json` via `IOUtils` (rendering `checkbox`, `string`, `dropdown`, `separator`, and `conditions` inline in 1 layer), flags Sine JS toggles as restart-required, and routes unsupported Sine update/uninstall actions to the `about:preferences` escape hatch. If a Sine mod has `kasumi`'s own ID, clicking Configure jumps straight to the `Kasumi` Studio pane.
  - **Zen Mods adapter (`zen-mods-adapter.ts`):** Calls `gZenMods.getMods()`, `enableMod()`, `disableMod()`, `getModPreferences()`, `checkForModsUpdates()`, `updateMods()`, and `removeMod()` via the top browser window's `gZenMods` instance (guarded for null if no browser window is open).
  - **Restart banner & self-disable lifecycle** *(design call)*: Shown inline inside the Mods pane whenever a toggled Sine JS mod flags `restart: true` **or** when `kasumi` itself is disabled/removed (treating self-disable/uninstall as restart-required so the active Settings window never partially unloads mid-session; all per-window observers/listeners still clean up deterministically on window `unload`).

### 7.5 Spotlight `Cmd+T` & `Cmd+L` Launcher (`src/modules/spotlight/`)

Built by **augmenting Zen `1.25`'s native `gURLBar`** rather than reimplementing Firefox's omnibox:

| Layer | Responsibility |
|---|---|
| **Trigger & Lifecycle (`spotlight-shell.ts`)** | Listens to `gURLBar` open/close transitions for **both** `Cmd+T` (`#urlbar[zen-newtab]`, opening in a new tab) and `Cmd+L` (`#urlbar[breakout-extend]`, editing the current tab URL). `ZenUrlbarController` stays authoritative for `Cmd+T` and new-tab replacement, preserving `Esc`, blur, and tab-restoration semantics. Adds `[kasumi-spotlight="open"]` on `:root`, mounts a lightweight translucent dimmed backdrop + subtle footer keyboard-hint bar (`↵ Open · ⇥ Cycle · > Commands · ⌘, Kasumi`), and is cleanly toggleable off via `uc.kasumi.spotlight.enabled`. **Zen pref boundary:** `kasumi` never silently mutates `zen.urlbar.replace-newtab`; if it is `false`, `Kasumi` Studio → Spotlight displays a 1-click *"Enable Zen Floating New Tab"* action banner. |
| **Visual Language (`styles/surfaces/urlbar.css`)** | Transforms both `#urlbar[zen-newtab]` (`Cmd+T`) and `#urlbar[breakout-extend]` (`Cmd+L`) into the same centered macOS Spotlight glass modal: wide pill search header (`56px` height, oversized crisp typography, magnifying-glass / active-mode pill badge), elevated multi-layer translucent backdrop blur, specular inner border, pill-highlighted result rows with clean favicons/type pills (Open Tab / Bookmark / Search / Action), and spring open/close scale-fade animation. |
| **Custom `UrlbarProvider` (`kasumi-provider.ts`)** | Registered once via `ProvidersManager.getInstanceForSap("urlbar")` (`moz-src:///browser/components/urlbar/UrlbarProvidersManager.sys.mjs`). Active in **both** `Cmd+T` and `Cmd+L` on `>` prefix (command mode) or fuzzy-matched high-intent queries (`kasumi`, `mods`, `preset`, `workspace`), exposing instant 1-keystroke actions:<br>• Open `Kasumi` Settings Studio (`ZenSettings.open("kasumi")`)<br>• Open Unified `Mods` Manager (`ZenSettings.open("kasumi-mods")`)<br>• Switch Nebula Preset<br>• Toggle Glass / Compact Pills / Spotlight<br>• Jump to any Zen Workspace |

### 7.6 Deep Nebula Chrome Coverage Map (`src/styles/`)

All styles are strictly layered (`tokens.css` → `motion.css` → `primitives.css` → `surfaces/*.css`) so no surface hardcodes raw colors, radii, or timings.

**Glass translucency invariant (Adaptive):** Nebula glass harmonizes cleanly over **both** Zen's in-window workspace gradients (`--zen-main-browser-background`) and Zen's native OS-level vibrancy/Mica backdrop whenever the user has Zen transparency enabled — reading Zen's existing backdrop/transparency state without ever forcing OS transparency on or mutating Zen's acrylic prefs.

**Context menu boundary:** `kasumi` does **not** touch `widget.macos.native-context-menus` or add OS-specific pref-toggling machinery. macOS keeps its native AppKit right-click `NSMenu` untouched; `surfaces/popups.css` uniformly styles every XUL panel, popover, toolbar menu, and any XUL `menupopup` that Gecko renders.

| Surface File | Scope & Nebula Treatment |
|---|---|
| `tokens.css` | All `--kasumi-*` tokens (glass opacity layers, backdrop blur radii, specular border opacity, pill radii `sm/md/lg/full`, surface elevation shadows, accent/gradient outputs) with automatic derivation from `--zen-primary-color` & `--zen-main-browser-background` across light, dark, and Zen transparent/vibrant backdrops. |
| `motion.css` | Expressive Nebula spring/deceleration curves (`--kasumi-ease-spring`, `--kasumi-ease-smooth`, `--kasumi-dur-fast/med/slow`) with full `@media (prefers-reduced-motion: reduce)` collapse to instant opacity fades. |
| `primitives.css` | Shared pill geometry, glass material mixins (layered surface + subtle inner top highlight + backdrop blur), and crisp keyboard focus rings. |
| `surfaces/sidebar.css` | Vertical sidebar glass tray, compact-mode floating drawer with smooth reveal/retract, workspace switcher pill bar & active indicator, bottom utility strip. |
| `surfaces/tabs.css` | Full-pill normal tabs, floating pill hover/active states, Essentials frosted icon tiles with glow active state, pinned tabs, Zen Folders (pill headers, nested indentation rails, smooth expand/collapse), audio/mute/unload pill badges. |
| `surfaces/toolbar.css` | Unified pill toolbar buttons, pinned extensions tray, cross-platform window controls spacing (macOS traffic lights, Windows/Linux caption buttons via standard Gecko platform media queries). |
| `surfaces/urlbar.css` | Compact sidebar URL pill, and the unified centered macOS Spotlight floating glass overlay (`Cmd+T` & `Cmd+L`) & grouped result rows. |
| `surfaces/popups.css` | All XUL panels, app hamburger menu, unified extensions panel, bookmark/downloads/site-data panels, tooltips, Zen toasts, and any XUL `menupopup` Gecko renders — unified glass & pill hover states (leaving macOS native `NSMenu` untouched). |
| `surfaces/split-view.css` | Split-view container gaps, rounded inner webview corners harmonized with Zen's separation token, subtle glass drag handle, active-pane specular ring, and Glance modal glass frame. |
| `surfaces/settings-window.css` | `@-moz-document url("chrome://browser/content/zen-components/windows/zen-settings-window.xhtml")` — brings Zen's entire standalone Settings window (sidebar, search pill, cards, rows, toggles) + `Kasumi` Studio + Unified `Mods` Manager + Zen-style Gradient Picker into the exact same Nebula glass/pill visual system. |

---

## 8. Build, Packaging & Dev Workflow (`src/build/`)

| Command (`kasumi/package.json`) | Action |
|---|---|
| `npm run typecheck` | `tsc --noEmit` (strict TS across `src/` and `tests/`) |
| `npm test` | `node --test` executing hermetic unit tests (`color-engine`, `prefs-store`, `css-sync`, `mod-registry`, `emit-manifests`) — never touches `$HOME`, Zen profiles, or network |
| `npm run build` | Runs `src/build/build.ts`: bundles `index.uc.js` (esbuild), bundles `chrome.css` & `content.css` (esbuild CSS bundler), generates `theme.json` & `preferences.json` from `src/schema/` into `kasumi/dist/` |
| `npm run sync` | Runs `src/build/dev-sync.ts`: copies `kasumi/dist/` into the local Zen profile's `chrome/sine-mods/kasumi/` and ensures a dev entry in `mods.json` (supports `--profile <path>`, `ZEN_PROFILE` env var, `--dry-run` / `-n` per `conventions.md`, and prints restart/reload hint). Never writes to `$HOME` during `npm test` or `npm run build`. |
| `npm run watch` | Rebuilds `dist/` on source changes and triggers `dev-sync` for fast visual iteration |

**Cross-platform readiness:**
- CSS platform differences use standard Gecko media/selector queries (`@media (-moz-platform: macos)`, `windows`, `linux`) — never hardcoded macOS-only pixel offsets on shared rules.
- `dev-sync.ts` resolves default Zen profile directories per `process.platform` (`darwin`, `linux`, `win32`) while honoring explicit `--profile` / `ZEN_PROFILE`.
- Keyboard hint labels in Spotlight adapt automatically (`⌘` on macOS, `Ctrl` on Windows/Linux via `AppConstants.platform`).

---

## 9. Testing & Verification Strategy

1. **Hermetic Unit Tests (CI & local `npm test`):**
   - `color-engine.test.ts`: sRGB ↔ OKLab ↔ OKLCH round-trip precision, gamut clipping, mode lock enforcement (`solid` rejects >1 stop), lightness/chroma/alpha clamping, WCAG contrast nudging (preserves hue, guarantees ratio floor), deterministic output snapshots for `hex`, `rgba()`, `linear-gradient()`, and `light-dark()`.
   - `prefs-store.test.ts`: In-memory mock `PrefBackend`, schema default fallback, out-of-range pref sanitization, preset application diffing, JSON import/export validation (rejects malformed/unknown keys safely).
   - `css-sync.test.ts`: Verifies `rAF` coalescing (100 rapid drag events → 1 DOM write per frame), multi-window propagation, per-window `harmony: "zen-accent"` derivation + `Zen:Settings` accent mirroring, and deferred pref commit.
   - `mod-registry.test.ts`: Merging Sine + Zen Mod records, source filtering, text search, duplicate/self-detection (`kasumi` redirects Configure to Studio pane).
   - `emit-manifests.test.ts`: Validates generated `theme.json` and `preferences.json` against Sine's required structure and verifies every schema setting appears in `preferences.json`.
2. **Live Zen `1.25.1b` Manual Verification Matrix (during implementation):**
   - Visual pass across macOS light & dark themes, multiple Zen workspace gradients, Zen transparency on/off (adaptive glass), Compact Mode on/off, Split View, Glance, Essentials, Folders, Pinned Extensions, and XUL panels/popups.
   - 60–120fps drag check: open Zen Settings floating over a browser window, drag glass blur/opacity sliders and Gradient Picker dots, confirm smooth live updates in the background window with zero console errors.
   - Spotlight `Cmd+T` & `Cmd+L` pass: URL navigation, editing current tab URL (`Cmd+L`), search suggestions, switch-to-tab, `>` Kasumi commands in both modes, `Esc` restoration, `zen.urlbar.replace-newtab = false` hint banner, and `uc.kasumi.spotlight.enabled = false` clean fallback.
   - Unified Mods Manager pass: search via `Cmd+F`, toggle a Sine mod, toggle a native Zen Mod, open inline preferences, confirm `[data-action="open-mods"]` routes in-window without opening `about:preferences`.
   - Fallback pass: simulate missing Settings window anchor IDs and verify zero uncaught errors + clean Sine `preferences.json` fallback.

---

## 10. Open Decisions Left to the Builder

The following implementation details are intentionally left to the builder during planning and execution:

1. **Exact initial catalog of `SettingDef` entries and 3–4 curated Nebula presets** (so long as every v1 surface — glass, blur, pill radii, motion, sidebar/tabs/urlbar/popups, Spotlight, and color/gradient accents — has clean schema coverage and zero restart-required visual knobs).
2. **Exact CSS specificity & Zen `1.25.1b` selector details** inside each `src/styles/surfaces/*.css` file (derived directly from `omni.ja` stylesheets during implementation).
3. **Exact Sine internal module API inspection at runtime** inside `sine-adapter.ts` (gracefully probing `ChromeUtils.importESModule("chrome://userscripts/content/sine.sys.mjs")` exports first and falling back cleanly to `IOUtils` on `<profile>/chrome/sine-mods/mods.json`).
4. **Custom SVG icon set** for the `Kasumi` and `Mods` sidebar categories and Spotlight badges (clean-room minimal line icons matching Zen's `16px` stroke style, bundled as inline `chrome:`-safe SVG DOM elements via `createElementNS` to satisfy `zen-settings-window.xhtml` CSP).
5. **CI workflow addition** (`.github/workflows/kasumi.yml` running `npm ci`, `npm run typecheck`, `npm test`, and `npm run build` once the `kasumi/` directory is scaffolded).
