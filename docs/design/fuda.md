# fuda: window deck and window manager (design, 2026-12-03)

Status: **approved.** No product code yet. A throwaway test ("EdgeBlock") proved the core idea.

## Intent

macOS window handling is good and stays. What is missing is a fast, smooth way to move between the
windows on a desktop without going through Mission Control, and windows that sit centered at one size
with a margin of wallpaper around them. fuda (札, "card") treats the windows on a desktop as a deck.

## Goals (this version)

- Flip through the deck, and swap quickly between the last two windows, with Apple's smooth animation.
- One window at a time, clean wallpaper behind transparent windows, no Stage Manager side strip.
- A few window actions (halves, shapes), always inside a margin so the desktop stays clickable.
- A settings window. A built app in `bin/`.

## Non-goals

- Replacing macOS desktops (they remain the way to group windows) or Mission Control.
- Auto-tiling.
- A custom card animation.
- Further features: they are specified after this version works.

## Anti-goals

- Anything that needs System Integrity Protection off.
- The pointer feeling laggy or odd, or a switch that skips or gets stuck.

## What the test showed (this Mac: macOS 27.2, one built-in display, 1710 x 1112 points)

- Rewriting pointer events at the left edge keeps the Stage Manager strip hidden.
- Intercepting ⌘Tab and bringing windows forward through Accessibility gives smooth Stage Manager
  transitions; both swap and flip were judged good.
- The switch log shows windows of the current desktop being cycled.
- Every rebuild of an ad-hoc signed app loses its Accessibility permission. This Mac has no code
  signing identity.

## Behaviour

### Deck

| Action | Default | Result (front first) |
|---|---|---|
| Swap | ⌘Tab (also with ⇧) | A B C D → B A C D |
| Flip | ⌃⌘↓, or three-finger swipe down | A B C D → B C D A |

- One card per window, two windows of one app included. Only the current desktop. Minimized windows
  and hidden apps are left out.
- Switching by mouse or Mission Control updates the order.
- The swipe needs macOS's three-finger vertical swipe moved to four fingers. fuda tells you; you
  change it.

### Layout

The **margin area** is the screen below the menu bar minus the margin. At 100% the margin is the
current Zen window's: **58 pt left and right, 68 pt top and bottom**. **One slider scales it** from 0%
to 200%.

Every normal window uses one of two shapes, as large as fits in the margin area, centered:

| Shape | Ratio (width:height) | At 100% on this screen | Default apps |
|---|---|---|---|
| Wide | about 1.7 (between 16:10 and 16:9) | about 1594 x 938 | Zen and everything not listed |
| Compact | 4:3 landscape | about 1251 x 938 | Terminal, Ghostty, System Settings, Finder |

| Margin | Wide window | Compact window |
|---|---|---|
| 0% | 1710 x 1074 (1.59) | 1432 x 1074 |
| 100% | 1594 x 938 | 1251 x 938 |
| 200% | 1363 x 802 | 1069 x 802 |

The wide shape keeps a ratio of 1.7 and is limited by the screen width at small margins.

- New normal windows open in their app's shape. A window you then move, resize or put in a half is left alone.
- Changing the margin resizes the windows that are still in a shape.
- Dialogs, popouts and fixed-size windows keep their own size. A window that cannot take its shape
  exactly (System Settings has a limited width) gets the closest it allows, centered.
- Per-app rules: *wide*, *compact*, or *leave alone*.

### Window actions

Tiling is deliberately small. There is no drag-to-edge snapping.

| Action | Default shortcut |
|---|---|
| Left half, right half (inside the margin area, 12 pt apart) | ⌃⌥ ← → |
| Back to the app's shape, centered | ⌃⌥ Return |
| Switch between wide and compact | ⌃⌥ S |

The arrow and Return defaults match Rectangle's, so Rectangle must be quit and removed from login
items.

### Settings window and menu bar

- Menu bar item: open settings, pause fuda, quit. Pausing or quitting gives back ⌘Tab and the pointer.
- **General:** start at login, permission status with a button to the right System Settings page,
  checks for Stage Manager and its related settings (reported, never changed).
- **Shortcuts:** record, clear, reset; conflicts are shown.
- **Layout:** margin scale, base margins, gap.
- **Apps:** per-app rules.
- **Deck:** ⌘Tab replacement, swipe, left-edge block and its width.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| 1 | **Native Swift app (chosen)** | One app that does exactly this; we maintain it. |
| 2 | Hammerspoon script | Quicker for shortcuts; weak settings window and gestures. |
| 3 | Keep Rectangle for snapping, build only the deck | Less code; two apps, and Rectangle does not know the margin or shapes without separate configuration. |

1 was chosen: the test already works natively, Stage Manager supplies hiding and animation, and one
app with a settings window was asked for.

## Constraints and parts of the how

- Swift, built with the Command Line Tools only (no Xcode), no third-party dependencies.
- Source in `fuda/`; the build produces `bin/fuda.app` (ignored by Git), following how `kaika/` and
  `bin/` relate.
- Stage Manager stays on and does the hiding and animation.
- Only Accessibility permission is expected.
- **Signing:** you create one self-signed code signing certificate in Keychain Access, once, so the
  permission survives rebuilds. Without it, each rebuild means re-adding the permission.
- The three-finger swipe uses Apple's private MultitouchSupport framework. If a macOS update breaks
  it, the shortcuts keep working.
- Slow or hung apps must never delay input: window work stays off the input thread.

## Done means

- Pure logic (deck order, frames, rules, settings storage) has automated checks that run from the
  build script.
- By hand: swap and flip never skip; the strip never appears; new Zen, Ghostty, Finder and Settings
  windows land as described; the margin slider resizes them; every window action stays inside the margin; clicking the margin
  shows the desktop; pause and quit restore normal behaviour; permission survives a rebuild.

## Build order

1. App skeleton, signing, deck and edge block (the test, made solid).
2. Margin and shapes, new-window placement, rules.
3. Window actions.
4. Settings window and start at login.
5. Three-finger swipe.

## Open risks

- Stage Manager may adjust a window's frame after fuda sets it.
- Telling Settings windows apart relies on heuristics; per-app rules are the fallback.
- SwiftUI may not fully build without Xcode; AppKit is the fallback.

## Left to the builder

Code structure, settings file format, settings window styling.
