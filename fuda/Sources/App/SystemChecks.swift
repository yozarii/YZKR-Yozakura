import AppKit
import ServiceManagement

/// Read-only reports about macOS settings that affect fuda. Nothing here changes the system.
struct SystemCheck {
    let title: String
    let ok: Bool
    let advice: String
    let settingsURL: URL
}

private func pref(_ key: String, _ domain: String) -> Int? {
    (CFPreferencesCopyAppValue(key as CFString, domain as CFString) as? NSNumber)?.intValue
}

private func settingsURL(_ pane: String) -> URL { URL(string: "x-apple.systempreferences:\(pane)")! }

func systemChecks() -> [SystemCheck] {
    let wm = "com.apple.WindowManager"
    let desktopDock = settingsURL("com.apple.preference.dock")
    let trackpad = settingsURL("com.apple.Trackpad-Settings.extension")
    let swipe = [pref("TrackpadThreeFingerVertSwipeGesture", "com.apple.AppleMultitouchTrackpad"),
                 pref("TrackpadThreeFingerVertSwipeGesture", "com.apple.driver.AppleBluetoothMultitouch.trackpad")]
    let rectangleRunning = !NSRunningApplication.runningApplications(withBundleIdentifier: "com.knollsoft.Rectangle").isEmpty

    return [
        SystemCheck(title: "Accessibility permission", ok: AXIsProcessTrusted(),
                    advice: "Allow fuda in Privacy & Security › Accessibility.",
                    settingsURL: settingsURL("com.apple.preference.security?Privacy_Accessibility")),
        SystemCheck(title: "Stage Manager is on", ok: pref("GloballyEnabled", wm) == 1,
                    advice: "Turn Stage Manager on: fuda relies on it for hiding and transitions.", settingsURL: desktopDock),
        SystemCheck(title: "Stage Manager strip is hidden", ok: pref("AutoHide", wm) == 1,
                    advice: "Turn off “Recent apps” in Stage Manager options so no strip shows.", settingsURL: desktopDock),
        SystemCheck(title: "Three-finger vertical swipe is off", ok: swipe.compactMap { $0 }.allSatisfy { $0 == 0 },
                    advice: "Move macOS's three-finger swipe up/down to four fingers (Trackpad › More Gestures) so fuda can use three.",
                    settingsURL: trackpad),
        SystemCheck(title: "macOS edge tiling is off", ok: pref("EnableTilingByEdgeDrag", wm) != 1 && pref("EnableTopTilingByEdgeDrag", wm) != 1,
                    advice: "Turn off “Tile by dragging windows to screen edges” in Desktop & Dock.", settingsURL: desktopDock),
        SystemCheck(title: "Rectangle is not running", ok: !rectangleRunning,
                    advice: "Quit Rectangle and remove it from Login Items: its shortcuts clash with fuda's.",
                    settingsURL: settingsURL("com.apple.LoginItems-Settings.extension")),
    ]
}

/// Start at login, backed by `SMAppService.mainApp` (needs the installed copy in ~/Applications).
enum LoginItem {
    static var enabled: Bool { SMAppService.mainApp.status == .enabled }

    static var summary: String {
        switch SMAppService.mainApp.status {
        case .enabled: return "Starts at login."
        case .requiresApproval: return "Waiting for approval in System Settings › Login Items."
        case .notFound: return "Not available from this location: run the installed copy in ~/Applications."
        default: return "Off."
        }
    }

    static func set(_ on: Bool) {
        do { if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() } }
        catch { NSLog("fuda: login item change failed: \(error.localizedDescription)") }
    }
}
