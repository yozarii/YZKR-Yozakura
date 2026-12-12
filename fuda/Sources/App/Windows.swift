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

/// Runs `f` on the main thread when called from a background queue.
private func onMain<T>(_ f: () -> T) -> T {
    if Thread.isMainThread { return f() }
    return DispatchQueue.main.sync(execute: f)
}

private func appKitToTopLeft(_ r: NSRect) -> CGRect {
    let h = NSScreen.screens.first?.frame.height ?? 0
    return CGRect(x: r.minX, y: h - r.maxY, width: r.width, height: r.height)
}

private func topLeftToAppKit(_ r: CGRect) -> NSRect {
    let h = NSScreen.screens.first?.frame.height ?? 0
    return NSRect(x: r.minX, y: h - r.maxY, width: r.width, height: r.height)
}

private func selfNSWindow(for windowID: CGWindowID?) -> NSWindow? {
    guard let id = windowID else { return nil }
    return NSApp.windows.first { validCGWindowID($0.windowNumber) == id }
}

/// Standard visible windows owned by fuda itself, read directly via AppKit (zero self-process AX IPC).
private func selfWindows() -> [Window] {
    onMain {
        let pid = getpid()
        let bid = Bundle.main.bundleIdentifier ?? "local.yzkr.fuda"
        let name = ProcessInfo.processInfo.processName
        let appEl = AXUIElementCreateApplication(pid)
        return NSApp.windows.compactMap { w in
            guard w.isVisible, !w.isMiniaturized, w.styleMask.contains(.titled),
                  let wid = validCGWindowID(w.windowNumber),
                  w.frame.width > 0, w.frame.height > 0 else { return nil }
            return Window(element: appEl, windowID: wid, pid: pid, bundleID: bid, app: name)
        }
    }
}

private func selfFocusedWindow() -> Window? {
    onMain {
        guard let w = NSApp.keyWindow ?? NSApp.mainWindow,
              w.isVisible, !w.isMiniaturized, w.styleMask.contains(.titled),
              let wid = validCGWindowID(w.windowNumber),
              w.frame.width > 0, w.frame.height > 0 else { return nil }
        let pid = getpid()
        let bid = Bundle.main.bundleIdentifier ?? "local.yzkr.fuda"
        let name = ProcessInfo.processInfo.processName
        return Window(element: AXUIElementCreateApplication(pid), windowID: wid,
                      pid: pid, bundleID: bid, app: name)
    }
}

