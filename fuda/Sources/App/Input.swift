import AppKit
import Carbon.HIToolbox

/// Event taps live on their own `.userInteractive` thread. Callbacks only rewrite or swallow
/// events and hand all Accessibility/window work to the controller's serial queue.
final class Input {
    private let controller: Controller
    private let lock = NSLock()
    private var session: TapSession?

    init(controller: Controller) { self.controller = controller }

    /// Isolated per-run tap session so rapid stop/start cycles can never race on shared tap handles.
    private final class TapSession {
        weak var owner: Input?
        let lock = NSLock()
        var runLoop: CFRunLoop?
        var keyTap: CFMachPort?
        var mouseTap: CFMachPort?
        var stopped = false
        // Accessed exclusively on this session's input thread.
        var swallowedKeys = Set<Int>()
        var cycleMods: CGEventFlags?

        init(owner: Input) { self.owner = owner }

        func stop() {
            lock.lock()
            stopped = true
            let rl = runLoop
            lock.unlock()
            guard let rl = rl else { return }
            CFRunLoopPerformBlock(rl, CFRunLoopMode.commonModes.rawValue) { [self] in
                for tap in [keyTap, mouseTap].compactMap({ $0 }) {
                    CGEvent.tapEnable(tap: tap, enable: false)
                    CFMachPortInvalidate(tap)
                }
                keyTap = nil
                mouseTap = nil
                swallowedKeys.removeAll()
                cycleMods = nil
                CFRunLoopStop(rl)
            }
            CFRunLoopWakeUp(rl)
        }
    }

    func start() {
        lock.lock()
        guard session == nil else { lock.unlock(); return }
        let s = TapSession(owner: self)
        session = s
        lock.unlock()

        let t = Thread { [weak self, s] in
            s.lock.lock()
            if s.stopped { s.lock.unlock(); return }
            s.runLoop = CFRunLoopGetCurrent()
            s.lock.unlock()

            guard let self = self, self.install(into: s) else {
                self?.clearSessionIfCurrent(s)
                return
            }
            CFRunLoopRun()
            self.clearSessionIfCurrent(s)
        }
        t.name = "local.yzkr.fuda.input"
        t.qualityOfService = .userInteractive
        t.start()
    }

    /// Releases both taps completely: nothing of fuda stays in the input path.
    func stop() {
        lock.lock()
        let s = session
        session = nil
        lock.unlock()
        s?.stop()
    }

    private func clearSessionIfCurrent(_ s: TapSession) {
        lock.lock()
        if session === s { session = nil }
        lock.unlock()
    }

    private func install(into s: TapSession) -> Bool {
        let ref = Unmanaged.passUnretained(s).toOpaque()
        let keyMask: CGEventMask = (1 << CGEventType.keyDown.rawValue)
            | (1 << CGEventType.keyUp.rawValue)
            | (1 << CGEventType.flagsChanged.rawValue)
        s.keyTap = CGEvent.tapCreate(
            tap: .cghidEventTap, place: .headInsertEventTap, options: .defaultTap,
            eventsOfInterest: keyMask,
            callback: { _, type, event, refcon in
                let sess = Unmanaged<TapSession>.fromOpaque(refcon!).takeUnretainedValue()
                return sess.owner?.key(type, event, in: sess) ?? Unmanaged.passUnretained(event)
            },
            userInfo: ref
        )
        let types: [CGEventType] = [.mouseMoved, .leftMouseDragged, .rightMouseDragged, .otherMouseDragged]
        let mouseMask = types.reduce(CGEventMask(0)) { $0 | (1 << $1.rawValue) }
        s.mouseTap = CGEvent.tapCreate(
            tap: .cghidEventTap, place: .headInsertEventTap, options: .defaultTap,
            eventsOfInterest: mouseMask,
            callback: { _, type, event, refcon in
                let sess = Unmanaged<TapSession>.fromOpaque(refcon!).takeUnretainedValue()
                return sess.owner?.mouse(type, event, in: sess) ?? Unmanaged.passUnretained(event)
            },
            userInfo: ref
        )
        let taps = [s.keyTap, s.mouseTap].compactMap { $0 }
        guard !taps.isEmpty else { return false }
        for tap in taps {
            let src = CFMachPortCreateRunLoopSource(nil, tap, 0)
            CFRunLoopAddSource(CFRunLoopGetCurrent(), src, .commonModes)
            CGEvent.tapEnable(tap: tap, enable: true)
        }
        return true
    }

