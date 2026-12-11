# fuda Implementation Plan

Status: **v1 built (in testing); v2 design pending adjustment** · Updated: 2026-12-10

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A native Swift/AppKit menu bar app that flips through the windows of a desktop like a deck, places them inside a wallpaper margin, and (in v2) manages macOS chrome — including a left-side `YZKR` menu bar item next to `Help` (with automatic notch fallback), a Zen-style frosted-glass popover (Terminal Header controls, chrome/profile toggles, compact hidden-icon grid with fuzzy search & auto-reveal, and a YouTube Music Mini-Player), Dock/desktop suppression, monitor profiles, scratchpads, focus indicator, and emergency panic reset.

**Architecture:** `fuda/Sources/Core` holds pure logic (no AppKit, no Accessibility) covered by unit checks. `fuda/Sources/App` holds input hooks, Accessibility window control, chrome controllers, and the AppKit UI. Stage Manager provides hiding and animation. One input thread only rewrites or swallows events; all Accessibility and window work runs on a dedicated serial queue.

**Tech Stack:** Swift 6.4 compiler in Swift 5 language mode, Xcode Command Line Tools only (no Xcode), `swiftc` driven by `fuda/build.sh`, AppKit, ApplicationServices, ServiceManagement, CoreGraphics, no third-party packages.

**Spec:** [fuda.md](fuda.md) · **Shared conventions:** [../CONVENTIONS.md](../CONVENTIONS.md) · **Companion CLI:** [miru.md](miru.md) (owns apps, processes & services; `fuda` owns windows & chrome).

## Global Constraints

- No Xcode, no third-party dependencies, System Integrity Protection stays on.
- Source in `fuda/`; build output `fuda/build/fuda.app` (gitignored); installed copy `~/Applications/fuda.app` (for stable `SMAppService.mainApp` login registration and Accessibility TCC persistence).
- Bundle identifier: `local.yzkr.fuda`.
- Only Accessibility permission. Stage Manager / Trackpad / macOS tiling checks remain read-only reports with links to System Settings. Opt-in v2 chrome toggles (`com.apple.dock`, `com.apple.finder`) always save existing user defaults first and restore them cleanly on disable, panic reset, or uninstall.
- Base margins: left `58`, right `58`, top `68`, bottom `68` pt below the menu bar. Scale `0.0` to `2.0`, default `1.0`.
- Wide ratio `1594.0 / 938.0`, compact ratio `4.0 / 3.0`. Gap between halves `12` pt. Safe minimum window floor `400 × 300` pt (clamped to display `visible` bounds). No drag-to-edge snapping.
- Compact by default: `com.apple.Terminal`, `com.mitchellh.ghostty` (aligned with `terminal/ghostty.conf` Compact sizing; `macos-titlebar-style` stays `transparent` until Task 8 ships the `YZKR` menu bar item, then switches to `hidden`), `com.apple.systempreferences`, `com.apple.finder`.
- Window rectangles use top-left origin screen coordinates (matching Accessibility).
- **Privacy in logs:** logs may record bundle IDs, app names, and `CGWindowID`, **never `WindowTraits.title`**.
- **Atomic settings persistence:** `settings.json` writes go to a sibling temp file (`settings.json.tmp.<pid>`) and atomically `rename(2)` over `settings.json`.

## macOS API Edge-Case Specifications

All `Sources/App` implementations must obey these rules:

1. **AX window filtering & stable identity:** include only windows where `kAXRoleAttribute == kAXWindowRole`, `kAXSubroleAttribute == kAXStandardWindowSubrole`, `kAXMinimizedAttribute != true`, `!runningApp.isHidden`, and frame has `width > 0 && height > 0`. Resolve `CGWindowID` via private symbol `_AXUIElementGetWindow` (dynamically looked up or bridged) as a stable identity fallback when `AXUIElement` equality shifts across focus changes.
2. **`setFrame` sequence & Electron/Chromium workaround:** apply window frames in **Position → Size → Position** order (macOS clamps size to the current screen before moving, and clamps position if moved before shrinking). For Electron/Chromium apps (or any app exposing `AXEnhancedUserInterface = true`), temporarily set `AXEnhancedUserInterface` to `false` on the app element before resizing/moving and restore it afterward so animations and frame rejections do not break placement.
3. **Observer & app lifecycle wiring:** register every `AXObserver` on the **main `CFRunLoop`** (`CFRunLoopGetMain()`), and subscribe to `NSWorkspace.didLaunchApplicationNotification` and `NSWorkspace.didTerminateApplicationNotification` to attach and tear down observers cleanly with zero polling. Keep AX messaging timeout at `0.25 s`.
4. **Input & context guards:**
   - Check **`IsSecureEventInputEnabled()`** in the key tap: when true (password fields, Keychain prompts, sudo prompts), pass all key events straight through without interception.
   - **Native Fullscreen & Lock Screen guard:** skip deck actions, auto-placement, and edge blocking when the frontmost window is in native fullscreen (`AXFullScreen == true`) or while the screen is locked / screensaver is active (`com.apple.screenIsLocked` / `CGSessionCopyCurrentDictionary`).
   - **User-drag guard:** while any mouse button is down (`CGEventSource.buttonState`), suppress auto-reshaping and placement reactions so dragging or manually resizing a window is never fought.
