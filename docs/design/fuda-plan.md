# fuda Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A native menu bar app that flips through the windows of a desktop like a deck and places them inside a wallpaper margin.

**Architecture:** `fuda/Sources/Core` holds pure logic (no AppKit, no Accessibility) covered by checks. `fuda/Sources/App` holds input hooks, Accessibility window control and the AppKit UI. Stage Manager does hiding and animation. One input thread only rewrites or swallows events; all window work runs on a serial queue.

**Tech Stack:** Swift 6.4 compiler in Swift 5 language mode, Command Line Tools only, `swiftc` from a shell script, AppKit, ApplicationServices, ServiceManagement, no third-party packages.

**Spec:** [fuda.md](fuda.md)

## Global Constraints

- No Xcode, no third-party dependencies, System Integrity Protection stays on.
- Source in `fuda/`; product `bin/fuda.app` (ignored by Git). Bundle identifier `local.yzkr.fuda`.
- Only Accessibility permission. Never change a macOS setting; report it and link to the page.
- Base margins: left 58, right 58, top 68, bottom 68 pt below the menu bar. Scale 0 to 2.0, default 1.0.
- Wide ratio `1594.0/938.0`, compact ratio `4.0/3.0`. Gap between halves 12 pt. No drag-to-edge snapping.
- Compact by default: `com.apple.Terminal`, `com.mitchellh.ghostty`, `com.apple.systempreferences`, `com.apple.finder`.
- Window rectangles use top-left origin screen coordinates (as Accessibility does).
- Logs hold app names, never window titles.
- Commits stay local on `feature/fuda`; nothing is pushed. Do not commit `macros/restart-focused-app.sh`.

## Review Focus

- First visit to another desktop: its older windows must not be treated as new and reshaped (Task 3).
- Missing, partial or corrupt settings file: defaults apply, the app starts, the bad file is kept as `settings.json.bad` (Task 2).
- A window that refuses the requested size is centered at the size it actually takes (Task 3).
- Changing the margin never moves a window the user moved or resized (Task 3).
- A window closing mid-switch, or only one window: no skip, no stall (Task 1).

## File Structure

| File | Responsibility |
|---|---|
| `fuda/build.sh` | `./fuda/build.sh test` runs checks; `./fuda/build.sh` runs checks, builds, signs `bin/fuda.app` |
| `fuda/Info.plist` | Bundle metadata, `LSUIElement` |
| `fuda/Sources/Core/Deck.swift` | Ordering rules |
| `fuda/Sources/Core/Settings.swift` | Settings model, defaults, load and save |
| `fuda/Sources/Core/Geometry.swift` | Margin area, shapes, halves, edge clamp |
| `fuda/Sources/Core/Placement.swift` | Which windows get which shape |
| `fuda/Sources/Core/Swipe.swift` | Three-finger swipe recognizer |
| `fuda/Sources/App/main.swift` | Startup, permission wait, menu bar |
| `fuda/Sources/App/Input.swift` | Event taps, shortcuts, edge block |
| `fuda/Sources/App/Windows.swift` | Accessibility reads and writes, window observers |
| `fuda/Sources/App/Controller.swift` | Serial queue, deck, placement, window actions |
| `fuda/Sources/App/SettingsWindow.swift` | Five-tab settings window |
| `fuda/Sources/App/SystemChecks.swift` | Read-only macOS setting checks, start at login |
| `fuda/Sources/App/Trackpad.swift` | MultitouchSupport bridge |
| `fuda/Tests/main.swift` | All checks, using `check(_ name: String, _ ok: Bool)`; exits 1 on any failure |

The throwaway test has been removed. Its approach: `.cghidEventTap` taps with `.defaultTap`; the mouse tap only rewrites `event.location`; windows come from each regular app's `kAXWindowsAttribute`; to bring one forward set `kAXMainAttribute`, set the app's `kAXFrontmostAttribute`, then `kAXRaiseAction`; AX messaging timeout 0.25 s.

---

### Task 1: Skeleton, signing, deck and edge block

**Files:** Create `fuda/build.sh`, `fuda/Info.plist`, `Sources/Core/Deck.swift`, `Sources/Core/Geometry.swift`, `Sources/App/{main,Input,Windows,Controller}.swift`, `Tests/main.swift`. Modify `.gitignore` (add `bin/fuda.app/`).

