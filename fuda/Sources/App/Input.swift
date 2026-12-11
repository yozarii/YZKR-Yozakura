import AppKit
import Carbon.HIToolbox
import os

private let hotKeySignature: OSType = 0x46554441  // "FUDA"
private let inputLog = Logger(subsystem: "local.yzkr.fuda", category: "input")

/// Disables/restores macOS WindowServer's native `⌘Tab` (ID 1) and `⇧⌘Tab` (ID 2) symbolic hotkeys
/// while `fuda` owns `⌘Tab`. Verifies each ID maps to `kVK_Tab` before touching it and always restores
/// on pause, panic reset, Accessibility loss, or quit.
private enum NativeCmdTab {
    private typealias GetVal = @convention(c) (Int32, UnsafeMutablePointer<UInt16>, UnsafeMutablePointer<UInt16>, UnsafeMutablePointer<UInt32>) -> CGError
    private typealias SetEn = @convention(c) (Int32, Bool) -> CGError

    private static let fns: (get: GetVal, set: SetEn)? = {
        let lib = dlopen("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics", RTLD_NOW)
            ?? dlopen("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", RTLD_NOW)
        guard let lib = lib,
              let g = dlsym(lib, "CGSGetSymbolicHotKeyValue"),
              let s = dlsym(lib, "CGSSetSymbolicHotKeyEnabled") else { return nil }
        return (unsafeBitCast(g, to: GetVal.self), unsafeBitCast(s, to: SetEn.self))
    }()

    private static var suppressed = false

    static func setSuppressed(_ hide: Bool) {
        guard hide != suppressed, let fns = fns else { return }
        for id: Int32 in [1, 2] {
            var ch: UInt16 = 0, vk: UInt16 = 0, mod: UInt32 = 0
            if fns.get(id, &ch, &vk, &mod) == .success, vk == UInt16(kVK_Tab) {
                let err = fns.set(id, !hide)
                if err != .success {
                    inputLog.error("CGSSetSymbolicHotKeyEnabled(\(id, privacy: .public)) failed err=\(err.rawValue, privacy: .public)")
                }
            }
        }
        suppressed = hide
        inputLog.notice("native Cmd+Tab MRU suppressed=\(hide, privacy: .public)")
    }
}

/// All global shortcuts via macOS Carbon `RegisterEventHotKey` (the same OS-level mechanism Hammerspoon uses).
/// Handles `⌘Tab` / `⇧⌘Tab` (after suppressing WindowServer's native MRU hotkeys), `⌥Tab` / `⇧⌥Tab`,
/// window actions, and panic chord with zero keystroke `CGEventTap` overhead.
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
        NativeCmdTab.setSuppressed(false)
        if let h = handlerRef {
            RemoveEventHandler(h)
            handlerRef = nil
        }
    }

    /// Re-registers all shortcuts from current settings, or restores native hotkeys while paused/recording/untrusted.
    func sync() {
        guard running else { return }
        unregisterAll()
        let g = Guards.shared
        guard g.trusted, !g.paused, !g.recording else {
            NativeCmdTab.setSuppressed(false)
            return
        }
        let s = SettingsStore.shared.value
        let takeCmdTab = s.replaceCmdTab && s.shortcuts[.swap] == .cmdTab
        NativeCmdTab.setSuppressed(takeCmdTab)

        var nextID: UInt32 = 1
        func register(_ act: Action, keyCode: Int, mods: UInt32) {
            var ref: EventHotKeyRef?
            let hkID = EventHotKeyID(signature: hotKeySignature, id: nextID)
            let status = RegisterEventHotKey(UInt32(keyCode), mods, hkID, GetEventDispatcherTarget(), 0, &ref)
            if status == noErr, let r = ref {
                hotKeyRefs.append(r)
                idToAction[nextID] = act
                nextID += 1
            } else {
                inputLog.error("RegisterEventHotKey failed act=\(act.rawValue, privacy: .public) status=\(status, privacy: .public)")
            }
        }

        for act in Action.allCases {
            guard let sc = s.shortcuts[act] else { continue }
            if act == .swap, sc == .cmdTab, !s.replaceCmdTab { continue }
            register(act, keyCode: sc.keyCode, mods: carbonModifiers(sc))
            // Also register ⇧⌘Tab as the same immediate 2-card swap when replacing ⌘Tab.
            if act == .swap, sc == .cmdTab, s.replaceCmdTab {
                register(.swap, keyCode: kVK_Tab, mods: UInt32(cmdKey | shiftKey))
            }
        }
        inputLog.notice("hotkeys ready count=\(self.hotKeyRefs.count, privacy: .public) takeCmdTab=\(takeCmdTab, privacy: .public)")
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
            g.paused = true
            NotificationCenter.default.post(name: .fudaPaused, object: nil)
            return
        }
        guard g.canAct else { return }
        controller.perform(act)
    }
}

/// Mouse-only event tap on a dedicated `.userInteractive` thread:
/// rewrites left-edge pointer events (no cursor warp) and records user drags so placement never fights a drag.
final class Input {
    private let lock = NSLock()
    private var session: TapSession?

    private final class TapSession {
        weak var owner: Input?
        let lock = NSLock()
        var runLoop: CFRunLoop?
        var mouseTap: CFMachPort?
        var stopped = false

        init(owner: Input) { self.owner = owner }

        func stop() {
            lock.lock()
            stopped = true
            let rl = runLoop
            lock.unlock()
            guard let rl = rl else { return }
            CFRunLoopPerformBlock(rl, CFRunLoopMode.commonModes.rawValue) { [self] in
                if let tap = mouseTap {
                    CGEvent.tapEnable(tap: tap, enable: false)
                    CFMachPortInvalidate(tap)
                }
                mouseTap = nil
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

    /// Releases the mouse tap completely: nothing of fuda stays in the pointer path.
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
        guard let tap = s.mouseTap else { return false }
        let src = CFMachPortCreateRunLoopSource(nil, tap, 0)
        CFRunLoopAddSource(CFRunLoopGetCurrent(), src, .commonModes)
        CGEvent.tapEnable(tap: tap, enable: true)
        return true
    }

    private func mouse(_ type: CGEventType, _ event: CGEvent, in s: TapSession) -> Unmanaged<CGEvent>? {
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            guard AXIsProcessTrusted() else {
                Guards.shared.trusted = false
                DispatchQueue.main.async { NotificationCenter.default.post(name: .fudaTrustLost, object: nil) }
                return Unmanaged.passUnretained(event)
            }
            if let tap = s.mouseTap { CGEvent.tapEnable(tap: tap, enable: true) }
            return Unmanaged.passUnretained(event)
        }
        if type == .leftMouseDragged { Guards.shared.noteDrag() }
        let snap = Guards.shared.mouseSnapshot
        guard snap.active,
              let p = clampLeftEdge(event.location, displays: snap.displayFrames, width: snap.edgeWidth) else {
            return Unmanaged.passUnretained(event)
        }
        event.location = p
        return Unmanaged.passUnretained(event)
    }
}
