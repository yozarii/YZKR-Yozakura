import AppKit
import ServiceManagement

// fuda: window deck and wallpaper framing. Menu bar app (LSUIElement).

if CommandLine.arguments.contains("--diagnose") {
    print("accessibility: \(AXIsProcessTrusted())")
    print("login item: \(SMAppService.mainApp.status.rawValue) (0 not registered, 1 enabled, 2 requires approval, 3 not found)")
    print("bundle: \(Bundle.main.bundleIdentifier ?? "none") at \(Bundle.main.bundlePath)")
    exit(0)
}

if let idx = CommandLine.arguments.firstIndex(of: "--render-icns") {
    guard idx + 1 < CommandLine.arguments.count else {
        FileHandle.standardError.write(Data("usage: fuda --render-icns <path>\n".utf8))
        exit(2)
    }
    let dest = URL(fileURLWithPath: CommandLine.arguments[idx + 1])
    do {
        try FudaIcon.writeICNS(to: dest)
        exit(0)
    } catch {
        FileHandle.standardError.write(Data("fuda: icns render failed: \(error.localizedDescription)\n".utf8))
        exit(1)
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    private let controller = Controller()
    private lazy var hotKeys = HotKeyManager(controller: controller)
    private lazy var input = Input(controller: controller)
    private let watcher = AppWatcher()
    private lazy var trackpad = Trackpad(controller: controller)
    private var status: NSStatusItem!
    private var statusLine: NSMenuItem!
    private var pauseItem: NSMenuItem!
    private var accessItem: NSMenuItem!
    private lazy var settingsWindow = SettingsWindowController()
    private var started = false
    private var trustTimer: Timer?

    func applicationDidFinishLaunching(_ n: Notification) {
        NSApp.applicationIconImage = FudaIcon.appIcon(size: 512)
        _ = SettingsStore.shared
        buildMenu()

        let nc = NotificationCenter.default
        nc.addObserver(forName: .fudaPaused, object: nil, queue: .main) { [weak self] _ in
            self?.hotKeys.sync()
            self?.syncUI()
        }
        nc.addObserver(forName: .fudaRecordingChanged, object: nil, queue: .main) { [weak self] _ in
            self?.hotKeys.sync()
        }
        nc.addObserver(forName: .fudaTrustLost, object: nil, queue: .main) { [weak self] _ in self?.checkTrust() }
        nc.addObserver(forName: .fudaSettingsChanged, object: nil, queue: .main) { [weak self] note in
            let layoutChanged = (note.userInfo?["layoutChanged"] as? Bool) ?? true
            self?.hotKeys.sync()
            self?.input.syncCmdTabTap()
            self?.controller.settingsChanged(layoutChanged: layoutChanged)
        }

        Guards.shared.refreshDisplays()
        observeContext()

        watcher.onEvent = { [weak self] note, element, pid in
            if note == kAXWindowCreatedNotification { self?.controller.windowCreated(element, pid: pid) }
            else { self?.controller.focusChanged() }
        }
        watcher.onFocusChange = { [weak self] in self?.controller.focusChanged() }
        watcher.onAppLaunch = { [weak self] app in self?.controller.appLaunched(app) }

        if !AXIsProcessTrusted() {
            // One system prompt; after that fuda waits quietly for the grant.
            _ = AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary)
        }
        // macOS announces permission changes; the 2 s timer only runs while waiting for a grant.
        DistributedNotificationCenter.default().addObserver(
            forName: NSNotification.Name("com.apple.accessibility.api"), object: nil, queue: .main
        ) { [weak self] _ in
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { self?.checkTrust() }
        }
        checkTrust()
    }

    func applicationWillTerminate(_ n: Notification) {
        stopTrustTimer()
        stopServices()
    }

    /// Starts or stops everything that needs Accessibility, so a revoked permission leaves no tap behind.
    private func checkTrust() {
        let trusted = AXIsProcessTrusted()
        accessItem.isHidden = trusted
        if trusted {
            stopTrustTimer()
            if !started { startServices() }
        } else {
            if started { stopServices() }
            startTrustTimer()
        }
        syncUI()
    }

    private func startTrustTimer() {
        guard trustTimer == nil else { return }
        trustTimer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in self?.checkTrust() }
    }

    private func stopTrustTimer() {
        trustTimer?.invalidate()
        trustTimer = nil
    }

    private func startServices() {
        guard !started else { return }
        started = true
        Guards.shared.trusted = true
        // One global ceiling so a hung app can never stall the work queue for long.
        AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), axTimeout)
        watcher.start()
        hotKeys.start()
        input.start()
        trackpad.begin()
        controller.prime()
        controller.focusChanged()
    }

    private func stopServices() {
        Guards.shared.trusted = false
        hotKeys.stop()
        input.stop()
        trackpad.end()
        watcher.stop()
        started = false
    }

    private func buildMenu() {
        status = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        let menu = NSMenu()
        statusLine = NSMenuItem(title: "Starting…", action: nil, keyEquivalent: "")
        statusLine.isEnabled = false
        menu.addItem(statusLine)
        menu.addItem(.separator())

        let settings = NSMenuItem(title: "Preferences…", action: #selector(openSettings), keyEquivalent: ",")
        settings.target = self
        menu.addItem(settings)

        accessItem = NSMenuItem(title: "Grant Accessibility…", action: #selector(openAccessibility), keyEquivalent: "")
        accessItem.target = self
        menu.addItem(accessItem)

        pauseItem = NSMenuItem(title: "Pause fuda", action: #selector(togglePause), keyEquivalent: "")
        pauseItem.target = self
        menu.addItem(pauseItem)

        menu.addItem(.separator())
        menu.addItem(NSMenuItem(title: "Quit fuda", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
        status.menu = menu
        syncUI()
    }

    @objc private func togglePause() {
        Guards.shared.paused.toggle()
        hotKeys.sync()
        syncUI()
    }

    private func syncUI() {
        let trusted = Guards.shared.trusted
        let paused = Guards.shared.paused
        pauseItem.title = paused ? "Resume fuda" : "Pause fuda"
        pauseItem.isEnabled = trusted

        let state: FudaIcon.MenuBarState = !trusted ? .untrusted : paused ? .paused : .active
        status.button?.title = ""
        status.button?.image = FudaIcon.menuBar(state: state)
        status.button?.imagePosition = .imageOnly

        switch state {
        case .active:
            statusLine.title = "Deck active"
            status.button?.toolTip = "fuda — Active"
        case .paused:
            statusLine.title = "Paused"
            status.button?.toolTip = "fuda — Paused"
        case .untrusted:
            statusLine.title = "Accessibility required"
            status.button?.toolTip = "fuda — Grant Accessibility permission"
        }
    }

    @objc private func openSettings() { settingsWindow.show() }

    @objc private func openAccessibility() {
        NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")!)
    }

    /// Display changes, Space changes, screen lock, and screensaver state feed the shared guards.
    private func observeContext() {
        NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main
        ) { _ in
            Guards.shared.refreshDisplays()
        }
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.activeSpaceDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            self?.controller.spaceChanged()
        }
        let dc = DistributedNotificationCenter.default()
        dc.addObserver(forName: NSNotification.Name("com.apple.screenIsLocked"), object: nil, queue: .main) { _ in
            Guards.shared.screenLocked = true
        }
        dc.addObserver(forName: NSNotification.Name("com.apple.screenIsUnlocked"), object: nil, queue: .main) { _ in
            Guards.shared.screenLocked = false
        }
        dc.addObserver(forName: NSNotification.Name("com.apple.screensaver.didstart"), object: nil, queue: .main) { _ in
            Guards.shared.screensaverActive = true
        }
        dc.addObserver(forName: NSNotification.Name("com.apple.screensaver.didstop"), object: nil, queue: .main) { _ in
            Guards.shared.screensaverActive = false
        }
    }
}

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
