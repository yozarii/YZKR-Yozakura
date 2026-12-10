import AppKit
import Carbon.HIToolbox

/// Shared flags read by the input thread and written elsewhere. Lock-protected, never blocks long.
final class Guards {
    static let shared = Guards()
    private var lock = os_unfair_lock()
    private var _paused = false, _locked = false, _fullscreen = false, _recording = false, _trusted = true
    private var _displays: [CGRect] = []

    private func with<T>(_ f: () -> T) -> T { os_unfair_lock_lock(&lock); defer { os_unfair_lock_unlock(&lock) }; return f() }

    var paused: Bool { get { with { _paused } } set { with { _paused = newValue } } }
    var locked: Bool { get { with { _locked } } set { with { _locked = newValue } } }
    var fullscreen: Bool { get { with { _fullscreen } } set { with { _fullscreen = newValue } } }
    /// False once Accessibility is revoked: every tap passes events straight through.
    var trusted: Bool { get { with { _trusted } } set { with { _trusted = newValue } } }
    /// True while a shortcut is being recorded: global shortcuts are suspended.
    var recording: Bool { get { with { _recording } } set { with { _recording = newValue } } }
    var displays: [CGRect] { get { with { _displays } } set { with { _displays = newValue } } }

    /// Deck actions and edge blocking are skipped when paused, locked or in native fullscreen.
    var canAct: Bool { with { _trusted && !_paused && !_locked && !_fullscreen } }
    /// Taps stay passive while paused or locked.
    var tapsActive: Bool { with { _trusted && !_paused && !_locked && !_recording } }

    func refreshDisplays() {
        var ids = [CGDirectDisplayID](repeating: 0, count: 16)
        var n: UInt32 = 0
        CGGetActiveDisplayList(16, &ids, &n)
        displays = ids.prefix(Int(n)).map { CGDisplayBounds($0) }
    }
}

/// Current settings, readable from any thread. Changes save atomically right away.
final class SettingsStore {
    static let shared = SettingsStore()
    private var lock = os_unfair_lock()
    private var _value = Settings.load(from: Settings.defaultURL)

    var value: Settings {
        get { os_unfair_lock_lock(&lock); defer { os_unfair_lock_unlock(&lock) }; return _value }
    }

    func update(_ change: (inout Settings) -> Void) {
        os_unfair_lock_lock(&lock)
        change(&_value)
        let v = _value
        os_unfair_lock_unlock(&lock)
        try? v.save(to: Settings.defaultURL)
        DispatchQueue.main.async { NotificationCenter.default.post(name: .fudaSettingsChanged, object: nil) }
    }
}

extension Notification.Name {
    static let fudaSettingsChanged = Notification.Name("local.yzkr.fuda.settingsChanged")
    static let fudaTrustLost = Notification.Name("local.yzkr.fuda.trustLost")
    static let fudaPaused = Notification.Name("local.yzkr.fuda.paused")
}

/// Event taps live on their own thread. Callbacks only rewrite or swallow events and
/// hand all other work to the controller queue.
final class Input {
    private let controller: Controller
    private var keyTap: CFMachPort?
    private var mouseTap: CFMachPort?
    private var thread: Thread?

    init(controller: Controller) { self.controller = controller }

    private let lock = NSLock()
    private var runLoop: CFRunLoop?

    func start() {
        lock.lock(); defer { lock.unlock() }
        guard thread == nil else { return }
        let t = Thread { [self] in
            lock.lock(); runLoop = CFRunLoopGetCurrent(); lock.unlock()
            install()
            CFRunLoopRun()
        }
        t.name = "local.yzkr.fuda.input"
        t.qualityOfService = .userInteractive
        thread = t
        t.start()
    }

    /// Releases both taps completely: nothing of fuda stays in the input path.
    func stop() {
        lock.lock()
        let rl = runLoop
        runLoop = nil
        thread = nil
        lock.unlock()
        guard let rl = rl else { return }
        CFRunLoopPerformBlock(rl, CFRunLoopMode.commonModes.rawValue) { [self] in
            for tap in [keyTap, mouseTap].compactMap({ $0 }) {
                CGEvent.tapEnable(tap: tap, enable: false)
                CFMachPortInvalidate(tap)
            }
            keyTap = nil; mouseTap = nil
            CFRunLoopStop(rl)
        }
        CFRunLoopWakeUp(rl)
    }