**Interfaces (produces):**
- `merged<T: Equatable>(_ deck: [T], current: [T]) -> [T]`, `broughtToFront(_:_:)`, `swapped(_:)`, `flipped(_:)`
- `clampLeftEdge(_ p: CGPoint, displays: [CGRect], width: CGFloat) -> CGPoint?`
- `struct Window: Equatable { element: AXUIElement; pid: pid_t; bundleID: String; app: String }`, `currentWindows() -> [Window]`, `focusedWindow() -> Window?`, `bringForward(_:)`
- `final class Controller { func swap(); func flip() }`

- [ ] **Step 1: Write the checks and the `test` mode of `build.sh`**

```swift
check("swap", swapped(["A","B","C","D"]) == ["B","A","C","D"])
check("swap twice", swapped(swapped(["A","B","C"])) == ["A","B","C"])
check("flip", flipped(["A","B","C","D"]) == ["B","C","D","A"])
check("one card", swapped(["A"]) == ["A"] && flipped(["A"]) == ["A"])
check("empty", flipped([String]()) == [])
check("closed window drops, new goes back", merged(["B","X","A"], current: ["A","B","C"]) == ["B","A","C"])
check("front", broughtToFront(["A","B","C"], "C") == ["C","A","B"])
let d = CGRect(x: 0, y: 0, width: 1710, height: 1112)
check("edge", clampLeftEdge(CGPoint(x: 0, y: 400), displays: [d], width: 4) == CGPoint(x: 4, y: 400))
check("inside", clampLeftEdge(CGPoint(x: 4, y: 400), displays: [d], width: 4) == nil)
check("neighbour left", clampLeftEdge(CGPoint(x: 1, y: 400), displays: [d, d.offsetBy(dx: -1710, dy: 0)], width: 4) == nil)
```

- [ ] **Step 2:** Run `./fuda/build.sh test`. Expected: compile failure naming `swapped`.
- [ ] **Step 3:** Implement the Core functions. Run again. Expected: all pass, exit 0.
- [ ] **Step 4:** Build the app: mouse tap (rewrite only, no cursor warp), key tap for ⌘Tab, ⇧⌘Tab and ⌃⌘↓ ignoring autorepeat, deck watcher with the 1 s pending-target rule, menu bar item with Pause and Quit. If the pending target no longer exists, clear pending at once. Retry every 2 s until Accessibility is granted. Re-enable taps on `tapDisabled*`.
- [ ] **Step 5:** `build.sh` signs with identity `fuda signing` if `security find-identity -p codesigning` lists it, else ad hoc and prints a warning that permission will reset.
- [ ] **Step 6 (user):** Create the certificate once: Keychain Access → Certificate Assistant → Create a Certificate; name `fuda signing`, Self Signed Root, Code Signing. Grant `bin/fuda.app` Accessibility.
- [ ] **Step 7:** Run `./fuda/build.sh` twice. Expected: second build keeps the permission; swap, flip and edge block work as in the test.
- [ ] **Step 8:** Commit `fuda: deck and edge block` (include the two design files and the README entry).

### Task 2: Settings and shortcuts

**Files:** Create `Sources/Core/Settings.swift`. Modify `Input.swift`, `Tests/main.swift`.

**Interfaces (produces):**
- `enum Action: String, Codable, CaseIterable { swap, flip, leftHalf, rightHalf, reshape, toggleShape }`
- `struct Shortcut: Codable, Equatable { keyCode: Int; command, control, option, shift: Bool }`
- `enum Rule: String, Codable { wide, compact, leave }`
- `struct Settings: Codable, Equatable { shortcuts: [Action: Shortcut]; marginScale: Double; margins: Margins; gap: Double; rules: [String: Rule]; replaceCmdTab, swipe, edgeBlock: Bool; edgeWidth: Double }`, `Settings.defaults`, `static func load(from: URL) -> Settings`, `func save(to: URL) throws`
- `func action(for: Shortcut, in: Settings) -> Action?`, `func conflicts(in: Settings) -> [[Action]]`
- File: `~/Library/Application Support/fuda/settings.json`

Default key codes: swap ⌘48; flip ⌃⌘125; with ⌃⌥: leftHalf 123, rightHalf 124, reshape 36, toggleShape 1. `replaceCmdTab` covers ⌘Tab with and without ⇧.

