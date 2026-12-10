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

private let touchStride = 96  // verified at runtime by plausibility checks below
private let offState = 20, offX = 32, offY = 36
private let stateTouching: Int32 = 4

/// Only the main-thread-created singleton is referenced from the C callback.
private var activeTrackpad: Trackpad?

private let frameCallback: MTCallback = { _, data, count, _, _ in
    guard let data = data, count > 0 else { activeTrackpad?.queue.async { activeTrackpad?.feed([]) }; return 0 }
    var pts: [CGPoint] = []
    var plausible = true
    for i in 0..<Int(count) {
        let base = data + i * touchStride
        let state = base.load(fromByteOffset: offState, as: Int32.self)
        guard state == stateTouching else { continue }  // ignore resting palms and lift-off frames
        let x = base.load(fromByteOffset: offX, as: Float.self), y = base.load(fromByteOffset: offY, as: Float.self)
        if !(0...1).contains(x) || !(0...1).contains(y) { plausible = false; break }
        pts.append(CGPoint(x: CGFloat(x), y: CGFloat(y)))
    }
    let tp = activeTrackpad
    tp?.queue.async { plausible ? tp?.feed(pts) : tp?.layoutLooksWrong() }
    return 0
}

final class Trackpad {
    let queue = DispatchQueue(label: "local.yzkr.fuda.trackpad", qos: .userInteractive)
    private(set) var status = "Not started."
    private var recognizer = SwipeRecognizer()
    private let controller: Controller

    private var lib: UnsafeMutableRawPointer?
    private var createList: MTCreateList?, register: MTRegister?, unregister: MTUnregister?, start: MTStart?, stop: MTStop?
    private var devices: [UnsafeMutableRawPointer] = []
    private var hotplugPort: IONotificationPortRef?
    private var debounce: DispatchWorkItem?

    static var currentStatus: String { activeTrackpad?.status ?? "Three-finger swipe starts once Accessibility is granted." }

    init(controller: Controller) { self.controller = controller }

    private var setUp = false
    private var active = false

    /// Starts (or resumes) swipe handling. Safe to call again after `stop()`.
    func begin() {
        activeTrackpad = self
        active = true
        guard !setUp else { restartDevices(); return }
        setUp = true
        lib = dlopen("/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport", RTLD_NOW)
        func sym<T>(_ n: String, _ t: T.Type) -> T? { lib.flatMap { dlsym($0, n) }.map { unsafeBitCast($0, to: T.self) } }
        createList = sym("MTDeviceCreateList", MTCreateList.self)
        register = sym("MTRegisterContactFrameCallback", MTRegister.self)
        unregister = sym("MTUnregisterContactFrameCallback", MTUnregister.self)
        start = sym("MTDeviceStart", MTStart.self)
        stop = sym("MTDeviceStop", MTStop.self)
        guard createList != nil, register != nil, start != nil, stop != nil else {
            status = "Three-finger swipe is unavailable: this macOS version changed MultitouchSupport. Shortcuts still work."
            NSLog("fuda: MultitouchSupport symbols missing; swipe disabled")
            return
        }
        restartDevices()
        let nc = NSWorkspace.shared.notificationCenter
        nc.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { [weak self] _ in self?.scheduleRestart() }
        watchHotplug()
    }

    /// Stops every device and its callback. Used when Accessibility is revoked and on quit.
    func end() {
        active = false
        debounce?.cancel()
        for d in devices { unregister?(d, frameCallback); stop?(d) }
        devices = []
        status = "Stopped."
    }

    /// Wake and Bluetooth/USB trackpad connect or disconnect all end here, debounced.
    private func scheduleRestart() {
        debounce?.cancel()
        let w = DispatchWorkItem { [weak self] in self?.restartDevices() }
        debounce = w
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.0, execute: w)
    }

    private func restartDevices() {
        guard active, let createList = createList, let register = register, let start = start, let stop = stop else { return }
        for d in devices { unregister?(d, frameCallback); stop(d) }
        devices = []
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
    private var retained: CFArray?

    /// IOKit publishes a service for every HID device that appears or goes away. Listening does not
    /// open the devices, so no extra permission is involved.
    private func watchHotplug() {
        guard let port = IONotificationPortCreate(kIOMainPortDefault) else { return }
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
            if IOServiceAddMatchingNotification(port, kind, IOServiceMatching("IOHIDDevice"), cb, me, &it) == KERN_SUCCESS {
                while case let s = IOIteratorNext(it), s != 0 { IOObjectRelease(s) }
            }
        }
    }

    // MARK: runs on `queue`

    fileprivate func feed(_ points: [CGPoint]) {
        let s = SettingsStore.shared.value
        guard Guards.shared.canAct, s.swipeEnabled, let dir = recognizer.feed(points) else { return }
        switch dir {
        case .down: controller.flip()
        case .up: if s.swipeUpReverse { controller.reverseFlip() }
        }
    }

    private var warned = false
    fileprivate func layoutLooksWrong() {
        guard !warned else { return }
        warned = true
        status = "Three-finger swipe is off: touch data looked unexpected on this macOS version."
        NSLog("fuda: touch layout implausible; swipe disabled")
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            for d in self.devices { self.unregister?(d, frameCallback); self.stop?(d) }
            self.devices = []
        }
    }
}