5. **MultitouchSupport safety:** inside the C callback, immediately copy active touch structs (`state == 4` / touching only — ignore resting palms and lift-off frames) into a value array and dispatch asynchronously off the MT thread onto our serial queue. Never call AppKit or acquire main-thread locks inside the callback. Handle **Bluetooth Magic Trackpad hotplug** (re-enumerate `MTDeviceCreateList` on USB/Bluetooth device connect/disconnect notifications in addition to wake from sleep).

## Review Focus

- First visit to another desktop: older windows must not be treated as new and reshaped (Task 3).
- Missing, partial, or corrupt `settings.json`: defaults apply, the app starts, the bad file is preserved as `settings.json.bad`, and all subsequent saves are atomic (Task 2).
- `shapeFrame` never overflows left/right margins on portrait, narrow, or large-margin layouts, and respects the `400 × 300` minimum floor (Task 3).
- A window that refuses the requested size is centered inside `marginArea` at the size it actually accepts (Task 3).
- Changing the margin never moves a window the user moved or resized (Task 3).
- A window closing mid-switch, or only one window: no skip, no stall (Task 1).
- `SMAppService.mainApp` registers cleanly from `~/Applications/fuda.app` and Accessibility permission survives rebuilds via designated signing requirement (Task 1).

## File Structure

| File | Responsibility |
|---|---|
| `fuda/build.sh` | `./fuda/build.sh test` runs Core checks; `./fuda/build.sh` builds & signs `fuda/build/fuda.app` with designated requirement; `./fuda/build.sh install` syncs to `~/Applications/fuda.app` |
| `fuda/Info.plist` | Bundle metadata (`local.yzkr.fuda`), `LSUIElement = true` |
| `fuda/Sources/Core/Deck.swift` | Deck ordering: swap, flip, reverse-flip, merge, bringToFront |
| `fuda/Sources/Core/Settings.swift` | Settings model (v1 + v2 profiles/chrome), defaults, atomic load/save |
| `fuda/Sources/Core/Geometry.swift` | Margin area, clamped `shapeFrame` with `400×300` floor, halves, edge clamp |
| `fuda/Sources/Core/Placement.swift` | Shape placement rules & heuristics |
| `fuda/Sources/Core/Swipe.swift` | Three-finger swipe recognizer (down = flip, optional up = reverse-flip) |
| `fuda/Sources/Core/MenuBarModel.swift` | v2: 3-section menu bar layout, notch clearance math for left-side `YZKR` panel placement, fuzzy search matcher, per-display rules |
| `fuda/Sources/App/main.swift` | Startup, `--diagnose`, `--render-icns`, permission lifecycle, v1 menu bar status item |
| `fuda/Sources/App/State.swift` | Thread-safe runtime `Guards` (lock/screensaver/fullscreen/display cache/mouse snapshot) and serialized `SettingsStore` |
| `fuda/Sources/App/Icon.swift` | Vector stacked-cards menu bar template icon and multi-resolution macOS `.icns` generator |
| `fuda/Sources/App/Input.swift` | Isolated `CGEventTap` sessions (`IsSecureEventInputEnabled`, fullscreen/lock/drag guards), shortcuts, left edge block |
| `fuda/Sources/App/Windows.swift` | Filtered AX reads, `_AXUIElementGetWindow`, `Position→Size→Position` + `AXEnhancedUserInterface`, main-runloop `AXObserver` + `NSWorkspace` hooks |
| `fuda/Sources/App/Controller.swift` | Serial queue, deck, placement, window actions, scratchpads, panic reset |
| `fuda/Sources/App/SettingsWindow.swift` | Native AppKit multi-tab settings window |
| `fuda/Sources/App/SystemChecks.swift` | Read-only macOS setting checks, `SMAppService.mainApp` |
| `fuda/Sources/App/Trackpad.swift` | `MultitouchSupport` off-thread bridge, active-touch filter, wake + Bluetooth hotplug |
| `fuda/Sources/App/MenuBarManager.swift` | v2: Left-side `YZKR` `NSPanel` (`level = .popUpMenu`, `AXMenuBar` `Help` tracking + notch fallback to right-side `NSStatusItem`), 3-section hiding, smart auto-reveal, resilient fallback |
| `fuda/Sources/App/YzkrPopover.swift` | v2: Zen-style frosted-glass dropdown popover (Terminal Header `2/8/15/Toggle` strip, Pause/Settings, chrome/profile toggles, compact hidden-icon grid + fuzzy search, YT Music Mini-Player) |
| `fuda/Sources/App/MediaBridge.swift` | v2: Swappable Now Playing adapter (`mediaremote-adapter` bridge or lightweight Zen media helper) for macOS 15.4+/27 MediaRemote restrictions + click-to-open `https://music.youtube.com` in Little Zen |
| `fuda/Sources/App/ChromeManager.swift` | v2: Reversible Dock & Desktop icon suppression with saved-default rollback |
| `fuda/Sources/App/FocusOverlay.swift` | v2: Optional ultra-thin active-window border / background dimming |
| `fuda/Tests/main.swift` | Core checks using `check(_ name: String, _ ok: Bool)`; exits 1 on any failure |

