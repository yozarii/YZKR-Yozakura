# fuda: window deck, layout and macOS chrome

Status: **v1 built (in testing); v2 design pending adjustment** · Updated: 2026-12-10

Implementation plan: [fuda-plan.md](fuda-plan.md). Follows [../CONVENTIONS.md](../CONVENTIONS.md).

## Intent and companion boundary

macOS window handling is good and stays. What is missing is a fast, smooth way to move between the windows on a desktop without going through Mission Control, windows that sit centered at clean proportions inside a wallpaper margin, and quiet, distraction-free macOS chrome (menu bar, Dock, desktop clutter) under one native app with one Accessibility permission.

`fuda` (札, "card") treats the windows on a desktop as a deck and owns **windows and macOS chrome**. Companion CLI [`miru`](miru.md) owns **running apps, background processes and local services** (`open`, `quit`, `restart`, `ps`, `up`, `down`, ports). The two never overlap.

## Goals

### v1 — Core deck and layout (build first)
- Flip forward and backward through the deck, and swap immediately between the last two windows, with Apple's smooth Stage Manager animation.
- One window at a time, clean wallpaper behind transparent windows, no Stage Manager side strip.
- Focused window actions (halves, shapes), always clamped inside the wallpaper margin so the desktop stays clickable.
- Native AppKit settings window, login start via `SMAppService.mainApp`, installed to `~/Applications/fuda.app`.

### v2 — Chrome control, `YZKR` menu bar & power features (approved)
- **`YZKR` menu bar item & Zen-style frosted-glass popover:** lives alongside the frontmost app's left-side menus (right next to `Help`) with automatic notch-aware fallback to a right-side `NSStatusItem`, opening a unified frosted-glass dropdown containing quick controls (Terminal Header size presets, Pause, Settings), chrome/profile toggles, a compact icon grid wrapping all hidden macOS menu bar icons (with keyboard fuzzy search & smart alert auto-reveal), and a **YouTube Music Mini-Player** at the bottom. Zero Ghostty forking, zero SIP disable, no SketchyBar (dropped).
- **Dock suppression:** reversible Dock hiding + bottom-edge hover blocking with clean restore-to-saved-defaults.
- **Quick-summon / scratchpad hotkeys:** toggle pinned apps (Ghostty, Obsidian, etc.) from any Space.
- **Monitor-aware profiles:** automatic margin, shape and menu-bar presets per display setup.
- **Optional subtle focus indicator:** ultra-thin active-window border or light dimming of overlapped background windows.
- **Desktop clutter suppression:** optional toggle to hide desktop icons alongside the Dock and Stage Manager strip.
- **Emergency reset / panic shortcut:** one chord to immediately unhide Dock, menu bar and desktop icons and pause `fuda`.

## Non-goals

- Replacing macOS Spaces/desktops (they remain the way to group windows) or Mission Control.
- Auto-tiling (like yabai or Aerospace).
- Custom card animations (Stage Manager provides the native transitions).
- Process supervision or app restarting (owned by [`miru`](miru.md)).

## Anti-goals

- Anything that needs System Integrity Protection off.
- Laggy or weird pointer movement, or a switch that skips or gets stuck.
- Irreversible macOS defaults changes: every opt-in chrome toggle saves prior defaults and restores them cleanly on disable, panic reset, or uninstall.
- Logging sensitive window titles.

## What the throwaway test proved

Tested on this Mac (macOS 27.2, built-in 1710 × 1112 pt display; throwaway "EdgeBlock" prototype since removed):

- Rewriting pointer events at the left edge keeps the Stage Manager strip hidden without warping the cursor.
- Intercepting `⌘Tab` and raising windows via Accessibility gives smooth Stage Manager transitions; both swap and flip felt crisp.
- Current-desktop windows cycle cleanly.
- Ad-hoc builds lose Accessibility permission on every rebuild; signing with a persistent self-signed certificate and an explicit designated requirement fixes this.

