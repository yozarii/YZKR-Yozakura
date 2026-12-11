import AppKit
import IOKit

// Three-finger swipe through Apple's private MultitouchSupport framework.
// The C callback only copies active touch points and hands them to a serial queue.
// If a macOS update breaks the framework, swipe disables itself and shortcuts keep working.

private typealias MTCreateList = @convention(c) () -> Unmanaged<CFArray>?
private typealias MTCallback = @convention(c) (UnsafeMutableRawPointer?, UnsafeMutableRawPointer?, Int32, Double, Int32) -> Int32
private typealias MTRegister = @convention(c) (UnsafeMutableRawPointer, MTCallback) -> Void
private typealias MTUnregister = @convention(c) (UnsafeMutableRawPointer, MTCallback) -> Void
private typealias MTStart = @convention(c) (UnsafeMutableRawPointer, Int32) -> Void
private typealias MTStop = @convention(c) (UnsafeMutableRawPointer) -> Void

private let touchStride = 96  // verified at runtime by TouchPlausibility below
private let offState = 20, offX = 32, offY = 36
private let stateTouching: Int32 = 4

private var activeTrackpadLock = os_unfair_lock()
private var _activeTrackpad: Trackpad?

private func currentTrackpad() -> Trackpad? {
    os_unfair_lock_lock(&activeTrackpadLock)
    defer { os_unfair_lock_unlock(&activeTrackpadLock) }
    return _activeTrackpad
}

private func setCurrentTrackpad(_ tp: Trackpad?) {
    os_unfair_lock_lock(&activeTrackpadLock)
    _activeTrackpad = tp
    os_unfair_lock_unlock(&activeTrackpadLock)
}

private let frameCallback: MTCallback = { _, data, count, _, _ in
    guard let tp = currentTrackpad() else { return 0 }
    guard let data = data, count > 0 else {
        tp.queue.async { tp.feed([], plausible: true) }
        return 0
    }
    var pts: [CGPoint] = []
    pts.reserveCapacity(Int(count))
    var plausible = true
    for i in 0..<Int(count) {
        let base = data + i * touchStride
        let state = base.loadUnaligned(fromByteOffset: offState, as: Int32.self)
        guard state == stateTouching else { continue }  // ignore resting palms and lift-off frames
        let x = base.loadUnaligned(fromByteOffset: offX, as: Float.self)
        let y = base.loadUnaligned(fromByteOffset: offY, as: Float.self)
        if !TouchPlausibility.isValid(x: x, y: y) { plausible = false; break }
        pts.append(CGPoint(x: CGFloat(x), y: CGFloat(y)))
    }
    tp.queue.async { tp.feed(pts, plausible: plausible) }
    return 0
}

final class Trackpad {
    let queue = DispatchQueue(label: "local.yzkr.fuda.trackpad", qos: .userInteractive)
    private var statusLock = os_unfair_lock()
    private var _status = "Not started."
    private var recognizer = SwipeRecognizer()
    private var plausibility = TouchPlausibility()
    private let controller: Controller

    private var lib: UnsafeMutableRawPointer?
    private var createList: MTCreateList?, register: MTRegister?, unregister: MTUnregister?, start: MTStart?, stop: MTStop?
    private var devices: [UnsafeMutableRawPointer] = []
    private var retained: CFArray?
    private var hotplugPort: IONotificationPortRef?
    private var hotplugIterators: [io_iterator_t] = []
    private var wakeToken: NSObjectProtocol?
    private var debounce: DispatchWorkItem?
    private var active = false

    var status: String {
        get { os_unfair_lock_lock(&statusLock); defer { os_unfair_lock_unlock(&statusLock) }; return _status }
        set { os_unfair_lock_lock(&statusLock); _status = newValue; os_unfair_lock_unlock(&statusLock) }
    }

    static var currentStatus: String { currentTrackpad()?.status ?? "Three-finger swipe starts once Accessibility is granted." }

    init(controller: Controller) { self.controller = controller }

