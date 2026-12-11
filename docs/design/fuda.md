# fuda: spatial window slots, framing and macOS visual chrome

Status: **v1 shipped · v2 design approved** · Updated: 2026-12-11

Implementation plan: [fuda-plan.md](fuda-plan.md). Follows [../CONVENTIONS.md](../CONVENTIONS.md).

## Intent and companion boundary

macOS window management, Stage Manager's 120Hz GPU animations, and Spaces are solid foundations and stay — the machine should feel alive. What is missing is AeroSpace-caliber spatial organization and direct random access (`⌥1..9` and a calm Mission Control–inspired Spatial Overview) **on top of** Stage Manager's native animations, windows that land centered at intentional proportions inside a wallpaper margin, layered multi-app Slots that move together as one card, immediate keyboard focus after switching Spaces, and ultra-minimal macOS-wide chrome (`⌥`-click inline menu bar hiding, left-click persistent media carousel for Zen Essential tabs, reversible Dock/desktop calm) under one native Swift/AppKit app with **one Accessibility permission**.

YZKR follows a strict **three-pillar boundary**:

| Surface | Owns | Lives Here |
|---|---|---|
| **Desktop Canvas (`fuda`)** | Spatial Slots & deck, wallpaper margins & layout modes, Space-switch focus handoff & named rooms, Spatial Overview & Deck Pill, Focus Curtain backdrop, `⌥`-click inline menu bar hiding, left-click persistent YT / YT Music carousel, reversible Dock/desktop suppression, Quiet Hot Corners, monitor-aware profiles | `fuda/` (Swift/AppKit, Accessibility-only, **zero Control Center bloat, zero tiling**) |
| **Control Terminal (`terminal/` + Rust CLIs)** | **The actual control center of the Mac** — scriptable, fast, Rust-native | `kaika` (packages), `miru` (apps/processes/services/telemetry), `kura` (memory), `np` (secrets), `yazi` (files), `yzkr-header` (including Google Drive status), terminal file-tree drawer, and future macOS system-control CLIs (audio, brightness, Wi-Fi/BT, VPN, keep-awake, display scale — tracked in [../TOMAKE.md](../TOMAKE.md)) |
| **Internet Gateway (`Zen` + `kasumi`)** | Viewing, searching & media playback | `kasumi` (Nebula glass skin, `Cmd+T` launcher, 1-layer Settings Studio, plus lightweight media feed for Essential YT & YT Music tabs) |

## Goals

### v1 — Core deck and layout *(shipped)*
- Immediate 2-card swap on `⌘Tab` / `⇧⌘Tab` with Apple's native `⌘Tab` MRU suppressed cleanly at the WindowServer level (`CGSSetSymbolicHotKeyEnabled`, auto-restored on Pause / Panic / Quit).
- Continuous forward/backward deck flipping via `⌥Tab` / `⇧⌥Tab` (Carbon `RegisterEventHotKey`) and three-finger trackpad swipe down/up, with Stage Manager's native animations and left-edge strip suppression.
- Wallpaper margins (`58 / 68 pt` scaled `0–200%`), `wide` / `compact` / `leave` placement, minimal 50/50 halves inside the margin, native AppKit Preferences window, persistent `fuda signing` codesign, installed to `~/Applications/fuda.app`.