    private func install() {
        let me = Unmanaged.passUnretained(self).toOpaque()
        let keyMask: CGEventMask = (1 << CGEventType.keyDown.rawValue) | (1 << CGEventType.keyUp.rawValue)
        keyTap = CGEvent.tapCreate(tap: .cghidEventTap, place: .headInsertEventTap, options: .defaultTap,
                                   eventsOfInterest: keyMask, callback: { _, type, event, refcon in
            Unmanaged<Input>.fromOpaque(refcon!).takeUnretainedValue().key(type, event)
        }, userInfo: me)
        let types: [CGEventType] = [.mouseMoved, .leftMouseDragged, .rightMouseDragged, .otherMouseDragged]
        let mouseMask = types.reduce(CGEventMask(0)) { $0 | (1 << $1.rawValue) }
        mouseTap = CGEvent.tapCreate(tap: .cghidEventTap, place: .headInsertEventTap, options: .defaultTap,
                                     eventsOfInterest: mouseMask, callback: { _, type, event, refcon in
            Unmanaged<Input>.fromOpaque(refcon!).takeUnretainedValue().mouse(type, event)
        }, userInfo: me)
        for tap in [keyTap, mouseTap].compactMap({ $0 }) {
            let src = CFMachPortCreateRunLoopSource(nil, tap, 0)
            CFRunLoopAddSource(CFRunLoopGetCurrent(), src, .commonModes)
            CGEvent.tapEnable(tap: tap, enable: true)
        }
    }

    private func reenable(_ type: CGEventType) -> Bool {
        guard type == .tapDisabledByTimeout || type == .tapDisabledByUserInput else { return false }
        // macOS switches taps off when Accessibility is revoked. Never fight that: stay passive and
        // let the main thread tear everything down. A plain timeout is re-enabled once.
        guard AXIsProcessTrusted() else {
            Guards.shared.trusted = false
            DispatchQueue.main.async { NotificationCenter.default.post(name: .fudaTrustLost, object: nil) }
            return true
        }
        for tap in [keyTap, mouseTap].compactMap({ $0 }) { CGEvent.tapEnable(tap: tap, enable: true) }
        return true
    }

    // MARK: mouse: rewrite location only, never warp

    private func mouse(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        if reenable(type) { return Unmanaged.passUnretained(event) }
        let g = Guards.shared
        let cfg = SettingsStore.shared.value
        guard cfg.edgeBlock, g.canAct,
              let p = clampLeftEdge(event.location, displays: g.displays, width: CGFloat(cfg.edgeWidth)) else {
            return Unmanaged.passUnretained(event)
        }
        event.location = p
        return Unmanaged.passUnretained(event)
    }

    // MARK: keys

    private func shortcut(_ event: CGEvent) -> Shortcut {
        let f = event.flags
        return Shortcut(keyCode: Int(event.getIntegerValueField(.keyboardEventKeycode)),
                        command: f.contains(.maskCommand), control: f.contains(.maskControl),
                        option: f.contains(.maskAlternate), shift: f.contains(.maskShift))
    }

    private func key(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        if reenable(type) { return Unmanaged.passUnretained(event) }
        let g = Guards.shared
        // Password fields, Keychain and sudo prompts: never intercept.
        guard g.tapsActive, !IsSecureEventInputEnabled() else { return Unmanaged.passUnretained(event) }
        let settings = SettingsStore.shared.value
        guard let action = action(for: shortcut(event), in: settings) else { return Unmanaged.passUnretained(event) }

        // The panic chord always works, even in fullscreen.
        if action == .panicReset {
            if type == .keyDown {
                g.paused = true
                DispatchQueue.main.async { NotificationCenter.default.post(name: .fudaPaused, object: nil) }
            }
            return nil
        }
        guard g.canAct else { return Unmanaged.passUnretained(event) }
        guard controller.handles(action) else { return Unmanaged.passUnretained(event) }
        if type == .keyDown, event.getIntegerValueField(.keyboardEventAutorepeat) == 0 {
            controller.perform(action)
        }
        return nil  // swallow key down, repeats and key up
    }
}
