# fuda v2 Implementation Plan

Status: **v1 shipped · v2 plan ready for review** · Updated: 2026-12-11

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build `fuda` v2 on top of the shipped v1 Swift/AppKit app — adding numbered Spatial Slots (`1..9`) & Stage-aware layered Slots with Stage Manager's native 120Hz animations, `⌥1..9` random access, 120Hz Spatial Overview, expanded centered layout modes (zero multi-ratio tiling), proactive Space-switch focus handoff + Named Spaces, Quiet Deck Pill & Focus Curtain, a lean 3-click Accessibility-only menu bar icon (`Left-click` persistent Zen Essential YT/YT Music carousel with auto-wake & 2-finger swipe, `⌥`-click inline menu bar expansion, `Right-click` strictly `fuda` controls), reversible Dock/Desktop suppression, Quiet Hot Corners, cross-display window toss, and Monitor-aware profiles.

**Architecture:** `fuda/Sources/Core` holds pure Swift logic (zero AppKit/AX/Carbon imports) tested via `./fuda/build.sh test`. `fuda/Sources/App` holds Carbon `RegisterEventHotKey`, the single mouse-only `CGEventTap` (`Input`), Accessibility & WindowServer hooks (`Windows`), serial-queue orchestration (`Controller`), AppKit HUDs/popovers, and reversible macOS defaults (`ChromeManager`). `fuda/Sources/Zen` holds the lightweight `.uc.js` Essential-tab media reporter communicating with `fuda` via atomic JSON files under `~/.local/state/fuda/`.

**Tech Stack:** Swift 6.4 compiler in Swift 5 language mode, Xcode Command Line Tools only (no Xcode), `swiftc` driven by `fuda/build.sh`, AppKit, ApplicationServices, Carbon.HIToolbox, CoreGraphics, ServiceManagement, zero third-party packages.

**Spec:** [fuda.md](fuda.md) · **Shared conventions:** [../CONVENTIONS.md](../CONVENTIONS.md) · **Companion backlog:** [../TOMAKE.md](../TOMAKE.md)

## Global Constraints

