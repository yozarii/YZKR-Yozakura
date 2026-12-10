import AppKit
import ApplicationServices

// Accessibility window access. Window rectangles use top-left origin screen coordinates.
// Logs may record bundle IDs, app names and window IDs, never window titles.

@_silgen_name("_AXUIElementGetWindow")
private func _AXUIElementGetWindow(_ element: AXUIElement, _ id: UnsafeMutablePointer<CGWindowID>) -> AXError

let axTimeout: Float = 0.25

struct Window {
    let element: AXUIElement
    let windowID: CGWindowID?
    let pid: pid_t
    let bundleID: String
    let app: String
}

// MARK: attribute helpers

/// Accessibility calls into our own process run the target's handler on the calling thread, and
/// AppKit windows must be touched on the main thread. All AX access to a window of this process
/// therefore hops to main; other apps are called directly from the work queue.
func axCall<T>(_ el: AXUIElement, _ f: () -> T) -> T {
    var pid: pid_t = 0
    AXUIElementGetPid(el, &pid)
    if pid == getpid(), !Thread.isMainThread { return DispatchQueue.main.sync(execute: f) }
    return f()
}

func axValue<T>(_ el: AXUIElement, _ attr: String) -> T? {
    var ref: CFTypeRef?
    guard axCall(el, { AXUIElementCopyAttributeValue(el, attr as CFString, &ref) }) == .success, let v = ref else { return nil }
    return v as? T
}

func axBool(_ el: AXUIElement, _ attr: String) -> Bool? {
    guard let n: NSNumber = axValue(el, attr) else { return nil }
    return n.boolValue
}

func axFrame(_ el: AXUIElement) -> CGRect? {
    guard let p: AXValue = axValue(el, kAXPositionAttribute),
          let s: AXValue = axValue(el, kAXSizeAttribute) else { return nil }
    var pt = CGPoint.zero, sz = CGSize.zero
    guard AXValueGetValue(p, .cgPoint, &pt), AXValueGetValue(s, .cgSize, &sz) else { return nil }
    return CGRect(origin: pt, size: sz)
}

func axWindowID(_ el: AXUIElement) -> CGWindowID? {
    var id: CGWindowID = 0
    return axCall(el, { _AXUIElementGetWindow(el, &id) }) == .success && id != 0 ? id : nil
}

// MARK: enumeration

/// A standard, visible, non-minimized window with a real size.
private func standardWindow(_ el: AXUIElement, of app: NSRunningApplication) -> Window? {
    guard let role: String = axValue(el, kAXRoleAttribute), role == kAXWindowRole,
          let sub: String = axValue(el, kAXSubroleAttribute), sub == kAXStandardWindowSubrole,
          axBool(el, kAXMinimizedAttribute) != true,
          let f = axFrame(el), f.width > 0, f.height > 0 else { return nil }
    return Window(element: el, windowID: axWindowID(el), pid: app.processIdentifier,
                  bundleID: app.bundleIdentifier ?? "", app: app.localizedName ?? "")
}

func windows(of app: NSRunningApplication) -> [Window] {
    let el = AXUIElementCreateApplication(app.processIdentifier)
    AXUIElementSetMessagingTimeout(el, axTimeout)
    guard let list: [AXUIElement] = axValue(el, kAXWindowsAttribute) else { return [] }
    return list.compactMap { standardWindow($0, of: app) }
}

/// Front-to-back order of on-screen windows, used only to seed the deck.
private func zOrder() -> [CGWindowID] {
    let info = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    return info.compactMap { ($0[kCGWindowNumber as String] as? NSNumber)?.uint32Value }
}