func axValue<T>(_ el: AXUIElement, _ attr: String) -> T? {
    var ref: CFTypeRef?
    guard AXUIElementCopyAttributeValue(el, attr as CFString, &ref) == .success, let v = ref else { return nil }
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

func windowFrame(_ w: Window) -> CGRect? {
    if w.pid == getpid() {
        return onMain { selfNSWindow(for: w.windowID).map { appKitToTopLeft($0.frame) } }
    }
    return axFrame(w.element)
}

func axWindowID(_ el: AXUIElement) -> CGWindowID? {
    var id: CGWindowID = 0
    return _AXUIElementGetWindow(el, &id) == .success && id != 0 ? id : nil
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
    if app.processIdentifier == getpid() { return selfWindows() }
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
/// Only queries apps that WindowServer reports own a normal-layer window (plus fuda itself),
/// avoiding wasted AX IPC round-trips to windowless background apps.
func currentWindows() -> [Window] {
    let normalPIDs = normalWindowInventory().pids
    let myPID = getpid()
    let apps = NSWorkspace.shared.runningApplications.filter { app in
        guard !app.isHidden, !app.isTerminated, app.activationPolicy != .prohibited else { return false }
        return app.processIdentifier == myPID || normalPIDs.contains(app.processIdentifier)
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
    if app.processIdentifier == getpid() { return selfFocusedWindow() }
    let el = AXUIElementCreateApplication(app.processIdentifier)
    AXUIElementSetMessagingTimeout(el, axTimeout)
    if let w: AXUIElement = axValue(el, kAXFocusedWindowAttribute), let std = standardWindow(w, of: app) {
        return std
    }
    // Electron/Chromium apps can focus a non-standard child/popover while keeping their main window in kAXMainWindowAttribute.
    if let w: AXUIElement = axValue(el, kAXMainWindowAttribute), let std = standardWindow(w, of: app) {
        return std
    }
    return nil
}

/// Any window of a running app, standard or not (for placement decisions).
func makeWindow(_ el: AXUIElement, pid: pid_t) -> Window? {
    guard pid != getpid(), let app = NSRunningApplication(processIdentifier: pid) else { return nil }
    return Window(element: el, windowID: axWindowID(el), pid: pid,
                  bundleID: app.bundleIdentifier ?? "", app: app.localizedName ?? "")
}

func traits(of w: Window) -> WindowTraits {
    if w.pid == getpid() {
        return onMain {
            let win = selfNSWindow(for: w.windowID)
            let resizable = win?.styleMask.contains(.resizable) ?? false
            let standard = win?.styleMask.contains(.titled) ?? false
            return WindowTraits(bundleID: w.bundleID, standard: standard, resizable: resizable,
                                hasFullScreenButton: false, title: win?.title ?? "")
        }
    }
    var settable: DarwinBoolean = false
    _ = AXUIElementIsAttributeSettable(w.element, kAXSizeAttribute as CFString, &settable)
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
    if w.pid == getpid() {
        return onMain {
            guard let win = selfNSWindow(for: w.windowID) else { return nil }
            win.setFrame(topLeftToAppKit(r), display: true)
            return appKitToTopLeft(win.frame)
        }
    }
    let appEl = AXUIElementCreateApplication(w.pid)
    AXUIElementSetMessagingTimeout(appEl, axTimeout)
    let enhanced = axBool(appEl, "AXEnhancedUserInterface") == true
    if enhanced { _ = AXUIElementSetAttributeValue(appEl, "AXEnhancedUserInterface" as CFString, kCFBooleanFalse) }
    defer { if enhanced { _ = AXUIElementSetAttributeValue(appEl, "AXEnhancedUserInterface" as CFString, kCFBooleanTrue) } }
    setPosition(w, r.origin)
    var size = r.size
    if let v = AXValueCreate(.cgSize, &size) { _ = AXUIElementSetAttributeValue(w.element, kAXSizeAttribute as CFString, v) }
    setPosition(w, r.origin)
    return axFrame(w.element)
}

func setPosition(_ w: Window, _ p: CGPoint) {
    if w.pid == getpid() {
        onMain {
            guard let win = selfNSWindow(for: w.windowID) else { return }
            var f = appKitToTopLeft(win.frame)
            f.origin = p
            win.setFrame(topLeftToAppKit(f), display: true)
        }
        return
    }
    var p = p
    if let v = AXValueCreate(.cgPoint, &p) { _ = AXUIElementSetAttributeValue(w.element, kAXPositionAttribute as CFString, v) }
}

func mouseButtonDown() -> Bool {
    [CGMouseButton.left, .right, .center].contains { CGEventSource.buttonState(.combinedSessionState, button: $0) }
}

func isFullScreen(_ w: Window) -> Bool {
    if w.pid == getpid() {
        return onMain { selfNSWindow(for: w.windowID)?.styleMask.contains(.fullScreen) == true }
    }
    return axBool(w.element, "AXFullScreen") == true
}

func bringForward(_ w: Window) {
    if w.pid == getpid() {
        DispatchQueue.main.async {
            if let win = selfNSWindow(for: w.windowID) {
                NSApp.activate(ignoringOtherApps: true)
                win.makeKeyAndOrderFront(nil)
            }
        }
        return
    }
    // Promote target application first so Stage Manager transitions cleanly, then raise the specific card.
    let appEl = AXUIElementCreateApplication(w.pid)
    AXUIElementSetMessagingTimeout(appEl, axTimeout)
    if let app = NSRunningApplication(processIdentifier: w.pid) {
        // When leaving fuda's own Preferences window, yield cooperative activation explicitly.
        if NSWorkspace.shared.frontmostApplication?.processIdentifier == getpid() {
            onMain {
                if #available(macOS 14.0, *) { NSApp.yieldActivation(to: app) }
            }
        }
        app.activate()
    }
    AXUIElementSetAttributeValue(appEl, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
    AXUIElementPerformAction(w.element, kAXRaiseAction as CFString)
    AXUIElementSetAttributeValue(w.element, kAXMainAttribute as CFString, kCFBooleanTrue)
    AXUIElementSetAttributeValue(w.element, kAXFocusedAttribute as CFString, kCFBooleanTrue)
}

// MARK: observers (main run loop, no polling)

/// One AXObserver per external app, plus NSWorkspace activation/launch and in-process window hooks.
final class AppWatcher {
    /// (notification, element, pid) — called on the main thread.
    var onEvent: (String, AXUIElement, pid_t) -> Void = { _, _, _ in }
    var onFocusChange: () -> Void = {}
    var onAppLaunch: (NSRunningApplication) -> Void = { _ in }
    private var observers: [pid_t: AXObserver] = [:]
    private let notifications = [kAXFocusedWindowChangedNotification, kAXMainWindowChangedNotification, kAXWindowCreatedNotification]
    private var workspaceTokens: [NSObjectProtocol] = []
    private var localTokens: [NSObjectProtocol] = []

    func start() {
        let ws = NSWorkspace.shared.notificationCenter
        workspaceTokens.append(ws.addObserver(forName: NSWorkspace.didLaunchApplicationNotification, object: nil, queue: .main) { [weak self] n in
            guard let a = n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication else { return }
            self?.attach(a)
            self?.onAppLaunch(a)
        })
        workspaceTokens.append(ws.addObserver(forName: NSWorkspace.didTerminateApplicationNotification, object: nil, queue: .main) { [weak self] n in
            if let a = n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication { self?.detach(a.processIdentifier) }
        })
        workspaceTokens.append(ws.addObserver(forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main) { [weak self] _ in
            self?.onFocusChange()
        })

        let nc = NotificationCenter.default
        for name in [NSWindow.didBecomeKeyNotification, NSWindow.didBecomeMainNotification] {
            localTokens.append(nc.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                self?.onFocusChange()
            })
        }

        NSWorkspace.shared.runningApplications.forEach(attach)
    }

    func stop() {
        workspaceTokens.forEach { NSWorkspace.shared.notificationCenter.removeObserver($0) }
        workspaceTokens = []
        localTokens.forEach { NotificationCenter.default.removeObserver($0) }
        localTokens = []
        observers.keys.forEach(detach)
    }

    private func attach(_ app: NSRunningApplication) {
        let pid = app.processIdentifier
        // Self-process windows are observed in-process via AppKit (no self-AXObserver).
        guard pid != getpid(), app.activationPolicy != .prohibited, observers[pid] == nil else { return }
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