- [ ] **Step 1: Checks**

```swift
check("missing file", Settings.load(from: tmp("none")) == .defaults)
check("partial file keeps value", load(#"{"marginScale":1.5}"#).marginScale == 1.5)
check("partial file fills rest", load(#"{"marginScale":1.5}"#).gap == 12)
check("corrupt", load("{nope") == .defaults && exists("settings.json.bad"))
check("scale clamped", load(#"{"marginScale":9}"#).marginScale == 2.0)
check("shift cmd tab", action(for: Shortcut(keyCode: 48, command: true, shift: true), in: .defaults) == .swap)
check("no default conflicts", conflicts(in: .defaults).isEmpty)
check("compact defaults", Settings.defaults.rules["com.apple.finder"] == .compact)
```

- [ ] **Step 2:** Run, expect failure. **Step 3:** Implement; decode field by field so one bad value falls back alone. `Shortcut.init` defaults modifiers to false. Run, expect pass.
- [ ] **Step 4:** Key tap dispatches through `action(for:in:)`; unassigned keys pass through. Commit `fuda: settings and shortcuts`.

### Task 3: Margin, shapes and new windows

**Files:** Modify `Geometry.swift`, `Windows.swift`, `Controller.swift`, `Tests/main.swift`. Create `Placement.swift`.

**Interfaces (produces):**
- `struct Margins: Codable, Equatable { left, right, top, bottom: Double }`
- `marginArea(visible: CGRect, margins: Margins, scale: Double) -> CGRect`
- `shapeFrame(_ shape: Rule, visible: CGRect, margins: Margins, scale: Double) -> CGRect`: height = margin area height; width = min(height × ratio, visible width); centered horizontally in `visible`; top = margin area top; values rounded.
- `centered(_ size: CGSize, in area: CGRect) -> CGRect`
- `struct WindowTraits { bundleID: String; standard, resizable, hasFullScreenButton: Bool; title: String }`
- `placement(for: WindowTraits, newlyCreated: Bool, rules: [String: Rule]) -> Rule`: not new, non-standard or fixed size → `.leave`; else an explicit rule; else title `Settings` or `Preferences`, or no full-screen button → `.leave`; else `.wide`.
- `isStillShaped(current: CGRect, applied: CGRect) -> Bool` (each edge within 4 pt)
- `setFrame(_ w: Window, _ r: CGRect) -> CGRect` returns the frame actually obtained.

- [ ] **Step 1: Checks** (`v = CGRect(x: 0, y: 38, width: 1710, height: 1074)`, base margins; sizes compared within 1 pt)

```swift
check("wide 100", size(.wide, 1.0) ≈ (1594, 938)); check("wide 0", size(.wide, 0) ≈ (1710, 1074))
check("wide 200", size(.wide, 2.0) ≈ (1363, 802))
check("compact 100", size(.compact, 1.0) ≈ (1251, 938)); check("compact 0", size(.compact, 0) ≈ (1432, 1074))
check("compact 200", size(.compact, 2.0) ≈ (1069, 802))
check("origin", shapeFrame(.wide, visible: v, margins: base, scale: 1).origin == CGPoint(x: 58, y: 106))
check("old window left", placement(for: zen, newlyCreated: false, rules: [:]) == .leave)
check("new zen", placement(for: zen, newlyCreated: true, rules: [:]) == .wide)
check("dialog", placement(for: dialog, newlyCreated: true, rules: [:]) == .leave)
check("system settings rule beats heuristic", placement(for: systemSettings, newlyCreated: true, rules: Settings.defaults.rules) == .compact)
check("app settings window", placement(for: zenSettings, newlyCreated: true, rules: [:]) == .leave)
check("refused size centered", centered(CGSize(width: 715, height: 938), in: CGRect(x: 58, y: 106, width: 1594, height: 938)).minX == 497.5)
check("moved", !isStillShaped(current: r.offsetBy(dx: 20, dy: 0), applied: r)); check("jitter", isStillShaped(current: r.offsetBy(dx: 2, dy: 0), applied: r))
```

(`≈` and `size` are helpers in the test file.)

