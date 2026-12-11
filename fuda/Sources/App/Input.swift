import AppKit
import Carbon.HIToolbox

private let hotKeySignature: OSType = 0x46554441  // "FUDA"

/// Global shortcuts via macOS Carbon `RegisterEventHotKey` (the same OS-level mechanism Hammerspoon uses).
/// Handles `⌥Tab` / `⇧⌥Tab` (deck flip), window actions, and panic chord with zero keystroke-tap overhead.
final class HotKeyManager {
    private let controller: Controller
    private var handlerRef: EventHandlerRef?
    private var hotKeyRefs: [EventHotKeyRef] = []
    private var idToAction: [UInt32: Action] = [:]
    private var running = false

    init(controller: Controller) { self.controller = controller }

    func start() {
        guard !running else { sync(); return }
        running = true
        installHandler()
        sync()
    }

    func stop() {
        running = false
        unregisterAll()
        if let h = handlerRef {
            RemoveEventHandler(h)
            handlerRef = nil
        }
    }

    /// Re-registers all shortcuts from current settings, or unregisters all while paused/recording/untrusted.
    func sync() {
        guard running else { return }
        unregisterAll()
        let g = Guards.shared
        guard g.trusted, !g.paused, !g.recording else { return }
        let s = SettingsStore.shared.value
        var nextID: UInt32 = 1
        for act in Action.allCases {
            guard let sc = s.shortcuts[act] else { continue }
            // macOS reserves ⌘Tab / ⇧⌘Tab from Carbon hotkeys; `Input` handles ⌘Tab when `replaceCmdTab` is on.
            if sc.keyCode == kVK_Tab && sc.command && !sc.control && !sc.option { continue }
            var ref: EventHotKeyRef?
            let hkID = EventHotKeyID(signature: hotKeySignature, id: nextID)
            let status = RegisterEventHotKey(
                UInt32(sc.keyCode), carbonModifiers(sc), hkID, GetEventDispatcherTarget(), 0, &ref
            )
            if status == noErr, let r = ref {
                hotKeyRefs.append(r)
                idToAction[nextID] = act
                nextID += 1
            } else {
                NSLog("fuda: RegisterEventHotKey failed for %@ (status=%d)", act.rawValue, status)
            }
        }
    }

    private func carbonModifiers(_ sc: Shortcut) -> UInt32 {
        var m: UInt32 = 0
        if sc.command { m |= UInt32(cmdKey) }
        if sc.control { m |= UInt32(controlKey) }
        if sc.option { m |= UInt32(optionKey) }
        if sc.shift { m |= UInt32(shiftKey) }
        return m
    }

    private func installHandler() {
        guard handlerRef == nil else { return }
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        let me = Unmanaged.passUnretained(self).toOpaque()
        InstallEventHandler(
            GetEventDispatcherTarget(),
            { _, event, userData in
                guard let event = event, let userData = userData else { return OSStatus(eventNotHandledErr) }
                var hkID = EventHotKeyID()
                let status = GetEventParameter(
                    event,
                    EventParamName(kEventParamDirectObject),
                    EventParamType(typeEventHotKeyID),
                    nil,
                    MemoryLayout<EventHotKeyID>.size,
                    nil,
                    &hkID
                )
                guard status == noErr, hkID.signature == hotKeySignature else { return OSStatus(eventNotHandledErr) }
                Unmanaged<HotKeyManager>.fromOpaque(userData).takeUnretainedValue().handleHotKey(id: hkID.id)
                return noErr
            },
            1, &spec, me, &handlerRef
        )
    }

    private func unregisterAll() {
        for r in hotKeyRefs { UnregisterEventHotKey(r) }
        hotKeyRefs.removeAll()
        idToAction.removeAll()
    }

    private func handleHotKey(id: UInt32) {
        guard let act = idToAction[id] else { return }
        let g = Guards.shared
        guard g.tapsActive, !IsSecureEventInputEnabled() else { return }
        if act == .panicReset {
            controller.cycleCancel()
            g.paused = true
            NotificationCenter.default.post(name: .fudaPaused, object: nil)
            return
        }
        guard g.canAct else { return }
        controller.perform(act)
    }
}