---

## Phase 1: v1 Core Deck & Layout

### Task 1: Skeleton, signing, install to `~/Applications`, deck & edge block

**Files:** Create `fuda/build.sh`, `fuda/Info.plist`, `Sources/Core/Deck.swift`, `Sources/Core/Geometry.swift`, `Sources/App/{main,Input,Windows,Controller}.swift`, `Tests/main.swift`. Modify `.gitignore` (add `fuda/build/`).

**Interfaces (produces):**
- `merged<T: Equatable>(_ deck: [T], current: [T]) -> [T]`, `broughtToFront(_:_:)`, `swapped(_:)`, `flipped(_:)`, `reverseFlipped(_:)`
- `clampLeftEdge(_ p: CGPoint, displays: [CGRect], width: CGFloat) -> CGPoint?`
- `struct Window: Equatable { element: AXUIElement; windowID: CGWindowID?; pid: pid_t; bundleID: String; app: String }`, `currentWindows() -> [Window]`, `focusedWindow() -> Window?`, `bringForward(_:)`
- `final class Controller { func swap(); func flip(); func reverseFlip() }`

- [ ] **Step 1: Write Core checks and the `test` mode of `build.sh`**

```swift
check("swap", swapped(["A","B","C","D"]) == ["B","A","C","D"])
check("swap twice", swapped(swapped(["A","B","C"])) == ["A","B","C"])
check("flip", flipped(["A","B","C","D"]) == ["B","C","D","A"])
check("reverse flip", reverseFlipped(["A","B","C","D"]) == ["D","A","B","C"])
check("flip then reverse", reverseFlipped(flipped(["A","B","C","D"])) == ["A","B","C","D"])
check("one card", swapped(["A"]) == ["A"] && flipped(["A"]) == ["A"] && reverseFlipped(["A"]) == ["A"])
check("empty", flipped([String]()) == [] && reverseFlipped([String]()) == [])
check("closed window drops, new goes back", merged(["B","X","A"], current: ["A","B","C"]) == ["B","A","C"])
check("front", broughtToFront(["A","B","C"], "C") == ["C","A","B"])
let d = CGRect(x: 0, y: 0, width: 1710, height: 1112)
check("edge", clampLeftEdge(CGPoint(x: 0, y: 400), displays: [d], width: 4) == CGPoint(x: 4, y: 400))
check("inside", clampLeftEdge(CGPoint(x: 4, y: 400), displays: [d], width: 4) == nil)
check("neighbour left", clampLeftEdge(CGPoint(x: 1, y: 400), displays: [d, d.offsetBy(dx: -1710, dy: 0)], width: 4) == nil)
```