- Pure Swift/AppKit, Command Line Tools only (no Xcode), zero third-party dependencies, SIP stays ON.
- **Single permission:** Accessibility only — zero Screen Recording permission anywhere.
- **Zero multi-ratio tiling:** keep only v1's simple 50/50 halves (`⌃⌥←` / `⌃⌥→`) alongside the 6 centered shape modes (`wide`, `compact`, `smallWide`, `tall`, `narrow`, `leave`).
- **Stage Manager stays ON** to preserve macOS's native 120Hz GPU animations; native Space slide animations stay untouched.
- **Zero keystroke `CGEventTap`:** all global shortcuts use Carbon `RegisterEventHotKey`; `Input` remains one mouse-only tap (left-edge block, optional bottom-edge Dock block, Quiet Hot Corners, drag detection).
- Bundle ID `local.yzkr.fuda`, signed with persistent `fuda signing` certificate + designated requirement, installed to `~/Applications/fuda.app`.
- Sandbox test/build command: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test` (and `build`).
- Base margins `58/58/68/68` pt, scale `0.0–2.0`, gap `12` pt, safe floor `400 × 300` pt (clamped to `visible`).
- **Privacy in logs:** never log `WindowTraits.title`; use `os.Logger` with `privacy: .public` only for bundle IDs, app names, window IDs, and state transitions.
- **Atomic persistence:** `settings.json` and `~/.local/state/fuda/*.json` always write via sibling temp file + `fsync` + `rename`.
- **Reversibility:** Runtime hooks (`⌘Tab`, taps, menu bar hiding, Focus Curtain) **always** restore on pause, panic (`⌃⌥⌘⌫`), Accessibility revoke, or quit. Defaults-based chrome (Dock & Desktop) persists across normal quit/relaunch and **always** restores on toggle off, panic chord, Preferences "Restore macOS defaults", or `fuda --restore-defaults`.

## Review Focus

1. **v1 → v2 `settings.json` upgrade:** Loading an existing v1 `settings.json` (lacking v2 fields) must preserve every v1 user override (`rules`, `marginScale`, `replaceCmdTab`, `shortcuts`) and fill v2 defaults cleanly without triggering `.bad` rotation (pinned in Task 1).
2. **Layered Slot partial close or stage split:** When one window in a multi-window Layered Slot closes or moves to another Stage, `SlotDeck` must shrink the Slot to its remaining windows at the same `1..9` index rather than dropping the Slot or duplicating a window across two Slots (pinned in Task 2).
3. **Missing/stale `media.json` and rapid Play taps on unloaded Zen tabs:** `MediaModel` must always keep both Zen Essential cards (`YouTube` + `YouTube Music`) present with zero timeout, ignore duplicate `wake` triggers while already `.waking`, and recover seamlessly once live JSON arrives (pinned in Task 6).
4. **Bottom-edge Dock clamp on vertically stacked monitors:** `clampBottomEdge` must return `nil` when another display sits directly below the current display so the pointer crosses the seam unobstructed (pinned in Task 7).
5. **Corner glance false-positives & monitor unplug fallback:** Hovering in a Hot Corner for `< dwellMs` or while dragging must never fire, and unplugging a display with a UUID-pinned `MonitorProfile` must fall back cleanly to the remaining display's profile without reshaping user-moved windows (pinned in Tasks 8 & 9).

---

## Shipped Baseline: Phase 1 (v1 — Completed on `main`)

| Shipped Component | Files | Status |
|---|---|---|
| Core deck, geometry, placement, settings, swipe (92 Core checks) | `fuda/Sources/Core/{Deck,Geometry,Placement,Settings,Swipe}.swift`, `fuda/Tests/main.swift` | Shipped |
| WindowServer `⌘Tab` MRU suppression + Carbon `RegisterEventHotKey` + mouse-only tap | `fuda/Sources/App/{Input,Trackpad}.swift` | Shipped |
| Filtered AX + self-process AppKit fast path, `Controller`, Preferences, icons, CI | `fuda/Sources/App/{Windows,Controller,State,SettingsWindow,SystemChecks,Icon,main}.swift` | Shipped |
| Trusted `fuda signing` cert & `~/Applications/fuda.app` install + `autosaveName` | `fuda/build.sh`, `fuda/Info.plist`, `fuda/README.md` | Shipped |

---

## v2 File Map

| File | Action | Responsibility |
|---|---|---|
| `fuda/Sources/Core/Geometry.swift` | Modify | `ShapeProportions`, 6-mode `shapeFrame`, `clampBottomEdge`, `adjacentDisplay` |
| `fuda/Sources/Core/Settings.swift` | Modify | Extended `Rule`, `Action`, `ShapeProportions`, `SpaceSettings`, `ChromeSettings`, `HotCornerConfig`, `MonitorProfile`, `SavedDefaults` |
| `fuda/Sources/Core/Slots.swift` | Create | Pure numbered `Slot<ID>` (`1..9`), Layered Slot grouping, `SlotDeck<ID>` per-Space operations |
| `fuda/Sources/Core/MediaModel.swift` | Create | Pure persistent Zen YT / YT Music + native player carousel state, zero timeout, `wake` dedupe, swipe index |
| `fuda/Sources/Core/HotCorners.swift` | Create | Pure dwell-gated `HotCornerTracker` state machine |
| `fuda/Sources/Core/Profiles.swift` | Create | Pure display UUID → `MonitorProfile` resolver & global menu-bar visibility policy |
| `fuda/Sources/App/Windows.swift` | Modify | On-screen Stage group detection, CGS Space ID lookup, proactive Space-switch focus promotion, cross-display move, Stage layering helper |
| `fuda/Sources/App/State.swift` | Modify | Cached `DisplayDescriptor` (UUID + `isBuiltIn`), `activeSpaceKey`, `curtainActive`, `menuBarExpanded` |
| `fuda/Sources/App/Controller.swift` | Modify | Per-Space `SlotDeck`, `⌥1..9`, `⌃⌥S` multi-mode cycle, proactive Space focus, Focus Curtain / Overview / Deck Pill hooks, toss, profiles |
| `fuda/Sources/App/OverviewPanel.swift` | Create | 120Hz CoreAnimation frosted-glass Spatial Overview HUD (`1–9`/click jump, drag reorder, `Esc`/outside dismiss) |
| `fuda/Sources/App/Atmosphere.swift` | Create | Click-through Quiet Deck Pill (switch + Space arrival) and Focus Curtain backdrop ordered behind active Slot |
| `fuda/Sources/App/MenuBarController.swift` | Create | Lean 3-click menu bar icon (`Left` carousel, `⌥`-click inline spacer expansion + health check, `Right` `fuda`-only menu) |
| `fuda/Sources/App/MediaBridge.swift` | Create | `kqueue` watcher on `~/.local/state/fuda/media.json`, atomic command writer, lightweight Apple Music / Spotify adapters |
| `fuda/Sources/App/MediaPopover.swift` | Create | Frosted-glass Persistent Multi-Media Carousel `NSPanel` (adaptive video/music cards, blurred art, scrub, "Waking…", 2-finger swipe) |
| `fuda/Sources/Zen/fuda-media-bridge.uc.js` | Create | Lightweight Zen Browser Essential-tab reporter & wake/reload command executor |
| `fuda/Sources/App/ChromeManager.swift` | Create | Reversible Dock & Desktop suppression (`savedDefaults`, `--restore-defaults`, panic rollback) |
| `fuda/Sources/App/Input.swift` | Modify | Add bottom-edge Dock clamp & dwell-gated Quiet Hot Corners to existing mouse tap; register v2 Carbon hotkeys |
| `fuda/Sources/App/SettingsWindow.swift` | Modify | 6-tab AppKit Preferences (`General`, `Shortcuts`, `Layout & Profiles`, `Apps`, `Spaces & Slots`, `Chrome`) |
| `fuda/Sources/App/main.swift` | Modify | `--restore-defaults` CLI flag, lifecycle wiring for v2 controllers, full panic/pause/quit/revoke restore |
| `fuda/Tests/main.swift` | Modify | Core unit checks for every v2 pure module and Review Focus edge case |

---

## Phase 2.1 — Spatial Slots, Overview, Layout Modes & Atmosphere

### Task 1: Expanded Layout Modes (`smallWide`, `tall`, `narrow`) & v2 Settings Schema

**Files:**
- Modify: `fuda/Sources/Core/Geometry.swift`
- Modify: `fuda/Sources/Core/Settings.swift`
- Modify: `fuda/Sources/App/Controller.swift`
- Modify: `fuda/Tests/main.swift`

**Interfaces:**
- Consumes: existing `marginArea`, `centered`, `Margins`, `Settings` field-by-field `Codable` pattern.
- Produces:
  - `enum Rule: String, Codable, CaseIterable { case wide, compact, smallWide, tall, narrow, leave }`
  - `struct ShapeProportions: Codable, Equatable { var smallWideScale: Double = 0.75; var tallWidthFraction: Double = 0.32; var narrowHeightFraction: Double = 0.42 }`
  - `func shapeFrame(_ shape: Rule, visible: CGRect, margins: Margins, scale: Double, proportions: ShapeProportions = .init()) -> CGRect`
  - `func nextCycleShape(after current: Rule, cycleModes: [Rule]) -> Rule`
  - `Action` extended with `slot1`…`slot9`, `spatialOverview`, `layerIntoSlot`, `toggleCurtain`, `tossLeft`, `tossRight` (defaults: `slot1..9` = `⌥` + keyCodes `[18, 19, 20, 21, 23, 22, 26, 28, 25]`; `tossLeft` = `⌃⌥⌘123`; `tossRight` = `⌃⌥⌘124`; `spatialOverview`, `layerIntoSlot`, `toggleCurtain` = `nil` until user assigns them).
  - `Settings` extended with `proportions: ShapeProportions` and `cycleModes: [Rule]` (default `[.wide, .compact, .smallWide, .tall, .narrow]`). Subsystem-specific settings (`spaceNames`, `chrome`, `savedDefaults`, `hotCorners`, `profiles`) are added incrementally in Tasks 3, 4, 5, 7, 8, and 9 using the same field-by-field decoding pattern so every task compiles standalone.

- [ ] **Step 1: Write failing Core checks in `fuda/Tests/main.swift`**

```swift
// Expanded layout modes on v = CGRect(x: 0, y: 38, width: 1710, height: 1074), base margins, scale 1.0:
let sw = shapeFrame(.smallWide, visible: v, margins: base, scale: 1.0)
check("smallWide 100 size", abs(sw.width - 1196) <= 1 && abs(sw.height - 704) <= 1)
check("smallWide centered", abs(sw.midX - 855) <= 1 && abs(sw.midY - 575) <= 1)
let tl = shapeFrame(.tall, visible: v, margins: base, scale: 1.0)
check("tall 100 size", abs(tl.width - 510) <= 2 && abs(tl.height - 938) <= 1)
let nw = shapeFrame(.narrow, visible: v, margins: base, scale: 1.0)
check("narrow 100 size", abs(nw.width - 1594) <= 1 && abs(nw.height - 394) <= 2)
// Floor enforcement on cramped display:
let crampedTall = shapeFrame(.tall, visible: CGRect(x: 0, y: 38, width: 900, height: 700), margins: base, scale: 1.0)
check("tall min width floor", crampedTall.width >= 400)
let crampedNarrow = shapeFrame(.narrow, visible: CGRect(x: 0, y: 38, width: 900, height: 700), margins: base, scale: 1.0)
check("narrow min height floor", crampedNarrow.height >= 300)
// Mode cycle:
check("cycle order", nextCycleShape(after: .compact, cycleModes: [.wide, .compact, .smallWide]) == .smallWide)
check("cycle wrap", nextCycleShape(after: .smallWide, cycleModes: [.wide, .compact, .smallWide]) == .wide)
check("cycle fallback when empty", nextCycleShape(after: .wide, cycleModes: []) == .compact)
// Review Focus #1: v1 settings.json upgrades cleanly without rotating to .bad
let v1JSON = #"{"marginScale":1.25,"replaceCmdTab":true,"rules":{"com.apple.finder":"compact"}}"#
let upgraded = loadSettings(fromString: v1JSON)
check("v1 upgrade keeps scale", upgraded.marginScale == 1.25)
check("v1 upgrade keeps rules", upgraded.rules["com.apple.finder"] == .compact)
check("v1 upgrade fills v2 defaults", upgraded.proportions == ShapeProportions() && upgraded.cycleModes.count == 5)
check("v1 upgrade no bad file", !badFileExists)
check("no default v2 shortcut conflicts", conflicts(in: .defaults).isEmpty)
```

- [ ] **Step 2: Run Core tests to confirm failure**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test`
  Expected: compile error naming `.smallWide` / `nextCycleShape`.

- [ ] **Step 3: Implement `ShapeProportions`, 6-mode `shapeFrame`, `nextCycleShape`, and v2 `Settings` schema**
  - In `Geometry.swift`: `.smallWide` computes `wide` size scaled by `proportions.smallWideScale` (clamped `0.4...0.95`), `.tall` uses full `area.height` and `max(min(minWindow.width, area.width), (area.width * tallWidthFraction).rounded())`, `.narrow` uses full `area.width` and `max(min(minWindow.height, area.height), (area.height * narrowHeightFraction).rounded())`. All centered inside `area` in whole points; never overflows `area`.
  - In `Settings.swift`: decode `proportions` and `cycleModes` independently with finite/bounds clamping; update `layoutChanged(from:)` to include `proportions`.
  - In `Controller.swift`: update `.toggleShape` to use `nextCycleShape(after:cycleModes:)`, and leave stub no-op cases in `perform(_:)` for the new v2 `Action` cases wired in Tasks 2, 4, and 8.

- [ ] **Step 4: Run Core tests and build to verify pass**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test && CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh build`
  Expected: all Core checks PASS, exit 0, zero compiler warnings.

- [ ] **Step 5: Commit**
  ```bash
  git add fuda/Sources/Core/Geometry.swift fuda/Sources/Core/Settings.swift fuda/Sources/App/Controller.swift fuda/Tests/main.swift
  git commit -m "feat(fuda): add smallWide/tall/narrow layout modes and v2 settings schema"
  ```

---

### Task 2: Spatial Slots (`1..9`), Layered Stage-Group Detection & Programmatic Layering Spike

**Files:**
- Create: `fuda/Sources/Core/Slots.swift`
- Modify: `fuda/Sources/App/Windows.swift`
- Modify: `fuda/Sources/App/Controller.swift`
- Modify: `fuda/Sources/App/Input.swift`
- Modify: `fuda/Tests/main.swift`

**Interfaces:**
- Consumes: `Action.slot1..slot9`, `Action.layerIntoSlot`, `currentWindows()`, `bringForward(_:)`.
- Produces:
  - `struct Slot<ID: Hashable>: Equatable { var windows: [ID]; var lead: ID { windows[0] } }`
  - `struct SlotDeck<ID: Hashable>: Equatable`:
    - `var slots: [Slot<ID>]` (stable 1-based positions `1...slots.count` so `⌥1` always hits Slot 1 while `⌘Tab` bounces between last two active Slots and `⌥Tab` flips in order)
    - `var activeSlotNumber: Int? { get }` (1-based index of the currently active Slot, or `nil` when empty)
    - `mutating func reconcile(current: [ID], onScreenGroup: [ID], front: ID?)`
    - `mutating func swap() -> Slot<ID>?` (2-Slot bounce between current and previous active Slot, keeping Slot indices `1..9` invariant!)
    - `mutating func flip() -> Slot<ID>?` / `mutating func reverseFlip() -> Slot<ID>?`
    - `mutating func jump(to number: Int) -> Slot<ID>?` (`1...9`)
    - `mutating func reorder(from: Int, to: Int)`
    - `mutating func pruneClosed(live: Set<ID>)`
  - `Windows.swift`: `func onScreenStandardWindowIDs() -> [CGWindowID]` (layer-0, non-minimized, non-desktop windows currently on screen in front-to-back z-order), `func bringSlotForward(_ windows: [Window])`, and `func spikeStageLayering(window: Window) -> Bool` (spike result documented in code).

- [ ] **Step 1: Write failing Core checks for `SlotDeck` in `fuda/Tests/main.swift`**

```swift
var sd = SlotDeck<Int>()
sd.reconcile(current: [10, 20, 30], onScreenGroup: [10], front: 10)
check("initial 3 slots", sd.slots.count == 3 && sd.activeSlotNumber == 1)
check("jump to 3 keeps indices stable", sd.jump(to: 3)?.lead == 30 && sd.activeSlotNumber == 3 && sd.slots[0].lead == 10)
check("swap bounces 3 <-> 1", sd.swap()?.lead == 10 && sd.activeSlotNumber == 1 && sd.swap()?.lead == 30)
check("flip advances 3 -> 1 -> 2", sd.flip()?.lead == 10 && sd.flip()?.lead == 20)
check("reverseFlip steps 2 -> 1 -> 3", sd.reverseFlip()?.lead == 10 && sd.reverseFlip()?.lead == 30)
// Native Stage Manager layered group detection (windows 10 & 20 visible on screen together):
sd.reconcile(current: [10, 20, 30], onScreenGroup: [10, 20], front: 10)
check("co-visible windows merge into one layered slot", sd.slots.count == 2 && sd.slots[0].windows == [10, 20])
// Review Focus #2: partial close shrinks layered slot without dropping index or duplicating:
sd.reconcile(current: [20, 30], onScreenGroup: [20], front: 20)
check("partial close preserves slot 1", sd.slots.count == 2 && sd.slots[0].windows == [20] && sd.slots[1].windows == [30])
// Reorder:
sd.reorder(from: 2, to: 1)
check("reorder swaps slot numbers", sd.slots[0].windows == [30] && sd.slots[1].windows == [20])
// Out-of-range jump returns nil safely:
check("jump out of bounds", sd.jump(to: 9) == nil)
```

- [ ] **Step 2: Run Core tests to confirm failure**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test`
  Expected: compile error naming `SlotDeck`.

- [ ] **Step 3: Implement `SlotDeck` in `fuda/Sources/Core/Slots.swift`**
  - Keep Slot numbers `1..N` stable (so `⌥1` stays on Slot 1 even after `⌘Tab` bouncing or `⌥Tab` flipping); track `activeIndex` and `previousIndex` for immediate 2-Slot `swap()`.
  - When `onScreenGroup.count > 1` (Stage Manager showing multiple standard windows together on screen), merge those IDs into the active Slot and remove them from any other Slot (dropping any Slot that becomes empty) without duplicating IDs.

- [ ] **Step 4: Run Core tests to confirm pass**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test`
  Expected: PASS, exit 0.

- [ ] **Step 5: Run focused macOS 27 programmatic Stage Manager layering spike**
  - Test in a small scratch script under the conversation's `scratch/` directory whether SIP-on macOS 27 accepts a clean programmatic trigger (Shift-click via `CGEvent` on Dock tile / AX `kAXShowMenuAction` / `WindowManager` AX action) to add a second app to the active Stage Manager stage.
  - If reliable without cursor warping or fragile pixel assumptions, implement `layerWindowIntoCurrentStage(_:)` in `Windows.swift`; otherwise keep `layerIntoSlot` gracefully no-op/logged while guaranteeing native Shift-click Stage groups are auto-detected and managed by `SlotDeck`.

- [ ] **Step 6: Wire `SlotDeck`, `onScreenStandardWindowIDs()`, and Carbon `⌥1..9` into `Controller.swift` & `Input.swift`**
  - Replace flat `deck: [CGWindowID]` in `Controller` with `slotsBySpace: [String: SlotDeck<CGWindowID>]`.
  - When jumping to or flipping to a Layered Slot, raise its lead window (Stage Manager brings the grouped stage forward as one unit; verify all group windows activate cleanly).

- [ ] **Step 7: Build, install & manual verification**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test && ./fuda/build.sh install`
  Verify by hand: `⌥1..3` jumps directly with Stage Manager's 120Hz animation; `⌘Tab` bounces between last two Slots while Slot numbers stay fixed; Shift-clicking a second app into Stage Manager merges both into one Slot that flips as a single unit.

- [ ] **Step 8: Commit**
  ```bash
  git add fuda/Sources/Core/Slots.swift fuda/Sources/App/Windows.swift fuda/Sources/App/Controller.swift fuda/Sources/App/Input.swift fuda/Tests/main.swift
  git commit -m "feat(fuda): add Spatial Slots (1..9) and Stage Manager layered slot detection"
  ```

---

### Task 3: Proactive Space-Switch Focus Handoff & Named Spaces

**Files:**
- Modify: `fuda/Sources/Core/Slots.swift`
- Modify: `fuda/Sources/Core/Settings.swift`
- Modify: `fuda/Sources/App/Windows.swift`
- Modify: `fuda/Sources/App/State.swift`
- Modify: `fuda/Sources/App/Controller.swift`
- Modify: `fuda/Tests/main.swift`

**Interfaces:**
- Consumes: `slotsBySpace` from Task 2.
- Produces:
  - `Settings` extended with `spaceNames: [String: String] = [:]` and `proactiveSpaceFocus: Bool = true` (field-by-field decoded).
  - `struct SpaceIdentity: Equatable { let id: String; let index: Int }` (in `Slots.swift`)
  - `func spaceDisplayLabel(for space: SpaceIdentity, names: [String: String]) -> String` (in `Slots.swift`: returns `"\(space.index) · \(trimmed)"` if named and non-empty, else `"Space \(space.index)"`)
  - `func activeSpaceIdentity() -> SpaceIdentity` (in `Windows.swift`: dynamic `dlsym` lookup of `CGSMainConnectionID` + `CGSCopyManagedDisplaySpaces` / `CGSGetActiveSpace`; falls back to `SpaceIdentity(id: "default", index: 1)` if symbols are unavailable)
  - `func promoteFocus(_ w: Window)` in `Windows.swift` (sets `kAXFrontmostAttribute`, calls `app.activate()`, and `kAXRaiseAction` on the window element)
  - `Notification.Name.fudaSpaceChanged` posted on main thread with active `SpaceIdentity` and display label.

- [ ] **Step 1: Write failing Core checks for Named Spaces label formatting in `fuda/Tests/main.swift`**

```swift
check("named space label", spaceDisplayLabel(for: SpaceIdentity(id: "s1", index: 1), names: ["s1": "Main"]) == "1 · Main")
check("unnamed space label", spaceDisplayLabel(for: SpaceIdentity(id: "s2", index: 2), names: ["s1": "Main"]) == "Space 2")
check("blank name falls back", spaceDisplayLabel(for: SpaceIdentity(id: "s2", index: 2), names: ["s2": "   "]) == "Space 2")
```

- [ ] **Step 2: Run Core tests to confirm failure**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test`
  Expected: compile error naming `spaceDisplayLabel`.

- [ ] **Step 3: Implement `spaceDisplayLabel`, dynamic CGS Space ID lookup, and proactive focus handoff**
  - On `NSWorkspace.activeSpaceDidChangeNotification` (`Controller.spaceChanged()`):
    1. Resolve `activeSpaceIdentity()`, store in `Guards.shared.activeSpace`.
    2. Switch active `SlotDeck` to `slotsBySpace[space.id]`.
    3. If `settings.proactiveSpaceFocus && Guards.shared.canAct && !mouseButtonDown()` and the destination Space has a remembered lead window (still live on the current desktop), call `promoteFocus(lead)` immediately (plus one short `0.08 s` verification pass if macOS hasn't finished accepting key focus yet — skipped immediately if user clicked or dragged).
    4. Post `.fudaSpaceChanged` so menu bar and Deck Pill update.

- [ ] **Step 4: Run tests, build, install & verify Space-switch responsiveness by hand**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test && ./fuda/build.sh install`
  Verify by hand: switching between Desktop 1 and Desktop 2 keeps macOS's native slide animation intact, accepts keyboard typing immediately upon landing, and preserves independent Slot orders per Space.

- [ ] **Step 5: Commit**
  ```bash
  git add fuda/Sources/Core/Slots.swift fuda/Sources/App/Windows.swift fuda/Sources/App/State.swift fuda/Sources/App/Controller.swift fuda/Tests/main.swift
  git commit -m "feat(fuda): add proactive Space-switch focus handoff and Named Spaces"
  ```

---

### Task 4: 120Hz Spatial Overview, Quiet Deck Pill & Focus Curtain

**Files:**
- Create: `fuda/Sources/App/OverviewPanel.swift`
- Create: `fuda/Sources/App/Atmosphere.swift`
- Modify: `fuda/Sources/Core/Settings.swift`
- Modify: `fuda/Sources/App/Controller.swift`
- Modify: `fuda/Sources/App/main.swift`

**Interfaces:**
- Consumes: `SlotDeck` snapshots, `spaceDisplayLabel`, `Window` app icons (`NSRunningApplication.icon`).
- Produces:
  - `Settings` extended with `deckPillEnabled: Bool = true` and `curtainDimAlpha: Double = 0.38` (clamped `0.1...0.85`).
  - `struct SlotSnapshot { let number: Int; let leadID: CGWindowID; let apps: [(name: String, bundleID: String, pid: pid_t)]; let isActive: Bool }`
  - `final class SpatialOverviewController`: `func toggle(spaceLabel: String, slots: [SlotSnapshot], onJump: @escaping (Int) -> Void, onReorder: @escaping (Int, Int) -> Void)` and `func dismiss()`
  - `final class DeckPillController`: `func flash(spaceLabel: String?, slots: [SlotSnapshot], duration: TimeInterval)` and `func hide()`
  - `final class FocusCurtainController`: `var enabled: Bool`, `func sync(behindWindowID: CGWindowID?, onDisplay frame: CGRect?, alpha: Double, fullscreen: Bool, paused: Bool)`, `func hide()`

- [ ] **Step 1: Implement `SpatialOverviewController` in `fuda/Sources/App/OverviewPanel.swift`**
  - Borderless frosted-glass `NSPanel` (`NSVisualEffectView` `.hudWindow` / `.popover`, layer-backed with CoreAnimation spring fade/scale at native display refresh rate, `collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]`, `level = .floating`).
  - Header shows `spaceDisplayLabel`; body shows numbered Slot cards `1..9` with app icons and layered badge stack when `apps.count > 1`.
  - Key handling: `1–9` jumps straight to that Slot and dismisses; `Esc` or click outside dismisses; click card jumps; drag card onto another card calls `onReorder(from, to)`.

- [ ] **Step 2: Implement `DeckPillController` and `FocusCurtainController` in `fuda/Sources/App/Atmosphere.swift`**
  - **Quiet Deck Pill:** `NSPanel` with `ignoresMouseEvents = true`, `level = .statusBar`, compact bottom-center or top-center frosted capsule showing `1 Zen · 2 Ghostty · 3 Antigravity` (active Slot highlighted), auto-fades after `0.85 s`. Never steals key focus.
  - **Focus Curtain:** Full-display borderless `NSPanel` (`ignoresMouseEvents = true`, `NSVisualEffectView` subtle blur + translucent black tint scaled by `curtainDimAlpha`). Positioned using `panel.order(.below, relativeTo: Int(lowestActiveSlotWindowID))` so **only** the active Slot's windows sit cleanly above it. Automatically hides whenever `fullscreen || paused || !enabled || behindWindowID == nil`.

- [ ] **Step 3: Wire Overview, Deck Pill, and Focus Curtain into `Controller.swift` & `main.swift`**
  - Trigger `DeckPillController.flash(...)` on `swap`/`flip`/`reverseFlip`/`jump` (when `deckPillEnabled`) and Space change.
  - Trigger `FocusCurtainController.sync(...)` on focus change, Space change, Slot switch, pause, panic reset, and fullscreen change.
  - Wire `.spatialOverview` and `.toggleCurtain` actions in `Controller.perform(_:)`.
  - Guarantee `FocusCurtainController.hide()`, `DeckPillController.hide()`, and `SpatialOverviewController.dismiss()` run on pause, panic reset, Accessibility revoke, and `applicationWillTerminate`.

- [ ] **Step 4: Build, install & verify visually by hand**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test && ./fuda/build.sh install`
  Verify by hand: Spatial Overview opens smoothly, `1–9` jumps immediately, drag-reorder persists; Deck Pill is non-intrusive and click-through; Focus Curtain dims cleanly behind *only* the active Slot and vanishes instantly on panic chord (`⌃⌥⌘⌫`) or native fullscreen.

- [ ] **Step 5: Commit**
  ```bash
  git add fuda/Sources/App/OverviewPanel.swift fuda/Sources/App/Atmosphere.swift fuda/Sources/App/Controller.swift fuda/Sources/App/main.swift
  git commit -m "feat(fuda): add 120Hz Spatial Overview, Quiet Deck Pill and Focus Curtain"
  ```

---

## Phase 2.2 — Lean 3-Click Menu Bar Icon (100% Accessibility-Only)

### Task 5: Lean 3-Click Menu Bar Anchor & `⌥`-Click Inline Menu Bar Expansion

**Files:**
- Create: `fuda/Sources/App/MenuBarController.swift`
- Modify: `fuda/Sources/App/main.swift`
- Modify: `fuda/Sources/Core/Settings.swift`
- Modify: `fuda/Tests/main.swift`

**Interfaces:**
- Consumes: `FudaIcon.menuBar(state:)`, `Guards.shared`.
- Produces:
  - `struct ChromeSettings: Codable, Equatable { var menuBarHidingEnabled: Bool = true; var menuBarAutoCollapseSeconds: Int = 0; var hideDock: Bool = false; var hideDesktopIcons: Bool = false }` added to `Settings` as `var chrome = ChromeSettings()` (in `Settings.swift`)
  - `enum MenuBarClickKind: Equatable { case left, optionClick, right }` and `func classifyMenuBarClick(buttonNumber: Int, isRightEvent: Bool, optionPressed: Bool) -> MenuBarClickKind` (in `fuda/Sources/Core/Settings.swift`)
  - `final class MenuBarController`:
    - Owns anchor `NSStatusItem` (`autosaveName = "local.yzkr.fuda.status"`) positioned strictly to the **right** of spacer `NSStatusItem` (`autosaveName = "local.yzkr.fuda.spacer"`).
    - `var onLeftClick: (() -> Void)?`, `var onOpenOverview: (() -> Void)?`, `var onToggleCurtain: (() -> Void)?`, `var onToggleDock: (() -> Void)?`, `var onToggleDesktop: (() -> Void)?`, `var onSelectProfile: ((String) -> Void)?`, `var onOpenSettings: (() -> Void)?`, `var onTogglePause: (() -> Void)?`, `var onGrantAccess: (() -> Void)?`, `var onQuit: (() -> Void)?`
    - `func setExpanded(_ expanded: Bool)` (sets spacer `length` to `10_000` when collapsed, `0` / `NSStatusItem.squareLength` separator when expanded; resets optional auto-collapse timer)
    - `func verifySpacerHealth() -> Bool` (checks spacer item screen x-coordinate sits left of anchor `fuda` icon; if macOS broke ordering or spacer collapsed `fuda`, auto-expands spacer, disables hiding, and surfaces a diagnostic note in Preferences)
    - `func restoreAllVisible()` (called unconditionally on Pause, Panic, Accessibility revoke, and Quit)
    - `func sync(state: FudaIcon.MenuBarState, spaceLabel: String, curtainOn: Bool, dockHidden: Bool, desktopHidden: Bool, activeProfileName: String, profileNames: [String])`

- [ ] **Step 1: Write failing Core checks for click classification and hiding policy in `fuda/Tests/main.swift`**

```swift
check("plain left click", classifyMenuBarClick(buttonNumber: 0, isRightEvent: false, optionPressed: false) == .left)
check("option left click", classifyMenuBarClick(buttonNumber: 0, isRightEvent: false, optionPressed: true) == .optionClick)
check("right click", classifyMenuBarClick(buttonNumber: 1, isRightEvent: true, optionPressed: false) == .right)
check("option right click still right", classifyMenuBarClick(buttonNumber: 1, isRightEvent: true, optionPressed: true) == .right)
```

- [ ] **Step 2: Run Core tests to confirm failure**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test`
  Expected: compile error naming `classifyMenuBarClick`.

- [ ] **Step 3: Implement `MenuBarController` and migrate `main.swift` off raw `status.menu`**
  - Attach `button.sendAction(on: [.leftMouseUp, .rightMouseUp])` and dispatch via `classifyMenuBarClick`.
  - On `.right`: pop up the strictly `fuda`-scoped `NSMenu` (Status + active Space room label, `Spatial Overview…`, `Focus Curtain` toggle, `Dock suppression` toggle, `Desktop icons` toggle, `Monitor Profile` submenu, `Preferences…`, `Grant Accessibility…` if untrusted, `Pause / Resume fuda`, `Quit fuda` — **zero Control Center widgets**).
  - On `.optionClick`: toggle inline expansion (`setExpanded(!expanded)`); because icons expand inline on the real macOS menu bar, clicking any expanded icon opens its native dropdown straight downward with zero overlap and stays open until next `⌥`-click (or optional idle timeout).
  - On `.left`: invoke `onLeftClick?()` (wired to `MediaPopover` in Task 6; temporary benign no-op or status toast until Task 6).
  - Ensure `restoreAllVisible()` runs on Pause, Panic, Accessibility revoke, and Quit.

- [ ] **Step 4: Build, install & verify by hand (with Hidden Bar quit)**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test && ./fuda/build.sh install`
  Verify by hand: `fuda` icon never hides itself; `⌥`-click expands/collapses icons to its left cleanly; clicking any expanded app opens its native dropdown straight down; right-click opens strictly `fuda`'s lean menu; quitting or panic chord immediately reveals all hidden icons.

- [ ] **Step 5: Commit**
  ```bash
  git add fuda/Sources/App/MenuBarController.swift fuda/Sources/App/main.swift fuda/Sources/Core/Settings.swift fuda/Tests/main.swift
  git commit -m "feat(fuda): add lean 3-click menu bar anchor and Option-click inline expansion"
  ```

---

### Task 6: Persistent Multi-Media Carousel (`MediaModel`, `MediaBridge`, Zen `.uc.js` Helper & `MediaPopover`)

**Files:**
- Create: `fuda/Sources/Core/MediaModel.swift`
- Create: `fuda/Sources/App/MediaBridge.swift`
- Create: `fuda/Sources/App/MediaPopover.swift`
- Create: `fuda/Sources/Zen/fuda-media-bridge.uc.js`
- Modify: `fuda/Sources/App/MenuBarController.swift`
- Modify: `fuda/Sources/App/main.swift`
- Modify: `fuda/Tests/main.swift`

**Interfaces:**
- Consumes: `MenuBarController.onLeftClick`, atomic state path `~/.local/state/fuda/media.json` and command path `~/.local/state/fuda/command.json`.
- Produces:
  - `enum MediaKind: String, Codable { case video, music }`
  - `enum MediaStatus: String, Codable { case playing, paused, unloaded, waking, idle }`
  - `enum MediaSource: String, Codable { case zenYouTube, zenYouTubeMusic, appleMusic, spotify }`
  - `struct MediaCard: Codable, Equatable`: `source`, `kind`, `status`, `title`, `subtitle`, `artworkURL: String?`, `positionSec: Double`, `durationSec: Double`, `tabURL: String?`
  - `struct MediaCarousel: Equatable`:
    - `static var initial: MediaCarousel` (seeded with `.zenYouTube` and `.zenYouTubeMusic` in `.unloaded` state)
    - `static func decodeBridgePayload(_ data: Data) -> [MediaCard]` (returns `[]` on invalid JSON without throwing)
    - `var cards: [MediaCard]` (always contains `.zenYouTube` and `.zenYouTubeMusic` in stable slots `[0, 1]` with zero timeout, plus any active native `.appleMusic`/`.spotify` cards)
    - `var selectedIndex: Int`
    - `mutating func merge(zenCards: [MediaCard], nativeCards: [MediaCard])`
    - `mutating func swipe(deltaX: Double) -> Bool` (moves `selectedIndex` left/right with threshold, returns true on card change)
    - `mutating func requestPlayOrWake(at index: Int) -> MediaCommand?` (if `.unloaded`, transitions card to `.waking` and returns `.wake`; if already `.waking`, returns `nil` to prevent duplicate reload storms; otherwise returns `.playPause`)
  - `struct MediaCommand: Codable, Equatable`: `id: String`, `source: MediaSource`, `action: String` (`"playPause"`, `"next"`, `"prev"`, `"seek"`, `"focus"`, `"wake"`), `seekSec: Double?`, `timestamp: Double`
  - `final class MediaBridge`: watches `~/.local/state/fuda/media.json` via `DispatchSourceFileSystemObject` (`kqueue`), polls running Music/Spotify via lightweight AppleScript only while popover is open or active, writes atomic `~/.local/state/fuda/command.json`, notifies `MediaPopover`.
  - `final class MediaPopoverController`: frosted-glass `NSPanel` anchored below `fuda`'s status button; renders adaptive YouTube Mini-Player vs. Music Player card with blurred/dimmed artwork, prev/play-pause/next, progress scrubber, click-to-focus, "Waking…" spinner for unloaded Zen Essential tabs, two-finger horizontal scroll/swipe gesture (`scrollWheel` with momentum/phase debounce), and quiet page dots.

- [ ] **Step 1: Write failing Core checks in `fuda/Tests/main.swift`**

```swift
var c = MediaCarousel.initial
check("always has 2 Zen Essential cards", c.cards.map(\.source) == [.zenYouTube, .zenYouTubeMusic])
check("initial unloaded status", c.cards[0].status == .unloaded && c.cards[1].status == .unloaded)
// Review Focus #3: unloaded tap emits .wake once; second tap while .waking is ignored:
let cmd1 = c.requestPlayOrWake(at: 0)
check("wake emitted for unloaded YT", cmd1?.action == "wake" && cmd1?.source == .zenYouTube && c.cards[0].status == .waking)
check("duplicate tap while waking suppressed", c.requestPlayOrWake(at: 0) == nil)
// Live JSON arrival clears waking state and appends active native player:
let ytLive = MediaCard(source: .zenYouTube, kind: .video, status: .playing, title: "Demo", subtitle: "Channel", artworkURL: nil, positionSec: 12, durationSec: 120, tabURL: nil)
let amLive = MediaCard(source: .appleMusic, kind: .music, status: .playing, title: "Track", subtitle: "Artist", artworkURL: nil, positionSec: 5, durationSec: 200, tabURL: nil)
c.merge(zenCards: [ytLive], nativeCards: [amLive])
check("merge updates YT, preserves YT Music, appends Apple Music", c.cards.count == 3 && c.cards[0].status == .playing && c.cards[1].source == .zenYouTubeMusic && c.cards[2].source == .appleMusic)
// Missing/corrupt media.json decode falls back cleanly to persistent Essential cards:
check("corrupt json safe fallback", MediaCarousel.decodeBridgePayload(Data("{bad".utf8)).isEmpty)
// Horizontal swipe:
check("swipe next", c.swipe(deltaX: -40) && c.selectedIndex == 1)
check("swipe prev", c.swipe(deltaX: 40) && c.selectedIndex == 0)
```

- [ ] **Step 2: Run Core tests to confirm failure**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test`
  Expected: compile error naming `MediaCarousel`.

- [ ] **Step 3: Implement `MediaModel.swift` and run Core tests**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test`
  Expected: PASS, exit 0.

- [ ] **Step 4: Implement `MediaBridge.swift`, `MediaPopover.swift`, and `fuda/Sources/Zen/fuda-media-bridge.uc.js`**
  - `fuda-media-bridge.uc.js`: locates Zen Essential tabs matching `youtube.com` (video) and `music.youtube.com` (music), reports `.unloaded` when discarded/pending or live `<video>` / MediaSession metadata when loaded into atomic `~/.local/state/fuda/media.json`, and polls/watches `~/.local/state/fuda/command.json` to reload/wake unloaded Essential tabs (`gBrowser.reloadTab` / select + auto-play once media element mounts), execute play/pause/next/prev/seek, or focus the tab.
  - `MediaBridge.swift`: watches `~/.local/state/fuda/` via `kqueue`, writes atomic command JSON (temp + `fsync` + `rename`), falls back to focusing Zen / opening YouTube or YT Music if the `.uc.js` helper isn't installed yet.
  - `MediaPopover.swift`: frosted-glass `NSPanel` anchored directly under `fuda`'s status button (`constrainFrameRect` below menu bar), blurred artwork background, adaptive layout for `.video` vs `.music`, interactive progress bar, "Waking…" state, smooth two-finger horizontal swipe (`NSEvent.phase` / accumulated `scrollingDeltaX`), quiet page dots, dismisses on outside click or `Esc`.
  - Wire `MenuBarController.onLeftClick` → `MediaPopoverController.toggle(relativeTo: button)`.

- [ ] **Step 5: Build, install & verify by hand**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test && ./fuda/build.sh install`
  Verify by hand: Left-clicking `fuda` opens the persistent carousel even when nothing is playing; 2-finger horizontal swipe switches cleanly between YT and YT Music cards; clicking Play on an unloaded Zen Essential tab shows "Waking…", wakes/reloads the tab, and starts playback; no idle timeout hides the player.

- [ ] **Step 6: Commit**
  ```bash
  git add fuda/Sources/Core/MediaModel.swift fuda/Sources/App/MediaBridge.swift fuda/Sources/App/MediaPopover.swift fuda/Sources/Zen/fuda-media-bridge.uc.js fuda/Sources/App/MenuBarController.swift fuda/Sources/App/main.swift fuda/Tests/main.swift
  git commit -m "feat(fuda): add persistent Multi-Media Carousel and Zen Essential tabs bridge"
  ```

---

## Phase 2.3 — Quiet Canvas, Hot Corners, Cross-Display Toss, Profiles & Preferences

### Task 7: Reversible Dock & Desktop Suppression (`ChromeManager` + `--restore-defaults`)

**Files:**
- Modify: `fuda/Sources/Core/Geometry.swift`
- Modify: `fuda/Sources/Core/Settings.swift`
- Create: `fuda/Sources/App/ChromeManager.swift`
- Modify: `fuda/Sources/App/Input.swift`
- Modify: `fuda/Sources/App/main.swift`
- Modify: `fuda/Tests/main.swift`

**Interfaces:**
- Consumes: `Settings.chrome` (`hideDock`, `hideDesktopIcons`), `SettingsStore.shared`.
- Produces:
  - `func clampBottomEdge(_ p: CGPoint, displays: [CGRect], width: CGFloat) -> CGPoint?` (mirrors `clampLeftEdge`: pushes pointer up to `d.maxY - width` only when no display sits directly below `d`)
  - `struct SavedDefaults: Codable, Equatable { var dockAutohide: Bool?; var dockAutohideDelay: Double?; var finderCreateDesktop: Bool? }` + `Settings.savedDefaults: SavedDefaults?` (in `Settings.swift`)
  - `final class ChromeManager`:
    - `func applyDockSuppression(_ hide: Bool)` (snapshots existing `com.apple.dock` `autohide` + `autohide-delay` into `settings.savedDefaults` if not yet snapshotted, writes `autohide = true` + `autohide-delay = 1000`, restarts Dock via `killall Dock` only when changed; on `false`, restores exact saved values or deletes keys if previously unset)
    - `func applyDesktopSuppression(_ hide: Bool)` (snapshots `com.apple.finder CreateDesktop` before writing `false`; restores cleanly on `false`, restarting Finder only on toggle)
    - `func restoreAllDefaults()` (called by panic chord `⌃⌥⌘⌫`, Preferences "Restore macOS defaults", and `fuda --restore-defaults` CLI flag; **NOT** called on normal quit/relaunch so rebuilds never kill Finder windows)

- [ ] **Step 1: Write failing Core checks for `clampBottomEdge` and `SavedDefaults` roundtrip in `fuda/Tests/main.swift`**

```swift
let d = CGRect(x: 0, y: 0, width: 1710, height: 1112)
check("bottom edge clamped", clampBottomEdge(CGPoint(x: 500, y: 1110), displays: [d], width: 4) == CGPoint(x: 500, y: 1108))
check("bottom inside untouched", clampBottomEdge(CGPoint(x: 500, y: 1100), displays: [d], width: 4) == nil)
// Review Focus #4: vertically stacked monitor below must allow crossing freely:
let below = CGRect(x: 0, y: 1112, width: 1710, height: 1080)
check("bottom neighbour allows crossing", clampBottomEdge(CGPoint(x: 500, y: 1110), displays: [d, below], width: 4) == nil)
// SavedDefaults persistence roundtrip:
var s = Settings.defaults
s.savedDefaults = SavedDefaults(dockAutohide: false, dockAutohideDelay: 0.2, finderCreateDesktop: true)
check("savedDefaults roundtrip", roundtrip(s).savedDefaults == s.savedDefaults)
```

- [ ] **Step 2: Run Core tests to confirm failure**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test`
  Expected: compile error naming `clampBottomEdge`.

- [ ] **Step 3: Implement `clampBottomEdge`, `ChromeManager`, mouse-tap bottom clamp, and `--restore-defaults` CLI flag**
  - In `Input.swift`: when `s.chrome.hideDock && Guards.shared.canAct`, apply `clampBottomEdge` inside the existing mouse tap (same `no cursor warp` location rewrite as `clampLeftEdge`).
  - In `main.swift`: handle `--restore-defaults` before starting AppKit (loads `settings.json`, runs `ChromeManager.shared.restoreAllDefaults()`, prints confirmation, exits 0). Wire panic reset to call `ChromeManager.shared.restoreAllDefaults()`.

- [ ] **Step 4: Build, install & verify Dock/Desktop rollback by hand**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test && ./fuda/build.sh install`
  Verify by hand: toggling Dock suppression hides Dock without hover pop-up; normal quit/relaunch preserves Finder windows; `fuda --restore-defaults` and panic chord (`⌃⌥⌘⌫`) restore exact original Dock and Finder defaults.

- [ ] **Step 5: Commit**
  ```bash
  git add fuda/Sources/Core/Geometry.swift fuda/Sources/App/ChromeManager.swift fuda/Sources/App/Input.swift fuda/Sources/App/main.swift fuda/Tests/main.swift
  git commit -m "feat(fuda): add reversible Dock and Desktop suppression with rollback"
  ```

---

### Task 8: Quiet Hot Corners & Cross-Display Window Toss (`⌃⌥⌘←/→`)

**Files:**
- Create: `fuda/Sources/Core/HotCorners.swift`
- Modify: `fuda/Sources/Core/Geometry.swift`
- Modify: `fuda/Sources/Core/Settings.swift`
- Modify: `fuda/Sources/App/Input.swift`
- Modify: `fuda/Sources/App/Controller.swift`
- Modify: `fuda/Tests/main.swift`

**Interfaces:**
- Consumes: `DisplayGeometry`, `Controller.perform(_:)`.
- Produces:
  - `enum Corner: String, Codable, CaseIterable { case topLeft, topRight, bottomLeft, bottomRight }`
  - `enum HotCornerAction: String, Codable, CaseIterable { case off, spatialOverview, toggleMediaCarousel, toggleFocusCurtain, showDeckPill }`
  - `Settings` extended with `hotCorners: [Corner: HotCornerAction] = [:]` and `hotCornerDwellMs: Int = 250` (clamped `50...2000`)
  - `struct HotCornerTracker`:
    - `mutating func update(point: CGPoint, displays: [CGRect], radius: CGFloat, dwellSec: Double, now: Double, suppressed: Bool) -> Corner?` (returns `Corner` once when pointer stays inside that corner for `>= dwellSec`; returns `nil` on glances `< dwellSec`, while `suppressed` (dragging/fullscreen/paused), or until pointer leaves the corner zone)
  - `func adjacentDisplay(containing point: CGPoint, direction: Int, displays: [DisplayGeometry]) -> DisplayGeometry?` (`direction = -1` left/prev, `+1` right/next; sorts displays left-to-right by `frame.minX` then `frame.minY`, wraps cleanly; returns `nil` when `displays.count <= 1`)

- [ ] **Step 1: Write failing Core checks in `fuda/Tests/main.swift`**

```swift
let d = CGRect(x: 0, y: 0, width: 1710, height: 1112)
var hc = HotCornerTracker()
// Review Focus #5: glance < dwellMs never fires:
check("enter corner does not fire immediately", hc.update(point: CGPoint(x: 2, y: 2), displays: [d], radius: 8, dwellSec: 0.25, now: 1.0, suppressed: false) == nil)
check("glance leaves early", hc.update(point: CGPoint(x: 50, y: 50), displays: [d], radius: 8, dwellSec: 0.25, now: 1.2, suppressed: false) == nil)
// Dwell >= 250 ms fires once and arms latch until exit:
_ = hc.update(point: CGPoint(x: 2, y: 2), displays: [d], radius: 8, dwellSec: 0.25, now: 2.0, suppressed: false)
check("dwell fires topLeft", hc.update(point: CGPoint(x: 3, y: 3), displays: [d], radius: 8, dwellSec: 0.25, now: 2.26, suppressed: false) == .topLeft)
check("does not refire while still inside", hc.update(point: CGPoint(x: 3, y: 3), displays: [d], radius: 8, dwellSec: 0.25, now: 3.0, suppressed: false) == nil)
// Suppressed while dragging resets dwell:
_ = hc.update(point: CGPoint(x: 50, y: 50), displays: [d], radius: 8, dwellSec: 0.25, now: 3.1, suppressed: false)
_ = hc.update(point: CGPoint(x: 2, y: 2), displays: [d], radius: 8, dwellSec: 0.25, now: 3.2, suppressed: true)
check("drag suppresses corner", hc.update(point: CGPoint(x: 2, y: 2), displays: [d], radius: 8, dwellSec: 0.25, now: 4.0, suppressed: true) == nil)
// Cross-display adjacent lookup:
let leftD = DisplayGeometry(frame: CGRect(x: -1920, y: 0, width: 1920, height: 1080), visible: CGRect(x: -1920, y: 38, width: 1920, height: 1042))
let mainD = DisplayGeometry(frame: d, visible: CGRect(x: 0, y: 38, width: 1710, height: 1074))
check("toss left hits left display", adjacentDisplay(containing: CGPoint(x: 500, y: 500), direction: -1, displays: [mainD, leftD]) == leftD)
check("toss on single display nil", adjacentDisplay(containing: CGPoint(x: 500, y: 500), direction: 1, displays: [mainD]) == nil)
```

- [ ] **Step 2: Run Core tests to confirm failure**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test`
  Expected: compile error naming `HotCornerTracker` / `adjacentDisplay`.

- [ ] **Step 3: Implement `HotCorners.swift`, `adjacentDisplay`, mouse-tap dwell timer, and `tossLeft`/`tossRight` in `Controller.swift`**
  - In `Input.swift`: feed mouse-moved positions into `HotCornerTracker` plus a one-shot `DispatchWorkItem` at `dwellMs` (so holding the cursor perfectly still inside a corner triggers at `dwellMs` without requiring another mouse-move event); cancel work item immediately on exit, drag, pause, or fullscreen.
  - In `Controller.swift`: `.tossLeft` / `.tossRight` finds destination display via `adjacentDisplay(...)`, looks up the destination display's profile & app shape, applies `setFrame(w, target)` using `Position → Size → Position`, and updates `applied[id]`.

- [ ] **Step 4: Run tests and build**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test && CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh build`
  Expected: PASS, exit 0, zero warnings.

- [ ] **Step 5: Commit**
  ```bash
  git add fuda/Sources/Core/HotCorners.swift fuda/Sources/Core/Geometry.swift fuda/Sources/App/Input.swift fuda/Sources/App/Controller.swift fuda/Tests/main.swift
  git commit -m "feat(fuda): add dwell-gated Quiet Hot Corners and cross-display window toss"
  ```

---

### Task 9: Monitor-Aware Profiles & 6-Tab v2 Preferences Window

**Files:**
- Create: `fuda/Sources/Core/Profiles.swift`
- Modify: `fuda/Sources/Core/Settings.swift`
- Modify: `fuda/Sources/App/State.swift`
- Modify: `fuda/Sources/App/Controller.swift`
- Modify: `fuda/Sources/App/MenuBarController.swift`
- Modify: `fuda/Sources/App/SettingsWindow.swift`
- Modify: `fuda/Tests/main.swift`

**Interfaces:**
- Consumes: `Margins`, `ShapeProportions`, `Rule`, `NSScreen.screens`, `CGDisplayCreateUUIDFromDisplayID`.
- Produces:
  - `Settings` extended with `profiles: [String: MonitorProfile] = [:]` (and `layoutChanged(from:)` updated to include `profiles`)
  - `struct DisplayDescriptor: Equatable { let uuid: String; let isBuiltIn: Bool; let frame: CGRect; let visible: CGRect }`
  - `struct MonitorProfile: Codable, Equatable { var name: String; var marginScale: Double?; var margins: Margins?; var proportions: ShapeProportions?; var rules: [String: Rule]; var menuBarCollapsedByDefault: Bool? }`
  - `struct EffectiveLayout: Equatable { let marginScale: Double; let margins: Margins; let proportions: ShapeProportions; let rules: [String: Rule] }`
  - `func resolveProfile(for display: DisplayDescriptor, in settings: Settings, manualOverride: String? = nil) -> (key: String, profile: MonitorProfile?, layout: EffectiveLayout)` (`manualOverride` → exact `display.uuid` → `"built-in"` if `isBuiltIn` else `"external-default"` → base settings)
  - `func shouldCollapseMenuBar(for primaryDisplay: DisplayDescriptor?, in settings: Settings, manualOverride: String? = nil) -> Bool`

- [ ] **Step 1: Write failing Core checks for profile resolution & unplug fallback in `fuda/Tests/main.swift`**

```swift
let builtIn = DisplayDescriptor(uuid: "BUILTIN-1", isBuiltIn: true, frame: CGRect(x: 0, y: 0, width: 1710, height: 1112), visible: CGRect(x: 0, y: 38, width: 1710, height: 1074))
let ext = DisplayDescriptor(uuid: "EXT-4K", isBuiltIn: false, frame: CGRect(x: 1710, y: 0, width: 2560, height: 1440), visible: CGRect(x: 1710, y: 38, width: 2560, height: 1402))
var s = Settings.defaults
s.profiles["EXT-4K"] = MonitorProfile(name: "Studio 4K", marginScale: 1.4, margins: nil, proportions: nil, rules: ["com.mitchellh.ghostty": .smallWide], menuBarCollapsedByDefault: false)
s.profiles["built-in"] = MonitorProfile(name: "MacBook", marginScale: 1.0, margins: nil, proportions: nil, rules: [:], menuBarCollapsedByDefault: true)
let rExt = resolveProfile(for: ext, in: s)
check("uuid exact match", rExt.key == "EXT-4K" && rExt.layout.marginScale == 1.4 && rExt.layout.rules["com.mitchellh.ghostty"] == .smallWide)
// Review Focus #5: unplugging external monitor cleanly resolves built-in profile:
let rBuilt = resolveProfile(for: builtIn, in: s)
check("built-in fallback", rBuilt.key == "built-in" && rBuilt.layout.marginScale == 1.0 && rBuilt.layout.rules["com.mitchellh.ghostty"] == .compact)
check("menu bar collapsed on built-in, expanded on external", shouldCollapseMenuBar(for: builtIn, in: s) == true && shouldCollapseMenuBar(for: ext, in: s) == false)
```

- [ ] **Step 2: Run Core tests to confirm failure**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test`
  Expected: compile error naming `DisplayDescriptor` / `resolveProfile`.

- [ ] **Step 3: Implement `Profiles.swift`, display UUID caching in `State.swift`, and profile-aware reshaping in `Controller.swift`**
  - `Guards.shared.refreshDisplays()` extracts display UUID via `CGDisplayCreateUUIDFromDisplayID` and `CGDisplayIsBuiltin`.
  - On `NSApplication.didChangeScreenParametersNotification`: refresh displays, apply `shouldCollapseMenuBar` to `MenuBarController` (unless manually overridden), and call `controller.reapplyShaped()` (reshaping **only** windows passing `isStillShaped`).

- [ ] **Step 4: Upgrade `SettingsWindow.swift` to the 6-tab v2 layout from [fuda.md](fuda.md#6-preferences-window)**
  - Tabs: **General**, **Shortcuts** (adds `⌥1..9`, Spatial Overview, Focus Curtain, Cross-display toss), **Layout & Profiles** (profile selector, margin scale/base/gap, `smallWide`/`tall`/`narrow` proportions, `⌃⌥S` cycle list, Focus Curtain dim strength), **Apps** (all 6 modes + optional per-profile override), **Spaces & Slots** (`⌘Tab`, 3-finger swipe, left-edge block, proactive Space focus, Quiet Deck Pill, Named Spaces editor, Quiet Hot Corners), **Chrome** (`⌥`-click inline menu bar hiding + per-display policy + auto-collapse timer, `MediaBridge` status, Dock & Desktop toggles, one-click "Restore macOS defaults").

- [ ] **Step 5: Build, install & verify by hand**
  Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test && ./fuda/build.sh install`
  Verify by hand: all 6 Preferences tabs persist atomically across relaunch; Preferences window never interferes with deck flipping; profile switch updates shaped windows while leaving manually moved windows alone.

- [ ] **Step 6: Commit**
  ```bash
  git add fuda/Sources/Core/Profiles.swift fuda/Sources/App/State.swift fuda/Sources/App/Controller.swift fuda/Sources/App/MenuBarController.swift fuda/Sources/App/SettingsWindow.swift fuda/Tests/main.swift
  git commit -m "feat(fuda): add Monitor-aware profiles and 6-tab v2 Preferences window"
  ```

---

### Task 10: v2 Documentation, End-to-End Verification & Docs Sync

**Files:**
- Modify: `fuda/README.md`
- Modify: `docs/CURRENT.md`
- Modify: `docs/PLAN.md`

- [ ] **Step 1: Update `fuda/README.md`**
  - Document v2 shortcuts (`⌥1..9`, Spatial Overview, Focus Curtain, `⌃⌥⌘←/→`), 6 layout modes, lean 3-click menu bar icon (`Left` carousel, `⌥`-click inline expansion, `Right` `fuda` menu), installing `fuda/Sources/Zen/fuda-media-bridge.uc.js` into Zen Browser, Monitor profiles, and `fuda --restore-defaults` / uninstall.

- [ ] **Step 2: Run full verification suite & signed install**
  - Run: `CLANG_MODULE_CACHE_PATH=/tmp/fuda-clang-cache ./fuda/build.sh test` (all v1 + v2 Core checks pass, exit 0).
  - Run: `./fuda/build.sh install` (zero warnings; `codesign --verify --deep --strict ~/Applications/fuda.app` passes; Accessibility persists without re-prompting).
  - Verify `fuda --diagnose` and `fuda --restore-defaults`.
  - Verify zero mentions of window titles in `os.Logger` calls (`rg -n "title" fuda/Sources/App`).

- [ ] **Step 3: Update `docs/CURRENT.md` and prune completed Wave 4 items in `docs/PLAN.md`**
  - Record `fuda` v2 milestone in `docs/CURRENT.md` (keeping strict public-repo privacy).

- [ ] **Step 4: Commit**
  ```bash
  git add fuda/README.md docs/CURRENT.md docs/PLAN.md
  git commit -m "docs(fuda): document v2 usage, Zen media bridge and sync roadmap"
  ```
