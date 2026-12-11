# fuda

Window deck, wallpaper margins and quiet macOS chrome, as one native menu bar app. Design: [docs/design/fuda.md](../docs/design/fuda.md). Plan: [docs/design/fuda-plan.md](../docs/design/fuda-plan.md).

Swift 6.4 compiler in Swift 5 mode, Xcode Command Line Tools only, no dependencies, SIP stays on. Needs only the Accessibility permission.

## Build and install

```bash
./fuda/build.sh test        # Core checks (deck, geometry, settings, swipe)
./fuda/build.sh signing     # once: create the "fuda signing" certificate
./fuda/build.sh install     # build, sign, copy to ~/Applications/fuda.app, launch
```

`install` always replaces `~/Applications/fuda.app`. Keep it there: Accessibility and the login item are tied to that path and to the signature.

### Signing certificate

`./fuda/build.sh signing` creates a self-signed code-signing certificate named `fuda signing` in the login keychain. Builds are signed with the designated requirement `identifier "local.yzkr.fuda" and certificate leaf[subject.CN] = "fuda signing"`, so the Accessibility grant survives rebuilds. Without the certificate the build falls back to an ad-hoc signature and warns, and macOS asks for Accessibility again after each rebuild. If `codesign` rejects the certificate as untrusted, open Keychain Access, find `fuda signing`, and set Code Signing to Always Trust.

### First run

1. Launch `~/Applications/fuda.app`; the stacked-cards icon appears in the menu bar.
2. Grant it in System Settings › Privacy & Security › Accessibility (the menu item "Grant Accessibility…" opens the pane). fuda starts by itself within two seconds.
3. Preferences… › General lists what else to adjust in macOS (Stage Manager, three-finger gesture, edge tiling, Rectangle). These are reports only: fuda never changes them.

`~/Applications/fuda.app/Contents/MacOS/fuda --diagnose` prints Accessibility and login-item status.

## Shortcuts (defaults)

| Action | Keys |
|---|---|
| Switch forward / backward through the deck | `⌥Tab` / `⇧⌥Tab` (quick tap swaps last two; hold `⌥` to cycle), three-finger swipe down / up |
| Native macOS app switcher | `⌘Tab` (untouched by default; optional override in Preferences › Deck) |
| Left / right half | `⌃⌥←` / `⌃⌥→` |
| Back to the app's shape / switch wide-compact | `⌃⌥Return` / `⌃⌥S` |
| Panic reset (pause fuda) | `⌃⌥⌘⌫` |

All are rebindable in Preferences. Pausing or the panic chord restores native edges and shortcuts immediately.

## Files

| Path | What |
|---|---|
| `~/Library/Application Support/fuda/settings.json` | Settings, written atomically. A corrupt file is kept as `settings.json.bad` and defaults apply |
| `fuda/build/fuda.app` | Build output (gitignored) |

## Uninstall

Turn off "Start fuda at login" in Preferences, quit fuda, then:

```bash
rm -rf ~/Applications/fuda.app ~/Library/Application\ Support/fuda
```

Remove the `fuda` entry from Privacy & Security › Accessibility.