- [ ] **Step 2:** Run `./fuda/build.sh test`. Expected: compile failure naming `swapped`.
- [ ] **Step 3:** Implement Core functions. Run again. Expected: all pass, exit 0.
- [ ] **Step 4:** Build the App layer:
  - Mouse tap (`.cghidEventTap`, `.defaultTap`, rewrite `event.location` only, no cursor warp; respects fullscreen/lock guards).
  - Key tap for `⌘Tab` / `⇧⌘Tab` (immediate 2-card swap, no HUD), `⌃⌘↓` (flip), `⌃⌘↑` (reverse-flip); ignore autorepeat; pass through immediately whenever `IsSecureEventInputEnabled()` is true or screen is locked/fullscreen.
  - Filtered AX window enumeration (`kAXWindowRole`, `kAXStandardWindowSubrole`, `!minimized`, `!app.isHidden`, non-empty frame, `_AXUIElementGetWindow` fallback).
  - Deck watcher with 1 s pending-target rule (clear pending immediately if target window closes). Retry Accessibility every 2 s until granted. Re-enable taps on `tapDisabledByTimeout` / `tapDisabledByUserInput`.
  - Menu bar item with Pause and Quit.
- [ ] **Step 5:** `build.sh` builds `fuda/build/fuda.app`, signs with `fuda signing` plus an explicit designated requirement:
  ```bash
  codesign --force --deep --sign "fuda signing" \
    --requirements '=designated => identifier "local.yzkr.fuda" and certificate leaf[subject.CN] = "fuda signing"' \
    fuda/build/fuda.app
  ```
  (falls back to ad-hoc with a clear warning if the cert is missing), and `./fuda/build.sh install` installs/updates `~/Applications/fuda.app`.
- [ ] **Step 6 (user):** Create `fuda signing` self-signed Code Signing certificate in Keychain Access once. Run `./fuda/build.sh install` and grant `~/Applications/fuda.app` Accessibility permission.
- [ ] **Step 7:** Verify both TCC persistence AND `SMAppService.mainApp` registration right here in Task 1: run `./fuda/build.sh install` twice; confirm Accessibility stays granted, `SMAppService.mainApp.status` registers cleanly from `~/Applications/fuda.app`, and swap / flip / reverse-flip / edge block work cleanly.
- [ ] **Step 8:** Commit `fuda: deck, signing, install and edge block`.

### Task 2: Settings and shortcuts

**Files:** Create `Sources/Core/Settings.swift`. Modify `Input.swift`, `Tests/main.swift`.

**Interfaces (produces):**
- `enum Action: String, Codable, CaseIterable { swap, flip, reverseFlip, leftHalf, rightHalf, reshape, toggleShape, panicReset }`
- `struct Shortcut: Codable, Equatable { keyCode: Int; command, control, option, shift: Bool }`
- `enum Rule: String, Codable { wide, compact, leave }`
- `struct Settings: Codable, Equatable { ... }`, `Settings.defaults`, `static func load(from: URL) -> Settings`, `func save(to: URL) throws` (atomic write via sibling temp file + `rename`)
- `func action(for: Shortcut, in: Settings) -> Action?`, `func conflicts(in: Settings) -> [[Action]]`
- File: `~/Library/Application Support/fuda/settings.json`

Default key codes: swap `⌘48`; flip `⌃⌘125`; reverseFlip `⌃⌘126`; with `⌃⌥`: leftHalf `123`, rightHalf `124`, reshape `36`, toggleShape `1`; panicReset `⌃⌥⌘51` (`⌫`). `replaceCmdTab` covers `⌘Tab` with and without `⇧`.

- [ ] **Step 1: Checks**

```swift
check("missing file", Settings.load(from: tmp("none")) == .defaults)
check("partial file keeps value", load(#"{"marginScale":1.5}"#).marginScale == 1.5)
check("partial file fills rest", load(#"{"marginScale":1.5}"#).gap == 12)
check("corrupt", load("{nope") == .defaults && exists("settings.json.bad"))
check("scale clamped", load(#"{"marginScale":9}"#).marginScale == 2.0)
check("shift cmd tab", action(for: Shortcut(keyCode: 48, command: true, shift: true), in: .defaults) == .swap)
check("reverse flip default", action(for: Shortcut(keyCode: 126, command: true, control: true), in: .defaults) == .reverseFlip)
check("no default conflicts", conflicts(in: .defaults).isEmpty)
check("compact defaults", Settings.defaults.rules["com.mitchellh.ghostty"] == .compact)
check("atomic save roundtrip", roundtrip(Settings.defaults) == .defaults)
```