## Behaviour

### Deck

| Action | Default | Result (front first) |
|---|---|---|
| Swap (immediate 2-card swap) | `⌘Tab` (also with `⇧`) | `A B C D → B A C D` |
| Flip forward | `⌃⌘↓`, or three-finger swipe down | `A B C D → B C D A` |
| Reverse-flip | `⌃⌘↑` (optional three-finger swipe up) | `A B C D → D A B C` |

- `⌘Tab` is an **immediate 2-card swap** with no hold-to-cycle HUD — tap to bounce back and forth between the top two cards.
- **Reverse-flip** (`⌃⌘↑`) steps backward through the deck so overshooting never requires cycling all the way around.
- One card per standard window (two windows of one app are two cards). Current Space only. Minimized windows and hidden apps are excluded.
- Switching via mouse or Mission Control updates the deck order.
- Three-finger swipe requires moving macOS's three-finger vertical swipe to four fingers; `fuda` checks and tells you in Settings.

### Layout

The **margin area** is the visible screen below the menu bar minus the configured margins. At 100% the base margin matches the reference Zen window: **58 pt left and right, 68 pt top and bottom**. One slider scales it from `0%` to `200%`.

Every normal window uses one of two shapes, sized as large as fits **inside the margin area** (`width = min(marginArea.height × ratio, marginArea.width)`), centered inside `marginArea`, with a safe minimum floor of `400 × 300` pt (clamped to `visible` on tiny displays):

| Shape | Ratio (width:height) | At 100% on 1710 × 1112 | Default apps |
|---|---|---|---|
| Wide | `1594 / 938` (≈ 1.70) | `1594 × 938` | Zen and everything not listed |
| Compact | `4:3` landscape | `1251 × 938` | Ghostty, Terminal, System Settings, Finder |

| Margin | Wide window | Compact window |
|---|---|---|
| `0%` | `1710 × 1074` | `1432 × 1074` |
| `100%` | `1594 × 938` | `1251 × 938` |
| `200%` | `1363 × 802` | `1069 × 802` |

- **Ghostty alignment:** Ghostty stays **Compact** (`1251 × 938` pt at 100% on the built-in display), and `terminal/ghostty.conf` is configured to open at approximately this size and centered so Ghostty and `fuda` agree seamlessly without a visible jump on launch. `terminal/ghostty.conf` keeps `macos-titlebar-style = transparent` until `fuda`'s `YZKR` menu bar item ships (v2.1), then flips to `macos-titlebar-style = hidden`.
- New normal windows open in their app's shape. Windows you subsequently move, resize, or put in a half are left alone.
- Adjusting the margin slider resizes only windows still in their applied shape.
- Dialogs, popouts and fixed-size windows keep their own size. A window that refuses the requested size (e.g., System Settings width limits) is centered at the size it actually accepts.
- Per-app rules: *wide*, *compact*, or *leave alone*.

### Window actions

Tiling is deliberately minimal. No drag-to-edge snapping.

| Action | Default shortcut |
|---|---|
| Left half, right half (inside margin area, 12 pt gap) | `⌃⌥ ←` `→` |
| Back to the app's shape, centered | `⌃⌥ Return` |
| Switch between wide and compact | `⌃⌥ S` |
| Panic / emergency reset (unhide chrome + pause `fuda`) | `⌃⌥⌘ ⌫` |

Arrow and Return defaults match Rectangle, so Rectangle should be quit and removed from login items.

### `YZKR` menu bar item & Zen-style dropdown popover

Reuses `fuda`'s existing Accessibility permission — no separate menu-bar utility, no Ghostty fork, no SIP disable, and **no SketchyBar** (dropped).