### v2 — Spatial Slots, Overview, Layout Modes & Calm Chrome *(proposed)*
- **Spatial Slots (`1..9`) & Layered Multi-App Slots on Stage Manager:** keep Stage Manager ON for Apple's 120Hz GPU animations; organize the desktop into numbered Slots (`1..9`) where a Slot holds either one framed window **or** multiple apps layered together in one Stage Manager stage (animating in/out together as one unit).
- **Direct Random Access (`⌥1..9`) + Spatial Overview ("touch of Mission Control"):** jump straight to any Slot `1..9` without flipping sequentially or switching macOS Spaces, plus a 120Hz CoreAnimation frosted-glass Slot Map showing your Named Space and Slots `1..9` with layered app badges (click or hit `1–9` to jump, drag/reorder Slots).
- **Proactive Space-Switch Focus Handoff & Named Spaces:** keep macOS's native Space slide animation untouched while eliminating post-arrival input lag, remembering per-Space Slot order, and giving Spaces quiet room names (`1 · Main`, `2 · Agents`).
- **Expanded Layout Modes & Cross-Display Toss:** `wide`, `compact`, `smallWide`, `tall`, `narrow`, and `leave` inside the wallpaper margin (keeping v1's minimal 50/50 halves — **no multi-ratio tiling**), plus cross-display toss (`⌃⌥⌘←/→`) re-framing into the destination monitor's profile.
- **Atmosphere — Quiet Deck Pill & Focus Curtain:** optional transient deck-order pill on fast switches, and a one-toggle translucent dim/soft-blur curtain behind *only* the active Slot for deep focus without entering native fullscreen.
- **Lean 3-Click Menu Bar Icon (100% Accessibility-only — zero Screen Recording, zero Control Center bloat):**
  - **Left-click:** **Persistent Multi-Media Carousel** — always available with no timeout, anchored to your **2 Zen Essential tabs (YouTube + YouTube Music)** plus any active native player (Apple Music / Spotify); **two-finger horizontal scroll/swipe** switches cards; automatically reloads/wakes an unloaded Zen Essential tab when you press Play or interact.
  - **`⌥` + Click:** **Inline Menu Bar Expansion** — expands collapsed menu bar icons inline to the left of `fuda` (native downward dropdowns, stays expanded while you interact, `⌥`-click again collapses; `fuda` is the right-most anchor so it can never hide itself).
  - **Right-click:** strictly **`fuda` itself** — active Space room label, Focus Curtain toggle, Dock & Desktop suppression toggles, Monitor Profile selector, `Preferences…`, `Pause fuda`, `Quit fuda`.
- **Reversible Dock & Desktop Suppression, Quiet Hot Corners & Monitor-Aware Profiles:** saved-default rollback, dwell-gated corner actions reusing `fuda`'s existing mouse tap, and per-display layout/chrome profiles.

## Non-goals

- **Tiling** — no auto-tiling, no multi-ratio splits (`65/35`, thirds, top/bottom), no tiling trees. Only v1's simple 50/50 halves remain alongside centered shape modes.
- Replacing macOS Stage Manager's native 120Hz animations, macOS Spaces, or Mission Control's slide animations.
- System Control Center replacement (audio, brightness, Wi-Fi, Bluetooth, VPN, Keep-Awake, display scale, Drive sync) — those belong to the **Control Terminal** as Rust CLIs ([../TOMAKE.md](../TOMAKE.md)).
- Universal third-party app sidebars or terminal-specific headers/sidebars (terminal header, Drive status line, and terminal file-tree drawer belong to `terminal/`).
- Quick-summon / scratchpad hotkeys, fuzzy menu bar icon search, noisy active-window borders, or opaque mask overlays over Apple's Control Center icon.
- Spotlight / filesystem search / command-palette launchers (Vicinae / Asyar / Cling tracked in [../TOMAKE.md](../TOMAKE.md)).
- Process supervision or app restarting (owned by [`miru`](miru.md)).

## Anti-goals

- Anything requiring System Integrity Protection (SIP) off or Screen Recording permission.
- Turning `fuda` into a bloated Control Center clone or tiling manager.
- Laggy pointer movement, choppy AX window animations, skipped/stuck switches, or leftover keystroke `CGEventTap` overhead.
- Irreversible macOS defaults or WindowServer hotkey mutations:
  - **Runtime hooks** (`⌘Tab` suppression, event taps, menu bar hiding, Focus Curtain) **always** restore on disable, pause, panic reset, Accessibility loss, or quit.
  - **Defaults-based chrome** (Dock & Desktop icons) persists across normal quit/relaunch (so rebuilds never `killall Finder` and close open Finder windows) and **always** restores cleanly on toggle off, panic chord (`⌃⌥⌘⌫`), "Restore macOS defaults", or `--restore-defaults` / uninstall.
- Logging sensitive window titles.

## Approaches

| Approach | Summary | Trade-Offs | Verdict |
|---|---|---|---|
| **A. Spatial Slots on Stage Manager Inside `fuda` (Pure Swift/AppKit, `swiftc` CLI build)** | Keep Stage Manager ON for Apple's 120Hz GPU window animations, and build numbered **Spatial Slots (`1..9`)**, Stage-group detection + programmatic layering spike, 120Hz CoreAnimation **Spatial Overview**, expanded layout modes, **Focus Curtain**, lean 3-click menu bar (`⌥`-click inline hiding + left-click persistent YT/YT Music carousel + right-click `fuda` controls), Dock/desktop suppression, Quiet Hot Corners, and Monitor Profiles as isolated Swift/AppKit modules in one signed `~/Applications/fuda.app` binary (zero Xcode, zero third-party deps, **Accessibility-only**). | Programmatic "Add window to Stage Manager group" has no public Apple API, so v2.1 includes a clean spike for macOS 27 Shift-click/Dock/AX grouping while guaranteeing rock-solid detection and management of native Stage groups regardless. | **Chosen** |
| **B. AeroSpace-Style Virtual Workspaces (Stage Manager OFF)** | Hide inactive windows via `NSRunningApplication.hide()` / screen-corner tucking for `<10 ms` switches and unconditional multi-app layering. | Loses Apple's 120Hz GPU Stage Manager animations, which are core to the live desktop feel; rejected in favor of Approach A. | Rejected |
| **C. Rewrite `fuda` in Rust (`objc2` / FFI)** | Unify `fuda` with YZKR's Rust CLI stack. | 99% of `fuda` is Apple AppKit/AX/WindowServer/Carbon IPC — Rust buys 0% speed while adding 50+ `unsafe` FFI crates and brittle AppKit subclassing. Per [../CONVENTIONS.md](../CONVENTIONS.md), Rust owns CLIs/daemons and Swift owns native macOS UI/AX apps. | Rejected |

---

## Behaviour

### 1. Spatial Slots, Deck & Shortcuts *(v1 base + v2.1 Slots & Overview)*

| Action | Default | Engine | Result |
|---|---|---|---|
| Swap last two Slots (replaces Apple `⌘Tab`) | `⌘Tab` / `⇧⌘Tab` | WindowServer `CGSSetSymbolicHotKeyEnabled(1/2, false)` + Carbon `RegisterEventHotKey` | Immediate 2-Slot bounce (`A ↔ B`, even while holding `⌘`) |
| Flip forward / backward through Slots | `⌥Tab` / `⇧⌥Tab`, or 3-finger swipe down / up | Carbon `RegisterEventHotKey` / `MultitouchSupport` | Continuous Slot carousel (`B C D A` / `D A B C`) |
| Direct Slot jump (random access) | `⌥1` … `⌥9` *(configurable)* | Carbon `RegisterEventHotKey` | Jumps straight to Slot `1..9` on the active desktop with Stage Manager's native animation |
| Spatial Overview ("touch of Mission Control") | Configurable hotkey / Quiet Hot Corner | Carbon `RegisterEventHotKey` + 120Hz `NSPanel` | Opens frosted-glass Slot Map for click or `1–9` jump, Slot reordering, and layering |
| Layer window into current Slot *(v2.1 spike)* | Configurable hotkey / Spatial Overview action | Spiked macOS 27 Stage Manager trigger | Pulls target window into the active Stage Manager stage so both animate together as one Slot |
| Minimal 50/50 halves (inside margin, 12 pt gap) | `⌃⌥←` / `⌃⌥→` | Carbon `RegisterEventHotKey` | Simple left / right half inside `marginArea` (no multi-ratio tiling) |
| Back to app's shape, centered | `⌃⌥ Return` | Carbon `RegisterEventHotKey` | Applies app's configured mode |
| Cycle layout shape | `⌃⌥ S` | Carbon `RegisterEventHotKey` | Cycles through enabled modes (`wide` / `compact` / `smallWide` / `tall` / `narrow`) |
| Cross-display window toss | `⌃⌥⌘←` / `⌃⌥⌘→` | Carbon `RegisterEventHotKey` | Moves focused window to previous/next monitor and re-frames into that monitor's Profile |
| Toggle Focus Curtain | Configurable hotkey / Right-click menu | Carbon `RegisterEventHotKey` | Toggles translucent dim/blur backdrop behind active Slot |
| Panic / emergency reset | `⌃⌥⌘ ⌫` | Carbon `RegisterEventHotKey` | Immediately pauses `fuda`, restores native `⌘Tab`, unhides menu bar icons, drops Focus Curtain, restores Dock & desktop defaults |

- **Slot identity & layering:** Each Slot owns 1 or more `CGWindowID`s sharing a Stage Manager stage. `fuda` automatically detects whenever multiple standard windows are on-screen together (`optionOnScreenOnly`) and groups them into a single **Layered Slot** so flipping (`⌘Tab`, `⌥Tab`, 3-finger swipe) and jumping (`⌥1..9`) treat the whole layered Stage as one unit.
- **Programmatic layering spike (v2.1):** Because Apple provides no public `StageManager.addGroup()` API, v2.1 starts with a focused spike testing the cleanest SIP-on grouping trigger on macOS 27 (Shift-click Dock icon / Stage strip / AX action). If reliable, `fuda` exposes a 1-key "Layer into Current Slot" action; if brittle, `fuda` still detects, displays, and switches every manually Shift-clicked Stage group seamlessly.
- All global shortcuts use Carbon `RegisterEventHotKey` (zero keystroke `CGEventTap`). The only `CGEventTap` is the lightweight mouse tap (left-edge strip block + optional v2 bottom-edge Dock block + dwell-gated Quiet Hot Corners + drag detection).

### 2. Wallpaper Margins & Expanded Layout Modes *(v1 base + v2.1 expansion)*

The **margin area** is the visible screen below the menu bar minus the scaled base margins (`58 pt` left/right, `68 pt` top/bottom at `100%`, slider `0–200%`), with a safe minimum floor of `400 × 300 pt` (clamped to display `visible` on tiny displays).

All layout modes size inside `marginArea`, center horizontally and vertically in whole points, and respect any app's minimum/maximum window size by centering the accepted size inside `marginArea`:

| Mode | Geometry Rule (inside `marginArea`) | Approx. at 100% on `1710 × 1112` | Typical Apps |
|---|---|---|---|
| **`wide`** | Full margin height, ratio `1594 / 938` (capped at `area.width`) | `1594 × 938` | Zen, IDEs, default for unlisted apps |
| **`compact`** | Full margin height, `4:3` landscape | `1251 × 938` | Ghostty, Terminal, System Settings |
| **`smallWide`** | `0.75 ×` scaled `wide` width and height, centered with extra wallpaper margin | `1196 × 704` | Finder, Mail, Notes |
| **`tall`** | Full margin height, slim vertical column (`~32%` of `area.width`, floor `400 pt`) | `~510 × 938` | Chat, vertical reference, inspectors |
| **`narrow`** | Full margin width, short horizontal band (`~42%` of `area.height`, floor `300 pt`) | `1594 × ~394` | Wide horizontal strips, logs, compact tools |
| **`leave`** | Untouched | App's own size | Dialogs, Settings/Preferences windows, custom apps |

- `smallWide`, `tall`, and `narrow` proportions are stored cleanly in `Settings` so they stay tunable without hardcoded pixels.
- **No multi-ratio tiling:** only v1's simple 50/50 left/right halves (`⌃⌥←` / `⌃⌥→`) exist outside centered shape modes.

### 3. Proactive Space-Switch Focus, Named Spaces, Spatial Overview, Deck Pill & Focus Curtain *(v2.1)*

- **Proactive Space-switch focus handoff:** macOS's native Space slide animation stays untouched. On `NSWorkspace.activeSpaceDidChangeNotification`, `fuda` immediately promotes the destination Space's remembered front Slot (`kAXFrontmostAttribute = true`, `app.activate()`, `kAXRaiseAction`), eliminating the ~0.5–1 s dead-input lag after landing. Skipped when paused, locked, fullscreen, or dragging.
- **Named Spaces (Spatial Rooms):** Optional quiet labels per macOS Space (keyed by CGS Space ID / index, e.g. `1 · Main`, `2 · Agents`). Remember per-Space Slot order across switches, show the active room name in the right-click menu and Spatial Overview, and optionally flash a brief frosted-glass arrival pill on Space switch.
- **Spatial Overview ("touch of Mission Control"):** 120Hz CoreAnimation frosted-glass overlay (`NSPanel`) displaying the current Space's room name and numbered Slot cards `1..9` (showing app icons & layered stacks inside each Slot). Press `1–9` or click any Slot to jump straight to it with Stage Manager's animation; drag cards to reorder Slot indices; `Esc` or outside click dismisses cleanly.
- **Quiet Deck Pill (opt-in):** Subtle, click-through frosted-glass pill (`NSPanel`, `ignoresMouseEvents = true`) that fades in briefly during fast `⌘Tab` / `⌥Tab` / swipe switches showing the Slot order (`1 Zen · 2 Ghostty · 3 Antigravity`), keeping spatial orientation effortless with Stage Manager's side strip hidden.
- **Backdrop / Focus Curtain (opt-in toggle):** Full-display click-through translucent dim/soft-blur window (`NSPanel`, `ignoresMouseEvents = true`) ordered **directly behind the active Slot's windows**, turning any layout mode into a calm focus canvas without entering native fullscreen. Hides automatically in native fullscreen, when paused, or on panic reset.

### 4. Lean 3-Click Menu Bar Icon *(v2.2 — 100% Accessibility-Only)*

Clicking **`fuda`'s own right-side menu bar icon** (`status.autosaveName = "local.yzkr.fuda.status"`) maps cleanly to three calm actions — **zero Screen Recording permission, zero Control Center bloat**:

```
Collapsed:      ...                                       [fuda] [100%] [CC] [10:41]
⌥-Click:        ... [Cling] [Drive] [VPN] [Claude]        [fuda] [100%] [CC] [10:41]
Left-Click:                                                ▼ Persistent Media Carousel (YT ↔ YT Music)
Right-Click:                                               ▼ fuda Menu (Space, Curtain, Dock/Desktop, Profile, Prefs, Pause, Quit)
```

#### A. Left-Click: Persistent Multi-Media Carousel *(no timeout, auto-wake unloaded tabs)*
- **Always ready, zero timeout:** Left-clicking `fuda`'s icon opens a calm frosted-glass `NSPanel` holding your persistent media cards — anchored permanently to your **2 Zen Essential tabs (`YouTube` + `YouTube Music`)** plus any currently playing native macOS player (Apple Music / Spotify). Cards never disappear after an idle timeout.
- **Auto-wake / reload unloaded Zen tabs:** Because Zen Browser unloads sleeping Essential tabs to save memory, clicking Play (or interacting with an unloaded card) tells the Zen media bridge to **reload/wake that Essential tab and resume playback** (showing a calm "Waking…" state until live telemetry arrives).
- **Adaptive per-source card:**
  - **YouTube (`video`):** compact **Mini-Player** card — blurred/dimmed video thumbnail background, video title & channel, prev / play-pause / next, interactive progress bar, and click-to-focus the Zen Essential tab (or open in Zen Glance).
  - **Music (`music` — YT Music, Apple Music, Spotify):** **Music Player** card — blurred/dimmed album artwork background, track title & artist, prev / play-pause / next, interactive progress bar, and click-to-focus/open the player.
- **Multi-player swipe:** **Two-finger horizontal scroll/swipe** over the player card smoothly switches between simultaneous players (`YouTube` ↔ `YouTube Music` ↔ native apps) with quiet page dots.
- **`MediaBridge` contract:** Reads an atomic state file (`~/.local/state/fuda/media.json`, per [../CONVENTIONS.md](../CONVENTIONS.md)) and sends commands (play/pause/next/prev/seek/focus/wake) to a tiny standalone Zen `.uc.js` media-reporter script (later adoptable by [`kasumi`](kasumi.md)) tracking Zen's Essential YouTube & YouTube Music tabs even while unloaded, merged with lightweight AppleScript/ScriptingBridge adapters for Apple Music / Spotify.

#### B. `⌥` + Click: Inline Menu Bar Expansion *(replaces Hidden Bar)*
- `fuda` owns a spacer `NSStatusItem` immediately to the left of `fuda`'s icon. Normally collapsed (hiding third-party menu bar icons positioned to its left); **`⌥`-clicking `fuda`** shrinks the spacer so collapsed icons expand cleanly inline on the top macOS menu bar.
- `fuda` is always anchored to the **right** of its own spacer, so `fuda` can never hide itself. Clicking any expanded icon opens its real app dropdown **100% natively straight downward** with zero overlap, staying open while you interact until you `⌥`-click `fuda` again (or optional idle auto-collapse).
- Apple's pinned **Control Center** icon stays untouched (no opaque mask hacks).
- **Per-display rule & resilient health check:** Optional policy to keep icons expanded on wide external displays and collapsed on the notched built-in display; automatic health check restores visibility and disables only hiding if a future macOS update breaks spacer behavior.

#### C. Right-Click: Strictly `fuda` Controls *(Zero Control Center Bloat)*
- Compact frosted-glass menu / `NSMenu` strictly scoped to `fuda`:
  - Status & active Space room (`Deck active · 1 Main` / `Paused` / `Accessibility required`)
  - **Spatial Overview…**
  - **Focus Curtain** toggle
  - **Dock suppression** toggle & **Desktop icons** toggle
  - **Active Monitor Profile** selector
  - `Preferences…` · `Pause / Resume fuda` · `Quit fuda`

### 5. Reversible Dock & Desktop Suppression, Quiet Hot Corners & Monitor-Aware Profiles *(v2.3)*

- **Dock suppression (opt-in):** Snapshots existing `com.apple.dock` `autohide` and `autohide-delay` into `settings.json` (`savedDefaults`) before setting `autohide = true` and `autohide-delay = 1000`, restarts Dock cleanly, and enables bottom-edge pointer suppression in `Input`'s mouse tap (with multi-monitor neighbour check matching `clampLeftEdge`).
- **Desktop icon suppression (opt-in):** Snapshots `com.apple.finder CreateDesktop` before setting `false`, and restores identically.
- **Persistence & rollback:** Defaults-based chrome toggles persist across normal `fuda` quit/relaunch (so rebuilds never `killall Finder` and close open Finder windows). Disabling a toggle, triggering the panic chord (`⌃⌥⌘⌫`), clicking "Restore macOS defaults" in Preferences › Chrome, or running `fuda --restore-defaults` / uninstall restores exact saved defaults cleanly.
- **Quiet Hot Corners (opt-in):** Reuses `Input`'s existing mouse tap (zero extra taps) with a configurable dwell timer (default `250 ms`) and corner radius so glancing past a corner never misfires. Each corner binds to: *Off*, *Spatial Overview*, *Toggle Media Carousel*, *Toggle Focus Curtain*, or *Show Deck Pill*.
- **Monitor-aware profiles:** Keyed by display UUID with `built-in` and `external-default` fallbacks, holding margin scale, base margins, layout mode proportions, and optional per-app mode overrides. Each window uses the profile of the display containing its center; global menu-bar visibility follows the primary/active menu-bar display's profile (overridable in the right-click menu). On `didChangeScreenParametersNotification`, `fuda` reshapes only windows passing `isStillShaped`.

### 6. Preferences Window

Pure AppKit tabbed window (`fuda Preferences`):
- **General:** Start at login (`SMAppService.mainApp`), Accessibility status + deep link, read-only system checks (Stage Manager, strip hidden, 3-finger swipe, edge tiling, Rectangle), trackpad status, panic shortcut summary.
- **Shortcuts:** Record/clear/reset for deck, Slot jumps (`⌥1..9`), Spatial Overview, Focus Curtain, window actions, cross-display toss, and panic chord; conflict highlighting.
- **Layout & Profiles:** Monitor profile editor/selector, margin scale (`0–200%`), base margins, gap, layout mode proportions (`smallWide`, `tall`, `narrow`), `⌃⌥S` cycle list, and Focus Curtain dim/blur strength.
- **Apps:** Per-app mode rules (`wide`, `compact`, `smallWide`, `tall`, `narrow`, `leave`), with optional per-profile overrides.
- **Spaces & Slots:** `⌘Tab` replacement toggle, 3-finger swipe toggles, left-edge block & width, Space-switch proactive focus handoff toggle, Quiet Deck Pill toggle, Named Spaces editor, and Quiet Hot Corners configuration.
- **Chrome:** `⌥`-click inline menu bar hiding toggle + per-display rule + auto-collapse timer, `MediaBridge` status (Zen Essential tabs bridge), Dock & Desktop suppression toggles, and one-click "Restore macOS defaults".

---

## Constraints and packaging

- Swift 6.4 compiler in Swift 5 mode (Command Line Tools only, no Xcode), zero third-party dependencies, SIP stays on.
- Source in `fuda/` (`Sources/Core` pure logic with unit checks; `Sources/App` AppKit/AX/OS hooks); build output `fuda/build/fuda.app` (gitignored); installed to `~/Applications/fuda.app`.
- Bundle ID: `local.yzkr.fuda`, signed with local self-signed `fuda signing` certificate + explicit designated requirement (`./fuda/build.sh signing` creates and trusts it once so Accessibility persists across rebuilds).
- **Single permission:** Accessibility only (zero Screen Recording permission).
- Atomic `settings.json` saves (`tmp` + `fsync` + `rename`) with field-by-field fallback and `.bad` preservation on corruption.
- Logs never record window titles.

## Left to the builder

- Exact AppKit visual styling (corner radii, frost vibrancy material, spacing, typography weights, 120Hz spring curves) inside the Spatial Overview, Deck Pill, Focus Curtain, and Media Carousel.
- Internal Swift file organization under `fuda/Sources/Core/` and `fuda/Sources/App/` (preserving strict `Core` purity with zero AppKit/AX imports).
- Command transport between `fuda` and the Zen multi-tab media helper (atomic command file vs. local Unix socket under `~/.local/state/fuda/`).

## Phased build order

- **v1 *(shipped)*:** Core deck (`⌘Tab` WindowServer MRU suppression + Carbon `RegisterEventHotKey`, `⌥Tab`/`⇧⌥Tab`, 3-finger swipe), wallpaper margins, `wide`/`compact`/`leave`, minimal 50/50 halves, Preferences, left-edge block, persistent `fuda signing`, CI.
- **v2.1:** Expanded layout modes (`smallWide`, `tall`, `narrow`), Spatial Slots (`1..9`) & Stage-group detection (+ programmatic layering spike), direct random access (`⌥1..9`), 120Hz **Spatial Overview** HUD, proactive Space-switch focus handoff, **Named Spaces**, **Quiet Deck Pill**, and **Focus Curtain** backdrop.
- **v2.2:** Lean 3-click menu bar icon — **`⌥`-click** inline menu bar expansion (replaces Hidden Bar, Accessibility-only) + **Left-click** Persistent Multi-Media Carousel (`MediaBridge`, Zen Essential YT & YT Music `.uc.js` helper with auto-wake/reload for unloaded tabs, two-finger horizontal swipe, Apple Music/Spotify adapters) + **Right-click** `fuda`-only menu.
- **v2.3:** Reversible Dock & Desktop suppression (`--restore-defaults` + panic restore), **Quiet Hot Corners**, **Cross-display window toss** (`⌃⌥⌘←/→`), and **Monitor-aware profiles** (per-display layout + global menu-bar rule).

## Open risks

- **Programmatic Stage Manager layering:** Apple exposes no public API to add a window to a Stage Manager stage; mitigated by spiking macOS 27 Shift-click/Dock/AX triggers first in v2.1 while guaranteeing automatic detection and management of native Stage groups regardless.
- **macOS menu bar spacer behavior:** Inline hiding via an `NSStatusItem` spacer relies on `MenuBarAgent` ordering; mitigated by anchoring `fuda` to the right of its own spacer, setting `autosaveName`, and running an automatic health check that expands all icons and disables only hiding if verification fails.
- **Zen Essential tab unloading & reload timing:** Waking an unloaded Zen Essential tab takes 1–3 s before its HTML5 media element is ready to play; mitigated by a clean "Waking…" state in the card and retry/timeout handling in the Zen `.uc.js` bridge.
- **Space-switch focus timing & Space IDs:** macOS sometimes fires `activeSpaceDidChangeNotification` slightly before the Space animation finishes accepting focus, and public APIs don't expose Space numbers directly; mitigated by a short verified focus handoff guarded against drags and dynamic CGS Space ID lookup (`CGSCopyManagedDisplaySpaces`) with clean fallback if unavailable.