- [ ] **Step 2:** Run, expect failure. **Step 3:** Implement field-by-field decoding (one corrupt field falls back alone) and atomic `save(to:)`. Run, expect pass.
- [ ] **Step 4:** Key tap dispatches through `action(for:in:)`; unassigned keys pass through; `panicReset` always pauses `fuda` immediately. Commit `fuda: settings and shortcuts`.

### Task 3: Margin, shapes and new windows

**Files:** Modify `Geometry.swift`, `Windows.swift`, `Controller.swift`, `Tests/main.swift`. Create `Placement.swift`.

**Interfaces (produces):**
- `struct Margins: Codable, Equatable { left, right, top, bottom: Double }`
- `marginArea(visible: CGRect, margins: Margins, scale: Double) -> CGRect`: subtracts scaled margins from `visible`, enforcing a minimum size floor of `400 × 300` pt (clamped to `visible.size` on tiny displays) centered in `visible` if raw margins would collapse below the floor.
- `shapeFrame(_ shape: Rule, visible: CGRect, margins: Margins, scale: Double) -> CGRect`: `area = marginArea(...)`; `height = area.height`; `width = min(height * ratio, area.width)`; centered inside `area` (both horizontally and vertically); rounded to integer points.
- `centered(_ size: CGSize, in area: CGRect) -> CGRect`
- `struct WindowTraits { bundleID: String; standard, resizable, hasFullScreenButton: Bool; title: String }` (note: `title` is used in memory for placement heuristics only and is **never logged**).
- `placement(for: WindowTraits, newlyCreated: Bool, rules: [String: Rule]) -> Rule`: not new, non-standard, or fixed size → `.leave`; else explicit rule; else title `Settings` or `Preferences`, or no full-screen button → `.leave`; else `.wide`.
- `isStillShaped(current: CGRect, applied: CGRect) -> Bool` (each edge within 4 pt).
- `setFrame(_ w: Window, _ r: CGRect) -> CGRect`: applies **Position → Size → Position** with temporary `AXEnhancedUserInterface = false` toggle for apps that expose it; returns actual frame read back.

- [ ] **Step 1: Checks** (`v = CGRect(x: 0, y: 38, width: 1710, height: 1074)`, base margins; sizes within 1 pt)

```swift
check("wide 100", size(.wide, 1.0) ≈ (1594, 938)); check("wide 0", size(.wide, 0) ≈ (1710, 1074))
check("wide 200", size(.wide, 2.0) ≈ (1363, 802))
check("compact 100", size(.compact, 1.0) ≈ (1251, 938)); check("compact 0", size(.compact, 0) ≈ (1432, 1074))
check("compact 200", size(.compact, 2.0) ≈ (1069, 802))
check("origin", shapeFrame(.wide, visible: v, margins: base, scale: 1).origin == CGPoint(x: 58, y: 106))
// Margin-overflow regression check on narrow/portrait display:
let portrait = CGRect(x: 0, y: 38, width: 1000, height: 1400)
let pf = shapeFrame(.wide, visible: portrait, margins: base, scale: 1)
check("no margin overflow", pf.minX == 58 && pf.maxX == 942 && pf.width == 884)
// Minimum floor check:
let cramped = CGRect(x: 0, y: 38, width: 800, height: 600)
let cf = marginArea(visible: cramped, margins: Margins(left: 300, right: 300, top: 250, bottom: 250), scale: 1)
check("min floor", cf.width == 400 && cf.height == 300)
check("old window left", placement(for: zen, newlyCreated: false, rules: [:]) == .leave)
check("new zen", placement(for: zen, newlyCreated: true, rules: [:]) == .wide)
check("dialog", placement(for: dialog, newlyCreated: true, rules: [:]) == .leave)
check("system settings rule beats heuristic", placement(for: systemSettings, newlyCreated: true, rules: Settings.defaults.rules) == .compact)
check("app settings window", placement(for: zenSettings, newlyCreated: true, rules: [:]) == .leave)
check("refused size centered", centered(CGSize(width: 715, height: 938), in: CGRect(x: 58, y: 106, width: 1594, height: 938)).minX == 497.5)
check("moved", !isStillShaped(current: r.offsetBy(dx: 20, dy: 0), applied: r)); check("jitter", isStillShaped(current: r.offsetBy(dx: 2, dy: 0), applied: r))
```