#### Left-side `YZKR` placement with notch-safe fallback
- **Next to `Help`:** `fuda` renders a single crisp `YZKR` menu bar label alongside the frontmost app's left-side menus (immediately to the right of `Help`) using a borderless, non-activating AppKit `NSPanel` at `level = .popUpMenu` overriding `constrainFrameRect(_:to:)`, dynamically positioned from the frontmost app's `AXMenuBar` (`Help` menu item's `AXPosition` + `AXSize`).
- **Automatic notch fallback:** If the frontmost app's left-side menus extend close to the MacBook notch (leaving insufficient clearance between `Help` and the notch), `fuda` automatically hides the left-side panel and surfaces the `YZKR` trigger as a standard right-side `NSStatusItem` — moving back next to `Help` when switching to an app with room.

#### Zen-style frosted-glass dropdown popover
Modeled on Zen Browser's unified extension/site popover (`NSVisualEffectView` frosted glass, calm spacing, zero clutter), clicking `YZKR` or pressing its toggle hotkey opens one cohesive dropdown with four stacked sections:

1. **Top quick-action strip:**
   - **Terminal Header size controls:** `Strip 2 · ⌥⌘1`, `Default 8 · ⌥⌘2`, `Expanded 15 · ⌥⌘3`, `Toggle · ⌥⌘H` (invokes the same zero-leak mode switch / `mode-<pid>` IPC used by `yzkr-header`).
   - **Pause `fuda`** and **Settings…** buttons.
2. **Clean toggle rows:**
   - **Dock suppression** toggle
   - **Desktop clutter** toggle
   - **Active monitor profile** selector (built-in / external presets)
3. **Hidden menu bar icon grid ("Ice, but better"):**
   - Always wraps all other hidden macOS menu bar icons neatly inside a compact icon grid right inside the popover (3-section model: **Always Visible** / **Hidden** / **Always Hidden**, configured in Settings).
   - **Keyboard fuzzy search & trigger:** a hotkey opens a lightweight search field over all hidden (and visible) menu bar items; typing a few letters and pressing Return triggers `kAXPressAction` directly without unfolding the bar.
   - **Smart auto-reveal:** temporarily surfaces a hidden icon when it posts an alert, badge, or attention state (configurable per item).
   - **Per-display rules & resilient fallback:** show full icons on wide external monitors while keeping the notched MacBook display collapsed. Because macOS menu-bar hiding relies on Accessibility / `MenuBarAgent` behavior that Apple may change across OS versions, a health check detects breakage, restores all icons to visible automatically, disables only the hiding module, and explains why in Settings.
4. **YouTube Music Mini-Player (bottom component):**
   - **Visual design:** blurred and subtly dimmed current album cover art as the card background, crisp track title and artist display, `prev` / `play-pause` / `next` controls, and an interactive progress bar.
   - **Click-to-browse in Little Zen:** clicking the cover art or track header opens `https://music.youtube.com` in **Little Zen** (Zen Browser's compact popup / Glance window) for quick browsing without pulling a full browser tab into the deck.
   - **macOS 15.4+ / 27 MediaRemote restriction & clean adapter layer:** macOS 15.4+ (including macOS 27) restricts direct private `MediaRemote.framework` Now Playing reads to Apple-entitled binaries. `fuda` isolates media telemetry behind a clean `MediaBridge` protocol/adapter layer so the UI never depends on one fragile hook — supporting a Now Playing / `mediaremote-adapter` bridge (or a lightweight Zen browser media helper / companion JSON feed) and degrading cleanly to a minimal "Open YouTube Music in Little Zen" card when no bridge is active.

### Dock and desktop clutter suppression

- **Dock suppression (opt-in):** saves the user's existing `com.apple.dock` `autohide` and `autohide-delay` values, sets `autohide = true` and `autohide-delay = 1000` (zero SIP changes; Mission Control, Finder, and App Exposé stay intact), and uses `fuda`'s `CGEventTap` to swallow bottom-edge pointer triggers while active. Disabling the toggle, triggering the panic shortcut, or uninstalling `fuda` restores the saved defaults and restarts Dock cleanly.
- **Desktop clutter suppression (opt-in):** optional toggle to hide desktop icons (`com.apple.finder CreateDesktop = false`, saved and restored identically) alongside the Stage Manager strip and Dock for a pure wallpaper canvas.
- **Read-only checks stay read-only:** Stage Manager, Trackpad gesture, and macOS tiling checks remain strictly read-only reports with links to System Settings. Only the explicit opt-in chrome toggles modify `com.apple.dock` / `com.apple.finder`, always with saved-default rollback.

### Additional approved features

1. **Quick-summon / scratchpad hotkeys:** bind a global shortcut to any pinned app (e.g. Ghostty, Obsidian). Pressing it raises and centers the app on the current Space from anywhere; pressing it again hides the app back out of the way.
2. **Monitor-aware profiles:** automatically switch margin scale, base margins, shape overrides, and menu-bar hiding rules when switching between the built-in display and external monitors (matched by display UUID / built-in vs external).
3. **Optional subtle active-window focus indicator:** off by default; when enabled, draws an ultra-thin non-intrusive border around the active window (or subtly dims overlapped background cards when two windows share the screen, e.g. halves).
4. **Desktop clutter suppression:** described above.
5. **Emergency reset / panic shortcut (`⌃⌥⌘⌫`):** immediately pauses `fuda`, restores `⌘Tab` and pointer taps, unhides hidden menu bar icons, and restores Dock/desktop visibility if suppressed.

### Settings window and `YZKR` popover

- **`YZKR` menu bar item & popover:** in v1, starts as a minimal right-side `NSStatusItem` (Settings…, Pause `fuda`, Quit). In v2.1, upgrades to the left-side `YZKR` `NSPanel` next to `Help` (with automatic right-side notch fallback) and the full Zen-style frosted-glass popover (Terminal Header controls, Pause/Settings, Dock/Desktop/Profile toggles, hidden menu bar icon grid, and YouTube Music Mini-Player). Pausing or quitting immediately restores native `⌘Tab`, pointer edges, and chrome.
- **General:** start at login (`SMAppService.mainApp`), Accessibility permission status with a deep link to System Settings, read-only system checks (Stage Manager, Trackpad swipe, macOS tiling, Rectangle), panic shortcut status.
- **Shortcuts:** record, clear, reset for deck, window actions, scratchpads, menu bar search, and panic chord; conflicts highlighted.
- **Layout & Profiles:** monitor-aware profile selector, margin scale slider (`0–200%`), base margins, gap, optional focus indicator.
- **Apps:** per-app shape rules (*wide*, *compact*, *leave*) and quick-summon scratchpad bindings.
- **Deck:** `⌘Tab` swap toggle, reverse-flip, three-finger swipe, left-edge block and width.
- **Chrome:** `YZKR` menu bar placement & notch fallback, 3-section hidden-icon grid + per-display rules, YouTube Music Mini-Player adapter config, Dock suppression toggle, desktop icons toggle, and one-click "Restore macOS defaults".

## Approaches

| | Approach | Trade-off |
|---|---|---|
| 1 | **Native Swift + AppKit app (chosen)** | One fast binary built with Command Line Tools only (no Xcode); full AppKit control (including `NSPanel` `.popUpMenu` for the `YZKR` menu bar item and frosted-glass popover), zero SwiftUI/CLT build friction. |
| 2 | Hammerspoon script | Faster to prototype shortcuts; weak settings UI, menu-bar management, and multitouch handling. |
| 3 | Keep Rectangle + Ice + SketchyBar + separate deck tool | Fragmented stack, conflicting margins/hotkeys; SketchyBar dropped in favor of macOS's native menu bar plus `fuda`'s `YZKR` item. |

**AppKit is chosen** for all UI (settings window, `YZKR` menu bar `NSPanel`, Zen-style frosted-glass popover, fuzzy search, YT Music mini-player, focus overlay) so the entire app compiles cleanly with `swiftc` from Xcode Command Line Tools without Xcode.

## Constraints and packaging

- Swift (Command Line Tools only, no Xcode), no third-party dependencies, SIP stays on.
- Source in `fuda/`; build output in `fuda/build/fuda.app` (gitignored); installed to `~/Applications/fuda.app` so `SMAppService.mainApp` and Accessibility TCC grants remain stable.
- Bundle ID: `local.yzkr.fuda`.
- Only Accessibility permission is expected.
- **Signing:** sign with a local self-signed Code Signing certificate (`fuda signing` in Keychain Access) plus an explicit designated requirement so Accessibility permission survives rebuilds.
- Three-finger swipe uses Apple's private `MultitouchSupport` framework; if a macOS update breaks it, shortcuts keep working.
- Slow or hung apps must never stall input: event taps only rewrite or swallow events and dispatch all Accessibility work to a serial background queue.

## Done means (v1)

- Pure logic in `Sources/Core` (deck order including reverse-flip, margin/shape math including overflow and minimum floor, rules, settings load/save, swipe recognizer) has automated checks run by `./fuda/build.sh test`.
- By hand: swap, flip and reverse-flip never skip; Stage Manager strip never appears; new Zen, Ghostty, Finder and System Settings windows land in their shapes (Ghostty without jumping); margin slider resizes only shaped windows; window actions stay inside the margin; clicking the margin shows the desktop; pause and quit restore normal behaviour; Accessibility permission survives a rebuild and `SMAppService.mainApp` registers cleanly from `~/Applications/fuda.app`.

## Phased build order

1. **v1.1:** App skeleton, certificate signing with designated requirement, install to `~/Applications/fuda.app`, `SMAppService` verification, deck (swap, flip, reverse-flip), edge block.
2. **v1.2:** Margin & shapes (`shapeFrame` clamped to `marginArea` with `400×300` floor), AX `Position → Size → Position` + `AXEnhancedUserInterface` workaround, new-window placement, rules.
3. **v1.3:** Window actions (halves, reshape, toggle shape).
4. **v1.4:** AppKit Settings window, menu bar item, read-only system checks, panic reset chord.
5. **v1.5:** Three-finger swipe (`MultitouchSupport` off-thread + hotplug).
6. **v2.1:** `YZKR` left-side menu bar item (`NSPanel` next to `Help` + automatic right-side notch fallback), Zen-style frosted-glass popover (Terminal Header `2/8/15/Toggle` quick-action strip, chrome/profile toggles, 3-section hidden-icon grid + fuzzy search + smart auto-reveal + resilient fallback), YouTube Music Mini-Player (adapter layer + click-to-open in Little Zen), and flip `terminal/ghostty.conf` from `macos-titlebar-style = transparent` to `hidden`.
7. **v2.2:** Dock suppression & desktop clutter suppression (with saved-default restore).
8. **v2.3:** Monitor-aware profiles, quick-summon scratchpads, optional active-window focus indicator.
9. **v2.4 (later):** **Zen Compact-Mode floating overlay sidebar** — a reusable, borderless AppKit hover/hotkey drawer anchored to the active window's left (or right) inner edge that slides out *over* the window with **zero content reflow**. Designed as a general window-edge container so it can host a live file-tree navigator for the terminal home base as well as collapsible companion sidebars for other apps (such as Antigravity or Claude Code Desktop).

## Open risks

- Stage Manager may adjust a window's frame after `fuda` sets it (mitigated by read-back + single reapply).
- Distinguishing app Settings/Preferences windows relies on heuristics; per-app rules are the fallback.
- Apple updates to `MenuBarAgent` / `ControlCenter` or `MultitouchSupport` could break v2 menu-bar hiding or trackpad swipes; both degrade gracefully without affecting deck switching or layout.
- macOS 15.4+ / 27 restricts private `MediaRemote.framework` Now Playing reads to entitled Apple processes; mitigated by isolating playback telemetry behind a swappable `MediaBridge` adapter (`mediaremote-adapter` bridge or lightweight Zen media helper) with a clean launcher fallback.