    /// Starts (or resumes) swipe handling. Safe to call again after `end()`.
    func begin() {
        setCurrentTrackpad(self)
        active = true
        if lib == nil {
            lib = dlopen("/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport", RTLD_NOW)
            func sym<T>(_ n: String, _ t: T.Type) -> T? { lib.flatMap { dlsym($0, n) }.map { unsafeBitCast($0, to: T.self) } }
            createList = sym("MTDeviceCreateList", MTCreateList.self)
            register = sym("MTRegisterContactFrameCallback", MTRegister.self)
            unregister = sym("MTUnregisterContactFrameCallback", MTUnregister.self)
            start = sym("MTDeviceStart", MTStart.self)
            stop = sym("MTDeviceStop", MTStop.self)
        }
        guard createList != nil, register != nil, start != nil, stop != nil else {
            status = "Three-finger swipe is unavailable: this macOS version changed MultitouchSupport. Shortcuts still work."
            NSLog("fuda: MultitouchSupport symbols missing; swipe disabled")
            return
        }
        queue.async { [self] in
            recognizer = SwipeRecognizer()
            plausibility = TouchPlausibility()
            warned = false
        }
        restartDevices()
        if wakeToken == nil {
            wakeToken = NSWorkspace.shared.notificationCenter.addObserver(
                forName: NSWorkspace.didWakeNotification, object: nil, queue: .main
            ) { [weak self] _ in self?.scheduleRestart() }
        }
        watchHotplug()
    }

    /// Stops every device, callback, wake observer, and IOKit hotplug hook cleanly.
    func end() {
        active = false
        debounce?.cancel()
        debounce = nil
        stopDevices()
        if let token = wakeToken {
            NSWorkspace.shared.notificationCenter.removeObserver(token)
            wakeToken = nil
        }
        stopHotplug()
        status = "Stopped."
    }

    /// Wake and Apple Multitouch trackpad connect or disconnect all end here, debounced.
    private func scheduleRestart() {
        debounce?.cancel()
        let w = DispatchWorkItem { [weak self] in self?.restartDevices() }
        debounce = w
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.0, execute: w)
    }

    private func stopDevices() {
        for d in devices { unregister?(d, frameCallback); stop?(d) }
        devices = []
        retained = nil
    }

    private func restartDevices() {
        guard active, let createList = createList, let register = register, let start = start else { return }
        stopDevices()
        if let list = createList()?.takeRetainedValue() {
            for i in 0..<CFArrayGetCount(list) {
                guard let d = CFArrayGetValueAtIndex(list, i) else { continue }
                let dev = UnsafeMutableRawPointer(mutating: d)
                register(dev, frameCallback)
                start(dev, 0)
                devices.append(dev)
            }
            // The list owns the devices; keep it alive while they run.
            retained = list
        }
        status = devices.isEmpty ? "No trackpad found." : "Three-finger swipe is active on \(devices.count) device(s)."
    }

    /// Watches Apple Multitouch devices appearing or disappearing (built-in and Bluetooth/USB Magic Trackpad).
    private func watchHotplug() {
        guard hotplugPort == nil, let port = IONotificationPortCreate(kIOMainPortDefault) else { return }
        hotplugPort = port
        CFRunLoopAddSource(CFRunLoopGetMain(), IONotificationPortGetRunLoopSource(port).takeUnretainedValue(), .defaultMode)
        let me = Unmanaged.passUnretained(self).toOpaque()
        let cb: IOServiceMatchingCallback = { refcon, iterator in
            while case let s = IOIteratorNext(iterator), s != 0 { IOObjectRelease(s) }  // drain, or no more events
            guard let refcon = refcon else { return }
            Unmanaged<Trackpad>.fromOpaque(refcon).takeUnretainedValue().scheduleRestart()
        }
        for kind in [kIOFirstMatchNotification, kIOTerminatedNotification] {
            var it: io_iterator_t = 0
            if IOServiceAddMatchingNotification(port, kind, IOServiceMatching("AppleMultitouchDevice"), cb, me, &it) == KERN_SUCCESS {
                while case let s = IOIteratorNext(it), s != 0 { IOObjectRelease(s) }
                hotplugIterators.append(it)
            }
        }
    }

    private func stopHotplug() {
        for it in hotplugIterators { IOObjectRelease(it) }
        hotplugIterators = []
        if let port = hotplugPort {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), IONotificationPortGetRunLoopSource(port).takeUnretainedValue(), .defaultMode)
            IONotificationPortDestroy(port)
            hotplugPort = nil
        }
    }

    // MARK: runs on `queue`

    private var warned = false

    fileprivate func feed(_ points: [CGPoint], plausible: Bool) {
        if plausibility.record(plausible: plausible) {
            layoutLooksWrong()
            return
        }
        guard plausible else { return }
        let s = SettingsStore.shared.value
        guard Guards.shared.canAct, s.swipeEnabled, let dir = recognizer.feed(points) else { return }
        switch dir {
        case .down: controller.flip()
        case .up: if s.swipeUpReverse { controller.reverseFlip() }
        }
    }

    private func layoutLooksWrong() {
        guard !warned else { return }
        warned = true
        status = "Three-finger swipe is off: touch data looked unexpected on this macOS version."
        NSLog("fuda: touch layout implausible; swipe disabled")
        DispatchQueue.main.async { [weak self] in self?.stopDevices() }
    }
}