- [ ] **Step 2:** Run, expect failure. **Step 3:** Implement. Run, expect pass.
- [ ] **Step 4:** Wire `AXObserver` (`kAXWindowCreatedNotification`) on the **main `CFRunLoop`**, attached/detached via `NSWorkspace` launch/terminate notifications. Never infer "new" from the window list. Skip auto-placement during user drag (`CGEventSource.buttonState`) or native fullscreen. Apply shape after 150 ms using `Position → Size → Position` (+ `AXEnhancedUserInterface` toggle), read back, recenter inside `marginArea` if size differs, reapply once if Stage Manager shifts it. Track applied frames keyed by `CGWindowID`; on margin slider change, reshape only windows passing `isStillShaped`.
- [ ] **Step 5:** By hand: new Zen is wide; new Ghostty opens seamlessly in compact without jumping; Finder and System Settings compact; dialogs untouched; Electron apps resize cleanly; visiting another Space moves nothing. Commit `fuda: shapes and placement`.

### Task 4: Window actions

**Files:** Modify `Geometry.swift`, `Controller.swift`, `Tests/main.swift`.

**Interfaces (produces):** `halfFrame(_ a: Action, area: CGRect, gap: Double) -> CGRect?` (nil unless `.leftHalf` or `.rightHalf`); `Controller.perform(_ a: Action)`.

- [ ] **Step 1: Checks** (`A = CGRect(x: 58, y: 106, width: 1594, height: 938)`, gap 12)

```swift
check("left half", halfFrame(.leftHalf, area: A, gap: 12) == CGRect(x: 58, y: 106, width: 791, height: 938))
check("right half", halfFrame(.rightHalf, area: A, gap: 12) == CGRect(x: 861, y: 106, width: 791, height: 938))
check("not a half", halfFrame(.swap, area: A, gap: 12) == nil)
```

- [ ] **Step 2:** Run, expect failure. **Step 3:** Implement. Run, expect pass.
- [ ] **Step 4:** `reshape` applies the app's rule shape (`.wide` if none or `.leave`) and marks the window shaped; `toggleShape` swaps wide/compact and marks shaped; halves unmark it. Use the screen containing the window's center. Ignore native full-screen windows.
- [ ] **Step 5:** By hand: all four actions stay inside the margin (Rectangle quit). Commit `fuda: window actions`.

### Task 5: AppKit settings window, menu bar & system checks

**Files:** Create `SettingsWindow.swift`, `SystemChecks.swift`. Modify `main.swift`, `Controller.swift`.

**Interfaces (produces):** `final class SettingsWindowController: NSWindowController`; `struct SystemCheck { title: String; ok: Bool; advice: String; settingsURL: URL }`, `systemChecks() -> [SystemCheck]`.

- [ ] **Step 1:** Pure AppKit tabbed window: General, Shortcuts, Layout, Apps, Deck (with Chrome tab added in Phase 2). Changes apply and save atomically immediately. Margin slider `0–200%` with percentage label.
- [ ] **Step 2:** Shortcut recorder: record, Esc cancels, clear, reset; list conflicts. Suspend global shortcuts while recording. Require `⌘`, `⌃`, or `⌥`.
- [ ] **Step 3:** Read-only system checks: Accessibility; Stage Manager on (`com.apple.WindowManager GloballyEnabled`) and strip hidden (`AutoHide`); "show windows from an application" one at a time (verify `AppWindowGroupingBehavior` value empirically before wording); three-finger vertical swipe off (`TrackpadThreeFingerVertSwipeGesture == 0`); macOS drag-to-edge tiling off; Rectangle not running. Start-at-login toggle backed by `SMAppService.mainApp`.
- [ ] **Step 4:** Menu bar item: Settings…, Pause, Quit. Pause disables every tap and observer action cleanly.
- [ ] **Step 5:** By hand: controls persist across relaunch; pause and panic chord restore `⌘Tab` and left edge immediately. Commit `fuda: settings window`.

### Task 6: Three-finger swipe

**Files:** Create `Swipe.swift`, `Trackpad.swift`. Modify `Controller.swift`, `Tests/main.swift`.

