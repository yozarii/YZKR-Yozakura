import AppKit
import ServiceManagement

// fuda: window deck and macOS chrome. Menu bar app (LSUIElement).

if CommandLine.arguments.contains("--diagnose") {
    print("accessibility: \(AXIsProcessTrusted())")
    print("login item: \(SMAppService.mainApp.status.rawValue) (0 not registered, 1 enabled, 2 requires approval, 3 not found)")
    print("bundle: \(Bundle.main.bundleIdentifier ?? "none") at \(Bundle.main.bundlePath)")
    exit(0)
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    private let controller = Controller()
    private lazy var input = Input(controller: controller)
    private let watcher = AppWatcher()
    private lazy var trackpad = Trackpad(controller: controller)
    private var status: NSStatusItem!
    private var pauseItem: NSMenuItem!
    private var accessItem: NSMenuItem!
    private lazy var settingsWindow = SettingsWindowController()
    private var started = false
    private var retry: Timer?

    func applicationDidFinishLaunching(_ n: Notification) {
        buildMenu()
        NotificationCenter.default.addObserver(forName: .fudaPaused, object: nil, queue: .main) { [weak self] _ in self?.syncPauseUI() }
        Guards.shared.refreshDisplays()
        observeContext()
        if AXIsProcessTrusted() { startServices() }
        else {
            // One system prompt, then quiet retries every 2 s until granted.
            _ = AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary)
            retry = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] t in
                if AXIsProcessTrusted() { t.invalidate(); self?.startServices() }
            }
        }
    }

    func applicationWillTerminate(_ n: Notification) { Guards.shared.paused = true }

    private func startServices() {
        guard !started else { return }
        started = true
        accessItem.isHidden = true
        watcher.onEvent = { [weak self] note, element, pid in
            if note == kAXWindowCreatedNotification { self?.controller.windowCreated(element, pid: pid) }
            else { self?.controller.focusChanged() }
        }
        NotificationCenter.default.addObserver(forName: .fudaSettingsChanged, object: nil, queue: .main) { [weak self] _ in
            self?.controller.settingsChanged()
        }
        controller.prime()
        watcher.start()
        input.start()
        trackpad.begin()
        controller.focusChanged()
    }

    private func buildMenu() {
        status = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        status.button?.title = "札"
        let menu = NSMenu()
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
    }

    @objc private func togglePause() {
        Guards.shared.paused.toggle()
        syncPauseUI()
    }

    private func syncPauseUI() {
        let p = Guards.shared.paused
        pauseItem.title = p ? "Resume fuda" : "Pause fuda"
        status.button?.title = p ? "札 ⏸" : "札"
    }

    @objc private func openSettings() { settingsWindow.show() }

    @objc private func openAccessibility() {
        NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")!)
    }

    /// Display changes, Space changes and lock state feed the shared guards.
    private func observeContext() {
        NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main) { _ in
            Guards.shared.refreshDisplays()
        }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.activeSpaceDidChangeNotification, object: nil, queue: .main) { [weak self] _ in
            self?.controller.spaceChanged()
        }
        let dc = DistributedNotificationCenter.default()
        for (name, locked) in [("com.apple.screenIsLocked", true), ("com.apple.screenIsUnlocked", false),
                               ("com.apple.screensaver.didstart", true), ("com.apple.screensaver.didstop", false)] {
            dc.addObserver(forName: NSNotification.Name(name), object: nil, queue: .main) { _ in Guards.shared.locked = locked }
        }
    }
}

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