/// All live normal-layer window IDs and their owning PIDs across every Space (fast WindowServer query).
private func normalWindowInventory() -> (ids: Set<CGWindowID>, pids: Set<pid_t>) {
    let info = CGWindowListCopyWindowInfo([.optionAll, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    var ids = Set<CGWindowID>()
    var pids = Set<pid_t>()
    for w in info {
        guard (w[kCGWindowLayer as String] as? NSNumber)?.intValue == 0 else { continue }
        if let id = (w[kCGWindowNumber as String] as? NSNumber)?.uint32Value { ids.insert(id) }
        if let pid = (w[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value { pids.insert(pid) }
    }
    return (ids, pids)
}

/// All currently existing normal-layer window IDs across all Spaces, used to prune closed windows
/// without discarding tracking for windows on other Spaces.
func allLiveWindowIDs() -> Set<CGWindowID> {
    normalWindowInventory().ids
}

/// Standard windows of the current desktop, front to back. Windows of hidden apps are excluded.
/// Regular apps are always queried; accessory (menu bar) apps are queried only when WindowServer
/// reports they actually own a normal-layer window (avoids dozens of wasted AX IPC round-trips).
func currentWindows() -> [Window] {
    let normalPIDs = normalWindowInventory().pids
    let apps = NSWorkspace.shared.runningApplications.filter { app in
        guard !app.isHidden, !app.isTerminated, app.activationPolicy != .prohibited else { return false }
        return app.activationPolicy == .regular || normalPIDs.contains(app.processIdentifier)
    }
    let all = apps.flatMap { windows(of: $0) }
    let z = zOrder()
    var rank: [CGWindowID: Int] = [:]
    for (i, id) in z.enumerated() where rank[id] == nil { rank[id] = i }
    return all.enumerated().sorted { a, b in
        let ia = a.element.windowID.flatMap { rank[$0] } ?? Int.max
        let ib = b.element.windowID.flatMap { rank[$0] } ?? Int.max
        return ia != ib ? ia < ib : a.offset < b.offset
    }.map { $0.element }
}

func focusedWindow() -> Window? {
    guard let app = NSWorkspace.shared.frontmostApplication else { return nil }
    let el = AXUIElementCreateApplication(app.processIdentifier)
    AXUIElementSetMessagingTimeout(el, axTimeout)
    guard let w: AXUIElement = axValue(el, kAXFocusedWindowAttribute) else { return nil }
    return standardWindow(w, of: app)
}

/// Any window of a running app, standard or not (for placement decisions).
func makeWindow(_ el: AXUIElement, pid: pid_t) -> Window? {
    guard let app = NSRunningApplication(processIdentifier: pid) else { return nil }
    return Window(element: el, windowID: axWindowID(el), pid: pid,
                  bundleID: app.bundleIdentifier ?? "", app: app.localizedName ?? "")
}

func traits(of w: Window) -> WindowTraits {
    var settable: DarwinBoolean = false
    axCall(w.element) { _ = AXUIElementIsAttributeSettable(w.element, kAXSizeAttribute as CFString, &settable) }
    let sub: String? = axValue(w.element, kAXSubroleAttribute)
    let fsButton: AXUIElement? = axValue(w.element, kAXFullScreenButtonAttribute)
    return WindowTraits(bundleID: w.bundleID, standard: sub == kAXStandardWindowSubrole,
                        resizable: settable.boolValue, hasFullScreenButton: fsButton != nil,
                        title: axValue(w.element, kAXTitleAttribute) ?? "")
}

/// Applies a frame in Position → Size → Position order (macOS clamps size to the current screen
/// before moving, and clamps position when moved before shrinking). Apps exposing
/// `AXEnhancedUserInterface` get it switched off for the duration. Returns the frame read back.
@discardableResult
func setFrame(_ w: Window, _ r: CGRect) -> CGRect? {
    let appEl = AXUIElementCreateApplication(w.pid)
    AXUIElementSetMessagingTimeout(appEl, axTimeout)
    let enhanced = axBool(appEl, "AXEnhancedUserInterface") == true
    if enhanced { axCall(appEl) { _ = AXUIElementSetAttributeValue(appEl, "AXEnhancedUserInterface" as CFString, kCFBooleanFalse) } }
    defer { if enhanced { axCall(appEl) { _ = AXUIElementSetAttributeValue(appEl, "AXEnhancedUserInterface" as CFString, kCFBooleanTrue) } } }
    setPosition(w, r.origin)
    var size = r.size
    if let v = AXValueCreate(.cgSize, &size) { axCall(w.element) { _ = AXUIElementSetAttributeValue(w.element, kAXSizeAttribute as CFString, v) } }
    setPosition(w, r.origin)
    return axFrame(w.element)
}

func setPosition(_ w: Window, _ p: CGPoint) {
    var p = p
    if let v = AXValueCreate(.cgPoint, &p) { axCall(w.element) { _ = AXUIElementSetAttributeValue(w.element, kAXPositionAttribute as CFString, v) } }
}

func mouseButtonDown() -> Bool {
    [CGMouseButton.left, .right, .center].contains { CGEventSource.buttonState(.combinedSessionState, button: $0) }
}

func isFullScreen(_ w: Window) -> Bool {
    axBool(w.element, "AXFullScreen") == true
}

func bringForward(_ w: Window) {
    let app = NSRunningApplication(processIdentifier: w.pid)
    app?.activate()
    axCall(w.element) {
        AXUIElementPerformAction(w.element, kAXRaiseAction as CFString)
        AXUIElementSetAttributeValue(w.element, kAXMainAttribute as CFString, kCFBooleanTrue)
        AXUIElementSetAttributeValue(w.element, kAXFocusedAttribute as CFString, kCFBooleanTrue)
    }
}

// MARK: observers (main run loop, no polling)

/// One AXObserver per app, attached and torn down from NSWorkspace launch/terminate notifications.
final class AppWatcher {
    /// (notification, element, pid) — called on the main thread.
    var onEvent: (String, AXUIElement, pid_t) -> Void = { _, _, _ in }
    private var observers: [pid_t: AXObserver] = [:]
    private let notifications = [kAXFocusedWindowChangedNotification, kAXMainWindowChangedNotification, kAXWindowCreatedNotification]
    private var tokens: [NSObjectProtocol] = []

    func start() {
        let nc = NSWorkspace.shared.notificationCenter
        tokens.append(nc.addObserver(forName: NSWorkspace.didLaunchApplicationNotification, object: nil, queue: .main) { [weak self] n in
            if let a = n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication { self?.attach(a) }
        })
        tokens.append(nc.addObserver(forName: NSWorkspace.didTerminateApplicationNotification, object: nil, queue: .main) { [weak self] n in
            if let a = n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication { self?.detach(a.processIdentifier) }
        })
        NSWorkspace.shared.runningApplications.forEach(attach)
    }

    func stop() {
        tokens.forEach { NSWorkspace.shared.notificationCenter.removeObserver($0) }
        tokens = []
        observers.keys.forEach(detach)
    }

    private func attach(_ app: NSRunningApplication) {
        let pid = app.processIdentifier
        // Menu bar (accessory) apps count too: their standard windows, such as Preferences, are cards.
        guard app.activationPolicy != .prohibited, observers[pid] == nil else { return }
        var obs: AXObserver?
        let cb: AXObserverCallback = { _, element, note, refcon in
            guard let refcon = refcon else { return }
            var pid: pid_t = 0
            AXUIElementGetPid(element, &pid)
            Unmanaged<AppWatcher>.fromOpaque(refcon).takeUnretainedValue().onEvent(note as String, element, pid)
        }
        guard AXObserverCreate(pid, cb, &obs) == .success, let o = obs else { return }
        let el = AXUIElementCreateApplication(pid)
        let me = Unmanaged.passUnretained(self).toOpaque()
        for n in notifications { AXObserverAddNotification(o, el, n as CFString, me) }
        CFRunLoopAddSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(o), .defaultMode)
        observers[pid] = o
    }

    private func detach(_ pid: pid_t) {
        guard let o = observers.removeValue(forKey: pid) else { return }
        CFRunLoopRemoveSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(o), .defaultMode)
    }
}