**Interfaces (produces):** `struct SwipeRecognizer { enum Direction { case down, up }; mutating func feed(_ touches: [CGPoint]) -> Direction? }` (normalized positions, y up). Fires `.down` once when 3 active touches move down ≥ 0.15 with vertical > horizontal travel (and optionally `.up` for reverse-flip when enabled); rearms only after all fingers lift (`feed([])`).

- [ ] **Step 1: Checks:** 3 touches moving `0.7 → 0.5` fires `.down` once; further movement does not refire; after `feed([])` it rearms; `0.3 → 0.5` fires `.up`; sideways, 2-finger, and 4-finger movements return `nil`.
- [ ] **Step 2:** Run, expect failure. **Step 3:** Implement, run, expect pass.
- [ ] **Step 4:** Load `MultitouchSupport` with `dlopen`; resolve `MTDeviceCreateList`, `MTRegisterContactFrameCallback`, `MTDeviceStart`, `MTDeviceStop`. Verify 96-byte touch struct offsets (state + normalized x/y floats) with a one-time diagnostic log. Filter strictly for active touches (`state == 4`), copy points immediately off the MT thread onto the serial queue. Re-enumerate and restart devices on wake **and** on Bluetooth/HID Magic Trackpad connect/disconnect notifications. Missing symbols gracefully disable swipe and explain in Settings.
- [ ] **Step 5:** By hand: swipe flips once per gesture, after sleep, and after connecting/reconnecting an external Magic Trackpad. Commit `fuda: three-finger swipe`.

### Task 7: v1 finish and verification

**Files:** Create `fuda/README.md`.

- [ ] **Step 1:** Document build, signing certificate creation, `./fuda/build.sh install` (`~/Applications/fuda.app`), Accessibility permission, macOS settings to adjust, and clean uninstall.
- [ ] **Step 2:** Run the full v1 "Done means" checklist in [fuda.md](fuda.md) and record results.
- [ ] **Step 3:** Confirm Rectangle is removed from login items. Commit `fuda: v1 readme`.

---

## Phase 2: v2 Chrome Control & Power Features

Built incrementally on top of a working v1. Each task ships independently behind opt-in settings.

### Task 8: `YZKR` menu bar item, Zen-style frosted-glass popover, hidden-icon grid & YT Music Mini-Player

**Files:** Create `Sources/Core/MenuBarModel.swift`, `Sources/App/MenuBarManager.swift`, `Sources/App/YzkrPopover.swift`, `Sources/App/MediaBridge.swift`. Modify `Settings.swift`, `SettingsWindow.swift`, `Input.swift`, `Tests/main.swift`, and (once verified) `terminal/ghostty.conf`.

