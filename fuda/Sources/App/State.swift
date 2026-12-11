import AppKit

/// Shared runtime state read by the input thread and controller, written elsewhere.
/// Uses a short-held `os_unfair_lock` so the HID event tap never stalls.
final class Guards {
    static let shared = Guards()

    struct MouseSnapshot {
        let active: Bool
        let edgeWidth: CGFloat
        let displayFrames: [CGRect]
    }

    private var lock = os_unfair_lock()
    private var _paused = false
    private var _screenLocked = false
    private var _screensaverActive = false
    private var _fullscreen = false
    private var _recording = false
    private var _trusted = false
    private var _edgeBlock = true
    private var _edgeWidth: CGFloat = 4
    private var _lastDrag: CFAbsoluteTime = 0
    private var _displays: [DisplayGeometry] = []
    private var _displayFrames: [CGRect] = []

    private func with<T>(_ f: () -> T) -> T {
        os_unfair_lock_lock(&lock)
        defer { os_unfair_lock_unlock(&lock) }
        return f()
    }

    var paused: Bool { get { with { _paused } } set { with { _paused = newValue } } }
    var screenLocked: Bool { get { with { _screenLocked } } set { with { _screenLocked = newValue } } }
    var screensaverActive: Bool { get { with { _screensaverActive } } set { with { _screensaverActive = newValue } } }
    var locked: Bool { with { _screenLocked || _screensaverActive } }
    var fullscreen: Bool { get { with { _fullscreen } } set { with { _fullscreen = newValue } } }
    /// False once Accessibility is revoked: every tap passes events straight through.
    var trusted: Bool { get { with { _trusted } } set { with { _trusted = newValue } } }
    /// True while a shortcut is being recorded: global shortcuts are suspended.
    var recording: Bool {
        get { with { _recording } }
        set {
            with { _recording = newValue }
            DispatchQueue.main.async { NotificationCenter.default.post(name: .fudaRecordingChanged, object: nil) }
        }
    }

    /// Deck actions and edge blocking are skipped when paused, locked or in native fullscreen.
    var canAct: Bool { with { _trusted && !_paused && !_screenLocked && !_screensaverActive && !_fullscreen } }
    /// Key taps stay passive while untrusted, paused, locked or recording a shortcut.
    var tapsActive: Bool { with { _trusted && !_paused && !_screenLocked && !_screensaverActive && !_recording } }

    /// Single-lock snapshot for the 120 Hz mouse event tap (avoids touching SettingsStore or copying dictionaries).
    var mouseSnapshot: MouseSnapshot {
        with {
            let active = _edgeBlock && _trusted && !_paused && !_screenLocked && !_screensaverActive && !_fullscreen
            return MouseSnapshot(active: active, edgeWidth: _edgeWidth, displayFrames: _displayFrames)
        }
    }

    func syncEdgeConfig(block: Bool, width: Double) {
        with {
            _edgeBlock = block
            _edgeWidth = CGFloat(width)
        }
    }

    func noteDrag() {
        let now = CFAbsoluteTimeGetCurrent()
        with { _lastDrag = now }
    }

    func recentlyDragged(within seconds: CFAbsoluteTime) -> Bool {
        let now = CFAbsoluteTimeGetCurrent()
        return with { now - _lastDrag < seconds }
    }

    /// Cached visible frame in top-left coordinates; safe to call from any thread without hopping to main.
    func cachedVisibleFrame(containing point: CGPoint) -> CGRect? {
        let ds = with { _displays }
        return visibleFrame(containing: point, displays: ds)
    }

    /// Refreshes display bounds and visible work areas (top-left origin). Call on the main thread.
    func refreshDisplays() {
        let screens = NSScreen.screens
        var geoms: [DisplayGeometry] = []
        if let primary = screens.first {
            let h = primary.frame.height
            func flip(_ r: CGRect) -> CGRect { CGRect(x: r.minX, y: h - r.maxY, width: r.width, height: r.height) }
            geoms = screens.map { DisplayGeometry(frame: flip($0.frame), visible: flip($0.visibleFrame)) }
        } else {
            var ids = [CGDirectDisplayID](repeating: 0, count: 16)
            var n: UInt32 = 0
            CGGetActiveDisplayList(16, &ids, &n)
            geoms = ids.prefix(Int(n)).map { let b = CGDisplayBounds($0); return DisplayGeometry(frame: b, visible: b) }
        }
        let frames = geoms.map(\.frame)
        with {
            _displays = geoms
            _displayFrames = frames
        }
    }
}

/// Current settings, readable from any thread. Updates save atomically on a dedicated serial I/O queue.
final class SettingsStore {
    static let shared = SettingsStore()
    private var lock = os_unfair_lock()
    private let saveQueue = DispatchQueue(label: "local.yzkr.fuda.settings-io", qos: .utility)
    private var _value: Settings

    private init() {
        let loaded = Settings.load(from: Settings.defaultURL)
        _value = loaded
        Guards.shared.syncEdgeConfig(block: loaded.edgeBlock, width: loaded.edgeWidth)
    }

    var value: Settings {
        os_unfair_lock_lock(&lock)
        defer { os_unfair_lock_unlock(&lock) }
        return _value
    }

    func update(_ change: (inout Settings) -> Void) {
        os_unfair_lock_lock(&lock)
        let old = _value
        change(&_value)
        let next = _value
        os_unfair_lock_unlock(&lock)

        Guards.shared.syncEdgeConfig(block: next.edgeBlock, width: next.edgeWidth)
        let layoutChanged = next.layoutChanged(from: old)
        saveQueue.async {
            do { try next.save(to: Settings.defaultURL) }
            catch { NSLog("fuda: settings save failed: \(error.localizedDescription)") }
        }
        DispatchQueue.main.async {
            NotificationCenter.default.post(name: .fudaSettingsChanged, object: nil,
                                            userInfo: ["layoutChanged": layoutChanged])
        }
    }
}

extension Notification.Name {
    static let fudaSettingsChanged = Notification.Name("local.yzkr.fuda.settingsChanged")
    static let fudaTrustLost = Notification.Name("local.yzkr.fuda.trustLost")
    static let fudaPaused = Notification.Name("local.yzkr.fuda.paused")
    static let fudaRecordingChanged = Notification.Name("local.yzkr.fuda.recordingChanged")
}