    private func reenable(_ type: CGEventType, in s: TapSession) -> Bool {
        guard type == .tapDisabledByTimeout || type == .tapDisabledByUserInput else { return false }
        // macOS switches taps off when Accessibility is revoked. Never fight that: stay passive and
        // let the main thread tear everything down. A plain timeout is re-enabled once.
        guard AXIsProcessTrusted() else {
            Guards.shared.trusted = false
            DispatchQueue.main.async { NotificationCenter.default.post(name: .fudaTrustLost, object: nil) }
            return true
        }
        for tap in [s.keyTap, s.mouseTap].compactMap({ $0 }) { CGEvent.tapEnable(tap: tap, enable: true) }
        return true
    }

    // MARK: mouse (rewrite location only, never warp)

    private func mouse(_ type: CGEventType, _ event: CGEvent, in s: TapSession) -> Unmanaged<CGEvent>? {
        if reenable(type, in: s) { return Unmanaged.passUnretained(event) }
        if type == .leftMouseDragged { Guards.shared.noteDrag() }
        let snap = Guards.shared.mouseSnapshot
        guard snap.active,
              let p = clampLeftEdge(event.location, displays: snap.displayFrames, width: snap.edgeWidth) else {
            return Unmanaged.passUnretained(event)
        }
        event.location = p
        return Unmanaged.passUnretained(event)
    }

    // MARK: keys

    private func shortcut(_ event: CGEvent) -> Shortcut {
        let f = event.flags
        return Shortcut(
            keyCode: Int(event.getIntegerValueField(.keyboardEventKeycode)),
            command: f.contains(.maskCommand),
            control: f.contains(.maskControl),
            option: f.contains(.maskAlternate),
            shift: f.contains(.maskShift)
        )
    }

    private func key(_ type: CGEventType, _ event: CGEvent, in s: TapSession) -> Unmanaged<CGEvent>? {
        if reenable(type, in: s) { return Unmanaged.passUnretained(event) }

        // Commit an active hold-modifier deck cycle as soon as its trigger modifier is released.
        if type == .flagsChanged {
            if let held = s.cycleMods, !event.flags.contains(held) {
                s.cycleMods = nil
                controller.cycleCommit()
            }
            return Unmanaged.passUnretained(event)
        }

        let keyCode = Int(event.getIntegerValueField(.keyboardEventKeycode))
        // Always swallow the matching keyUp of a previously swallowed keyDown, even if modifiers were released first.
        if type == .keyUp, s.swallowedKeys.remove(keyCode) != nil {
            return nil
        }

        let g = Guards.shared
        // Password fields, Keychain and sudo prompts: never intercept.
        guard g.tapsActive, !IsSecureEventInputEnabled() else {
            if s.cycleMods != nil { s.cycleMods = nil; controller.cycleCancel() }
            return Unmanaged.passUnretained(event)
        }
        let settings = SettingsStore.shared.value
        guard let act = action(for: shortcut(event), in: settings) else { return Unmanaged.passUnretained(event) }

        // The panic chord always works, even in fullscreen.
        if act == .panicReset {
            if type == .keyDown {
                s.swallowedKeys.insert(keyCode)
                s.cycleMods = nil
                controller.cycleCancel()
                g.paused = true
                DispatchQueue.main.async { NotificationCenter.default.post(name: .fudaPaused, object: nil) }
            }
            return nil
        }
        guard g.canAct else { return Unmanaged.passUnretained(event) }
        if type == .keyDown {
            s.swallowedKeys.insert(keyCode)
            if event.getIntegerValueField(.keyboardEventAutorepeat) == 0 {
                if act == .flip || act == .reverseFlip {
                    let held = event.flags.intersection([.maskCommand, .maskControl, .maskAlternate])
                    if !held.isEmpty {
                        s.cycleMods = held
                        controller.cycleStep(forward: act == .flip)
                    } else {
                        controller.perform(act)
                    }
                } else {
                    if s.cycleMods != nil { s.cycleMods = nil; controller.cycleCommit() }
                    controller.perform(act)
                }
            }
        }
        return nil  // swallow key down, repeats and key up
    }
}