- [ ] **Step 1 (Core):** Unit-tested 3-section partition model (`alwaysVisible`, `hidden`, `alwaysHidden`), notch clearance placement calculator (`Help` menu right edge vs. display notch bounds → `.leftNextToHelp(CGPoint)` or `.rightStatusItemFallback`), per-display visibility policy, and subsequence/fuzzy matcher for menu bar item search.
- [ ] **Step 2 (`YZKR` left-side menu bar item + notch fallback):** Render `YZKR` immediately to the right of the frontmost app's `Help` menu via a borderless, non-activating AppKit `NSPanel` at `level = .popUpMenu` overriding `constrainFrameRect(_:to:)`, dynamically positioned from `AXMenuBar` (`Help` item's `AXPosition` + `AXSize`) on frontmost app activation and menu changes — zero Ghostty forking, zero SIP disable, no SketchyBar. Automatically fall back to a standard right-side `NSStatusItem` whenever the frontmost app's menus extend close to the MacBook notch.
- [ ] **Step 3 (3-section hiding + smart auto-reveal + resilient fallback):** Implement menu bar item enumeration and hiding using Accessibility / `NSStatusItem` spacers (reusing `fuda`'s existing Accessibility permission). Wrap OS-version-sensitive behavior in a health check: if `MenuBarAgent` / `ControlCenter` layout fails verification, restore all icons to visible automatically, disable hiding, and show a clear diagnostic in Settings. Detect icon badge/title/image changes for smart auto-reveal of alerting items.
- [ ] **Step 4 (Zen-style frosted-glass dropdown popover):** Build `YzkrPopover.swift` (`NSVisualEffectView` frosted glass) anchored below the `YZKR` trigger with:
  - Top quick-action strip: **Terminal Header size controls** (`Strip 2 · ⌥⌘1`, `Default 8 · ⌥⌘2`, `Expanded 15 · ⌥⌘3`, `Toggle · ⌥⌘H`), **Pause `fuda`**, and **Settings…**.
  - Clean toggle rows: **Dock suppression**, **Desktop clutter**, and **active monitor profile**.
  - **Compact hidden-icon grid:** wraps all hidden macOS menu bar icons neatly inside the popover, plus a keyboard fuzzy search field (global hotkey focuses search directly; typing filters live, Return triggers `kAXPressAction`).
- [ ] **Step 5 (YouTube Music Mini-Player + `MediaBridge`):** Add the bottom Mini-Player card to `YzkrPopover` with blurred/dimmed album cover art background, track/artist labels, prev / play-pause / next controls, interactive progress bar, and click-to-open `https://music.youtube.com` in **Little Zen** (Zen's compact popup / Glance window). Isolate playback metadata/controls behind `MediaBridge` to account for macOS 15.4+/27 MediaRemote/Now Playing entitlement restrictions (supporting `mediaremote-adapter` or a lightweight Zen media helper, with a clean launcher fallback).
- [ ] **Step 6 (Ghostty titlebar flip):** Once `YZKR` menu bar placement and popover controls are verified across Ghostty and other apps, switch `terminal/ghostty.conf` from `macos-titlebar-style = transparent` to `macos-titlebar-style = hidden`.
- [ ] **Step 7:** Commit `fuda: YZKR menu bar popover, hidden icons and YT Music mini-player`.

### Task 9: Dock and desktop clutter suppression

**Files:** Create `Sources/App/ChromeManager.swift`. Modify `Input.swift`, `Settings.swift`, `SettingsWindow.swift`, `Controller.swift`.

- [ ] **Step 1:** Before enabling Dock suppression, snapshot current `com.apple.dock` `autohide` and `autohide-delay` values into `settings.json` (`savedDefaults`). Apply `autohide = true`, `autohide-delay = 1000`, refresh Dock cleanly, and enable bottom-edge hover suppression in `Input.swift`'s `CGEventTap` (with multi-monitor boundary check identical to `clampLeftEdge`).
- [ ] **Step 2:** Add optional desktop-icon hiding (`com.apple.finder CreateDesktop = false`, similarly snapshotted before modifying and restored cleanly).
- [ ] **Step 3:** Wire restore-to-saved-defaults into: disabling the toggle, quitting `fuda` (optional preference vs persistent until disabled — always restore on panic chord and uninstall), and a "Restore macOS defaults" button in Settings → Chrome.
- [ ] **Step 4:** Verify by hand that Mission Control, Finder, and App Exposé continue working normally while Dock is suppressed, and that restoring returns exact original Dock timing. Commit `fuda: dock and desktop suppression`.

### Task 10: Monitor-aware profiles, scratchpads & focus indicator

**Files:** Create `Sources/App/FocusOverlay.swift`. Modify `Settings.swift`, `Controller.swift`, `SettingsWindow.swift`, `Tests/main.swift`.

- [ ] **Step 1 (Monitor-aware profiles):** Key layout & chrome profiles by display UUID (with `built-in` and `external-default` fallbacks). Automatically switch active profile on `NSApplication.didChangeScreenParametersNotification` and reshape only windows that pass `isStillShaped`. Unit-test profile selection in `Tests/main.swift`.
- [ ] **Step 2 (Quick-summon scratchpads):** Configurable `[Shortcut: BundleID]` bindings. Pressing the hotkey raises and centers the pinned app's window on the current Space (launching it if not running); pressing the same hotkey while that app is frontmost hides it (`NSRunningApplication.hide()`).
- [ ] **Step 3 (Optional focus indicator):** Off by default. When enabled, render an ultra-thin click-through AppKit overlay (`ignoresMouseEvents = true`) tracking the active window's frame, or optional light dimming of overlapped background windows on the current Space, synced to AX move/resize/focus events and hidden in fullscreen.
- [ ] **Step 4 (Panic chord full wiring):** Confirm `⌃⌥⌘⌫` instantaneously pauses `fuda`, releases taps, unhides menu bar items, restores Dock/desktop visibility, and clears focus overlay. Commit `fuda: profiles, scratchpads and focus overlay`.
