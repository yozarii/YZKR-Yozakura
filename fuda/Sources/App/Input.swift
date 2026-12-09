import AppKit
import Carbon.HIToolbox

/// Shared flags read by the input thread and written elsewhere. Lock-protected, never blocks long.
final class Guards {
    static let shared = Guards()
    private var lock = os_unfair_lock()
    private var _paused = false, _locked = false, _fullscreen = false
    private var _displays: [CGRect] = []

    private func with<T>(_ f: () -> T) -> T { os_unfair_lock_lock(&lock); defer { os_unfair_lock_unlock(&lock) }; return f() }

    var paused: Bool { get { with { _paused } } set { with { _paused = newValue } } }
    var locked: Bool { get { with { _locked } } set { with { _locked = newValue } } }
    var fullscreen: Bool { get { with { _fullscreen } } set { with { _fullscreen = newValue } } }
    var displays: [CGRect] { get { with { _displays } } set { with { _displays = newValue } } }

    /// Deck actions and edge blocking are skipped when paused, locked or in native fullscreen.
    var canAct: Bool { with { !_paused && !_locked && !_fullscreen } }
    /// Taps stay passive while paused or locked.
    var tapsActive: Bool { with { !_paused && !_locked } }

    func refreshDisplays() {
        var ids = [CGDirectDisplayID](repeating: 0, count: 16)
        var n: UInt32 = 0
        CGGetActiveDisplayList(16, &ids, &n)
        displays = ids.prefix(Int(n)).map { CGDisplayBounds($0) }
    }
}

/// Event taps live on their own thread. Callbacks only rewrite or swallow events and
/// hand all other work to the controller queue.
final class Input {
    private let controller: Controller
    private var keyTap: CFMachPort?
    private var mouseTap: CFMachPort?
    private var thread: Thread?
    private let edgeWidth: CGFloat = 4

    init(controller: Controller) { self.controller = controller }

    func start() {
        guard thread == nil else { return }
        let t = Thread { [self] in
            install()
            CFRunLoopRun()
        }
        t.name = "local.yzkr.fuda.input"
        t.qualityOfService = .userInteractive
        thread = t
        t.start()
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
        for tap in [keyTap, mouseTap].compactMap({ $0 }) { CGEvent.tapEnable(tap: tap, enable: true) }
        return true
    }

    // MARK: mouse: rewrite location only, never warp

    private func mouse(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        if reenable(type) { return Unmanaged.passUnretained(event) }
        let g = Guards.shared
        guard g.canAct, let p = clampLeftEdge(event.location, displays: g.displays, width: edgeWidth) else {
            return Unmanaged.passUnretained(event)
        }
        event.location = p
        return Unmanaged.passUnretained(event)
    }

    // MARK: keys

    private enum Hit { case swap, flip, reverseFlip }

    private func hit(_ event: CGEvent) -> Hit? {
        let f = event.flags
        let cmd = f.contains(.maskCommand), ctrl = f.contains(.maskControl)
        let opt = f.contains(.maskAlternate), shift = f.contains(.maskShift)
        switch Int(event.getIntegerValueField(.keyboardEventKeycode)) {
        case kVK_Tab where cmd && !ctrl && !opt: return .swap          // ⌘Tab, ⇧⌘Tab
        case kVK_DownArrow where cmd && ctrl && !opt && !shift: return .flip
        case kVK_UpArrow where cmd && ctrl && !opt && !shift: return .reverseFlip
        default: return nil
        }
    }

    private func key(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        if reenable(type) { return Unmanaged.passUnretained(event) }
        let g = Guards.shared
        // Password fields, Keychain and sudo prompts: never intercept.
        guard g.canAct, !IsSecureEventInputEnabled(), let h = hit(event) else {
            return Unmanaged.passUnretained(event)
        }
        if type == .keyDown, event.getIntegerValueField(.keyboardEventAutorepeat) == 0 {
            switch h {
            case .swap: controller.swap()
            case .flip: controller.flip()
            case .reverseFlip: controller.reverseFlip()
            }
        }
        return nil  // swallow key down, repeats and key up
    }
}