/// Event taps on a dedicated `.userInteractive` thread:
/// - Mouse tap: rewrites left-edge pointer events (no cursor warp) and notes user drags.
/// - Key tap (active when `replaceCmdTab` is enabled): replaces Apple's `⌘Tab` / `⇧⌘Tab` MRU switcher
///   with `fuda`'s live hold-`⌘` MRU deck walk, committing on `⌘` release and swallowing stray `Tab` keyUps.
final class Input {
    private let controller: Controller
    private let lock = NSLock()
    private var session: TapSession?
    private var keyTapEnabled = false

    init(controller: Controller) { self.controller = controller }

    /// Isolated per-run tap session so rapid stop/start cycles can never race on shared tap handles.
    private final class TapSession {
        weak var owner: Input?
        let lock = NSLock()
        let wantsKeyTap: Bool
        var runLoop: CFRunLoop?
        var keyTap: CFMachPort?
        var mouseTap: CFMachPort?
        var stopped = false
        // Accessed exclusively on this session's input thread.
        var swallowedKeys = Set<Int>()
        var cyclingCmd = false

        init(owner: Input, wantsKeyTap: Bool) {
            self.owner = owner
            self.wantsKeyTap = wantsKeyTap
        }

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
                cyclingCmd = false
                CFRunLoopStop(rl)
            }
            CFRunLoopWakeUp(rl)
        }
    }

    func start() {
        let wantsKey = SettingsStore.shared.value.replaceCmdTab
        lock.lock()
        guard session == nil else { lock.unlock(); return }
        keyTapEnabled = wantsKey
        let s = TapSession(owner: self, wantsKeyTap: wantsKey)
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

    /// Reconfigures the key tap if the `replaceCmdTab` toggle changed.
    func syncCmdTabTap() {
        let wantsKey = SettingsStore.shared.value.replaceCmdTab
        lock.lock()
        let needsRestart = session != nil && keyTapEnabled != wantsKey
        lock.unlock()
        if needsRestart {
            stop()
            start()
        }
    }

    /// Releases active taps completely: nothing of fuda stays in the input path.
    func stop() {
        lock.lock()
        let s = session
        session = nil
        lock.unlock()
        controller.cycleCancel()
        s?.stop()
    }

    private func clearSessionIfCurrent(_ s: TapSession) {
        lock.lock()
        if session === s { session = nil }
        lock.unlock()
    }

    private func install(into s: TapSession) -> Bool {
        let ref = Unmanaged.passUnretained(s).toOpaque()
        if s.wantsKeyTap {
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
        }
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

    // MARK: ⌘Tab / ⇧⌘Tab MRU replacement tap

    private func key(_ type: CGEventType, _ event: CGEvent, in s: TapSession) -> Unmanaged<CGEvent>? {
        if reenable(type, in: s) { return Unmanaged.passUnretained(event) }

        if type == .flagsChanged {
            if s.cyclingCmd, !event.flags.contains(.maskCommand) {
                s.cyclingCmd = false
                controller.cycleCommit()
            }
            return Unmanaged.passUnretained(event)
        }

        let keyCode = Int(event.getIntegerValueField(.keyboardEventKeycode))
        if type == .keyUp, s.swallowedKeys.remove(keyCode) != nil { return nil }

        let g = Guards.shared
        guard g.tapsActive, g.canAct, !IsSecureEventInputEnabled() else {
            if s.cyclingCmd { s.cyclingCmd = false; controller.cycleCancel() }
            return Unmanaged.passUnretained(event)
        }

        let f = event.flags
        guard keyCode == kVK_Tab, f.contains(.maskCommand), !f.contains(.maskControl), !f.contains(.maskAlternate) else {
            return Unmanaged.passUnretained(event)
        }
        let sc = Shortcut(keyCode: keyCode, command: true, shift: f.contains(.maskShift))
        guard action(for: sc, in: SettingsStore.shared.value) == .swap else {
            return Unmanaged.passUnretained(event)
        }
        if type == .keyDown {
            s.swallowedKeys.insert(keyCode)
            if event.getIntegerValueField(.keyboardEventAutorepeat) == 0 {
                s.cyclingCmd = true
                controller.cycleStep(forward: !sc.shift)
            }
        }
        return nil
    }
}