- [ ] **Step 2:** Run, expect failure. **Step 3:** Implement. Run, expect pass.
- [ ] **Step 4:** New windows come only from `AXObserver` `kAXWindowCreatedNotification`, one observer per regular app, added on launch and removed on exit. Never infer "new" from the window list. Apply the shape after 150 ms, read back, recenter if the size differs, and reapply once if Stage Manager moved it. Remember the applied frame; on margin change, reshape only windows where `isStillShaped`.
- [ ] **Step 5:** By hand: new Zen is wide; new Ghostty, Finder and System Settings compact; dialogs untouched; visiting another desktop moves nothing. Commit `fuda: shapes and placement`.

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
- [ ] **Step 4:** `reshape` applies the app's rule shape (`.wide` if none or `.leave`) and marks the window shaped; `toggleShape` swaps wide and compact and marks it shaped; halves unmark it. Use the screen containing the window's center. Ignore full-screen windows.
- [ ] **Step 5:** By hand, all four actions stay inside the margin (Rectangle quit). Commit `fuda: window actions`.

### Task 5: Settings window, menu and system checks

**Files:** Create `SettingsWindow.swift`, `SystemChecks.swift`. Modify `main.swift`, `Controller.swift`.

**Interfaces (produces):** `final class SettingsWindowController: NSWindowController { init(settings: Settings, onChange: @escaping (Settings) -> Void) }`; `struct SystemCheck { title: String; ok: Bool; advice: String; settingsURL: URL }`, `systemChecks() -> [SystemCheck]`.

- [ ] **Step 1:** AppKit tabs exactly as the spec lists them: General, Shortcuts, Layout, Apps, Deck. Changes apply and save immediately. Margin slider 0–200% with a percentage label.
- [ ] **Step 2:** Shortcut recorder: record, Esc cancels, clear, reset; list conflicts. Global shortcuts are suspended while recording. A shortcut needs ⌘, ⌃ or ⌥.
- [ ] **Step 3:** Checks (read only): Accessibility; Stage Manager on (`com.apple.WindowManager` `GloballyEnabled`) and strip hidden (`AutoHide`); "show windows from an application" one at a time (confirm the meaning of `AppWindowGroupingBehavior` by toggling it in System Settings before wording it); three-finger vertical swipe off (`TrackpadThreeFingerVertSwipeGesture` = 0); macOS drag-to-edge tiling off; Rectangle not running. Start at login via `SMAppService.mainApp`.
- [ ] **Step 4:** Menu: Settings…, Pause, Quit. Pause disables every tap and observer action.
- [ ] **Step 5:** By hand: each control takes effect and survives relaunch; pause restores ⌘Tab and the left edge. Commit `fuda: settings window`.

### Task 6: Three-finger swipe

**Files:** Create `Swipe.swift`, `Trackpad.swift`. Modify `Controller.swift`, `Tests/main.swift`.

**Interfaces (produces):** `struct SwipeRecognizer { mutating func feed(_ touches: [CGPoint]) -> Bool }` (normalized positions, y up). True once when exactly 3 touches have moved down by ≥ 0.15 on average with vertical travel larger than horizontal; rearms only after all fingers lift.

- [ ] **Step 1: Checks:** three points moving y 0.7 → 0.5 fires once; further movement does not fire again; after `feed([])` it can fire; upward, sideways, two-finger and four-finger movements never fire.
- [ ] **Step 2:** Run, expect failure. **Step 3:** Implement, run, expect pass.
- [ ] **Step 4:** Load MultitouchSupport with `dlopen`; resolve `MTDeviceCreateList`, `MTRegisterContactFrameCallback`, `MTDeviceStart`. Touch records are 96 bytes with normalized x and y as `Float` at offsets 32 and 36; verify by logging one touch before relying on it. Any missing symbol disables the swipe and says so in settings. Restart devices after wake.
- [ ] **Step 5:** By hand: swipe flips once per gesture, also after sleep. Commit `fuda: three-finger swipe`.

### Task 7: Finish

**Files:** Create `fuda/README.md`.

- [ ] **Step 1:** README: build, certificate, permission, macOS settings to change, uninstall.
- [ ] **Step 2:** Run the spec's "Done means" list and record each result.
- [ ] **Step 3:** Tell the user to remove Rectangle's login item.
- [ ] **Step 4:** Commit `fuda: readme`.
