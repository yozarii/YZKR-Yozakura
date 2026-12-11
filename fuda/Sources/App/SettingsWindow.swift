import AppKit
import Carbon.HIToolbox

// MARK: layout helpers

private func label(_ s: String, secondary: Bool = false, wrap: Bool = false) -> NSTextField {
    let t = NSTextField(labelWithString: s)
    if secondary { t.textColor = .secondaryLabelColor; t.font = .systemFont(ofSize: NSFont.smallSystemFontSize) }
    if wrap { t.lineBreakMode = .byWordWrapping; t.maximumNumberOfLines = 0; t.preferredMaxLayoutWidth = 500 }
    return t
}

private func column(_ views: [NSView], spacing: CGFloat = 10) -> NSStackView {
    let s = NSStackView(views: views)
    s.orientation = .vertical; s.alignment = .leading; s.spacing = spacing
    s.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
    return s
}

private func row(_ views: [NSView], spacing: CGFloat = 8) -> NSStackView {
    let s = NSStackView(views: views)
    s.orientation = .horizontal; s.alignment = .centerY; s.spacing = spacing
    return s
}

private final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

private func scrollable(_ content: NSView) -> NSScrollView {
    let sv = NSScrollView()
    sv.drawsBackground = false
    sv.hasVerticalScroller = true
    sv.autohidesScrollers = true
    sv.borderType = .noBorder

    let container = FlippedView()
    container.translatesAutoresizingMaskIntoConstraints = false
    content.translatesAutoresizingMaskIntoConstraints = false
    container.addSubview(content)
    sv.documentView = container

    NSLayoutConstraint.activate([
        content.topAnchor.constraint(equalTo: container.topAnchor),
        content.leadingAnchor.constraint(equalTo: container.leadingAnchor),
        content.trailingAnchor.constraint(equalTo: container.trailingAnchor),
        content.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        container.widthAnchor.constraint(equalTo: sv.contentView.widthAnchor),
    ])
    return sv
}

private final class Handler: NSObject {
    let fn: () -> Void
    init(_ fn: @escaping () -> Void) { self.fn = fn }
    @objc func fire() { fn() }
}

private func change(_ f: @escaping (inout Settings) -> Void) { SettingsStore.shared.update(f) }

// MARK: shortcut formatting

private let keyNames: [Int: String] = [
    kVK_Tab: "Tab", kVK_Return: "Return", kVK_Space: "Space", kVK_Delete: "⌫", kVK_ForwardDelete: "⌦", kVK_Escape: "Esc",
    kVK_LeftArrow: "←", kVK_RightArrow: "→", kVK_UpArrow: "↑", kVK_DownArrow: "↓",
    kVK_ANSI_A: "A", kVK_ANSI_B: "B", kVK_ANSI_C: "C", kVK_ANSI_D: "D", kVK_ANSI_E: "E", kVK_ANSI_F: "F",
    kVK_ANSI_G: "G", kVK_ANSI_H: "H", kVK_ANSI_I: "I", kVK_ANSI_J: "J", kVK_ANSI_K: "K", kVK_ANSI_L: "L",
    kVK_ANSI_M: "M", kVK_ANSI_N: "N", kVK_ANSI_O: "O", kVK_ANSI_P: "P", kVK_ANSI_Q: "Q", kVK_ANSI_R: "R",
    kVK_ANSI_S: "S", kVK_ANSI_T: "T", kVK_ANSI_U: "U", kVK_ANSI_V: "V", kVK_ANSI_W: "W", kVK_ANSI_X: "X",
    kVK_ANSI_Y: "Y", kVK_ANSI_Z: "Z", kVK_ANSI_0: "0", kVK_ANSI_1: "1", kVK_ANSI_2: "2", kVK_ANSI_3: "3",
    kVK_ANSI_4: "4", kVK_ANSI_5: "5", kVK_ANSI_6: "6", kVK_ANSI_7: "7", kVK_ANSI_8: "8", kVK_ANSI_9: "9",
    kVK_ANSI_Minus: "-", kVK_ANSI_Equal: "=", kVK_ANSI_Comma: ",", kVK_ANSI_Period: ".", kVK_ANSI_Slash: "/",
    kVK_ANSI_Semicolon: ";", kVK_ANSI_Quote: "'", kVK_ANSI_LeftBracket: "[", kVK_ANSI_RightBracket: "]",
    kVK_ANSI_Backslash: "\\", kVK_ANSI_Grave: "`",
]

func describe(_ s: Shortcut) -> String {
    (s.control ? "⌃" : "") + (s.option ? "⌥" : "") + (s.shift ? "⇧" : "") + (s.command ? "⌘" : "")
        + (keyNames[s.keyCode] ?? "key \(s.keyCode)")
}

private let actionTitles: [Action: String] = [
    .swap: "Swap the last two windows", .flip: "Switch forward (deck)", .reverseFlip: "Switch backward (deck)",
    .leftHalf: "Left half", .rightHalf: "Right half", .reshape: "Back to the app's shape",
    .toggleShape: "Switch wide / compact", .panicReset: "Panic reset (pause fuda)",
]

// MARK: recorder

/// Click, press a shortcut. Esc cancels. Needs ⌘, ⌃ or ⌥. Global shortcuts are suspended meanwhile.
private final class Recorder {
    let action: Action
    private var monitor: Any?
    private let done: (Shortcut?) -> Void

    init(action: Action, done: @escaping (Shortcut?) -> Void) {
        self.action = action
        self.done = done
        Guards.shared.recording = true
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] e in
            guard let self = self else { return e }
            if e.keyCode == UInt16(kVK_Escape) { self.finish(nil); return nil }
            let f = e.modifierFlags
            guard f.contains(.command) || f.contains(.control) || f.contains(.option) else { NSSound.beep(); return nil }
            self.finish(Shortcut(
                keyCode: Int(e.keyCode),
                command: f.contains(.command), control: f.contains(.control),
                option: f.contains(.option), shift: f.contains(.shift)
            ))
            return nil
        }
    }

    func cancel() {
        if let m = monitor { NSEvent.removeMonitor(m) }
        monitor = nil
        Guards.shared.recording = false
    }

    private func finish(_ s: Shortcut?) {
        cancel()
        done(s)
    }

    deinit { cancel() }
}

// MARK: window

final class SettingsWindowController: NSWindowController, NSTabViewDelegate {
    private let tabs = NSTabView()
    private var handlers: [Handler] = []
    private var recorder: Recorder?
    private weak var recordingButton: NSButton?

    init() {
        let w = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 580, height: 540),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered, defer: false
        )
        w.title = "fuda Preferences"
        w.minSize = NSSize(width: 540, height: 460)
        w.isReleasedWhenClosed = false
        super.init(window: w)

        tabs.delegate = self
        tabs.frame = w.contentView!.bounds
        tabs.autoresizingMask = [.width, .height]
        w.contentView!.addSubview(tabs)
        rebuild()
        w.center()

        // Menu bar apps are invisible to Stage Manager. While Preferences is open fuda acts as a
        // regular app (Dock icon, own Stage Manager slot) and goes back to the menu bar when it closes.
        NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: w, queue: .main) { [weak self] _ in
            self?.cancelRecorder()
            NSApp.setActivationPolicy(.accessory)
        }
    }
    required init?(coder: NSCoder) { fatalError() }

    func show() {
        rebuild()
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    func tabView(_ tabView: NSTabView, willSelect tabViewItem: NSTabViewItem?) {
        cancelRecorder()
    }

    private func cancelRecorder() {
        if let prev = recorder?.action, let btn = recordingButton {
            btn.title = SettingsStore.shared.value.shortcuts[prev].map(describe) ?? "—"
        }
        recorder?.cancel()
        recorder = nil
        recordingButton = nil
    }

    // MARK: per-window control wiring (cleared on every rebuild — zero leaked closures)

    private func wire(_ c: NSControl, _ fn: @escaping () -> Void) {
        let h = Handler(fn)
        handlers.append(h)
        c.target = h
        c.action = #selector(Handler.fire)
    }

    private func button(_ title: String, _ fn: @escaping () -> Void) -> NSButton {
        let b = NSButton(title: title, target: nil, action: nil)
        wire(b, fn)
        return b
    }

    private func checkbox(_ title: String, _ on: Bool, _ fn: @escaping (Bool) -> Void) -> NSButton {
        let b = NSButton(checkboxWithTitle: title, target: nil, action: nil)
        b.state = on ? .on : .off
        wire(b) { fn(b.state == .on) }
        return b
    }

    private func numberRow(
        _ title: String, value: Double, min minVal: Double, max maxVal: Double,
        step increment: Double, labelWidth: CGFloat = 150,
        set: @escaping (inout Settings, Double) -> Void
    ) -> NSView {
        let field = NSTextField(string: "\(Int(value))")
        field.widthAnchor.constraint(equalToConstant: 56).isActive = true
        let stepper = NSStepper()
        stepper.minValue = minVal
        stepper.maxValue = maxVal
        stepper.increment = increment
        stepper.doubleValue = value
        wire(stepper) {
            field.stringValue = "\(Int(stepper.doubleValue))"
            change { set(&$0, stepper.doubleValue) }
        }
        wire(field) {
            let parsed = Double(field.stringValue) ?? value
            let clamped = Swift.min(Swift.max(parsed, minVal), maxVal).rounded()
            stepper.doubleValue = clamped
            field.stringValue = "\(Int(clamped))"
            change { set(&$0, clamped) }
        }
        let n = label(title)
        n.widthAnchor.constraint(equalToConstant: labelWidth).isActive = true
        return row([n, field, stepper, label("pt", secondary: true)])
    }

    private func rebuild() {
        cancelRecorder()
        handlers.removeAll()
        let selected = tabs.selectedTabViewItem.map { tabs.indexOfTabViewItem($0) } ?? 0
        tabs.tabViewItems.forEach { tabs.removeTabViewItem($0) }
        let pages: [(String, NSView)] = [
            ("General", scrollable(general())),
            ("Shortcuts", scrollable(shortcuts())),
            ("Layout", scrollable(layout())),
            ("Apps", scrollable(apps())),
            ("Deck", scrollable(deck())),
        ]
        for (t, v) in pages {
            let item = NSTabViewItem(identifier: t)
            item.label = t
            item.view = v
            tabs.addTabViewItem(item)
        }
        if selected < tabs.numberOfTabViewItems { tabs.selectTabViewItem(at: selected) }
    }

    // MARK: General

    private func general() -> NSView {
        var views: [NSView] = []
        let login = checkbox("Start fuda at login", LoginItem.enabled) { [weak self] on in
            LoginItem.set(on)
            DispatchQueue.main.async { self?.rebuild() }
        }
        views += [login, label(LoginItem.summary, secondary: true), label("System checks", secondary: true)]
        for c in systemChecks() {
            let mark = label(c.ok ? "✓" : "✗")
            mark.textColor = c.ok ? .systemGreen : .systemRed
            var line: [NSView] = [mark, label(c.title)]
            if !c.ok { line.append(button("Open…") { NSWorkspace.shared.open(c.settingsURL) }) }
            views.append(row(line))
            if !c.ok { views.append(label(c.advice, secondary: true, wrap: true)) }
        }
        views.append(label("Stage Manager › Show windows from an application: choose “One at a Time” (not checked automatically).", secondary: true, wrap: true))
        views.append(label(Trackpad.currentStatus, secondary: true, wrap: true))
        views.append(button("Re-check") { [weak self] in self?.rebuild() })
        let s = SettingsStore.shared.value
        views.append(label("Panic reset: \(s.shortcuts[.panicReset].map(describe) ?? "not set") pauses fuda at once.", secondary: true))
        return column(views)
    }

    // MARK: Shortcuts

    private func shortcuts() -> NSView {
        let s = SettingsStore.shared.value
        let clashing = Set(conflicts(in: s).flatMap { $0 })
        var views: [NSView] = []
        for a in Action.allCases {
            let name = label(actionTitles[a] ?? a.rawValue)
            name.widthAnchor.constraint(equalToConstant: 210).isActive = true
            let current = s.shortcuts[a]
            let rec = NSButton(title: current.map(describe) ?? "—", target: nil, action: nil)
            rec.widthAnchor.constraint(equalToConstant: 110).isActive = true
            if clashing.contains(a) { rec.contentTintColor = .systemRed }
            wire(rec) { [weak self, weak rec] in
                guard let self = self else { return }
                if self.recorder?.action == a {
                    self.cancelRecorder()
                    return
                }
                self.cancelRecorder()
                self.recordingButton = rec
                rec?.title = "Press keys…"
                self.recorder = Recorder(action: a) { [weak self] sc in
                    self?.recorder = nil
                    self?.recordingButton = nil
                    if let sc = sc { change { $0.shortcuts[a] = sc } }
                    self?.rebuild()
                }
            }
            let clear = button("Clear") { [weak self] in change { $0.shortcuts[a] = nil }; self?.rebuild() }
            let reset = button("Reset") { [weak self] in change { $0.shortcuts[a] = Settings.defaultShortcuts[a] }; self?.rebuild() }
            views.append(row([name, rec, clear, reset]))
        }
        if !clashing.isEmpty {
            let names = conflicts(in: s).map { $0.map { actionTitles[$0] ?? $0.rawValue }.joined(separator: " and ") }
            let l = label("Conflict: " + names.joined(separator: "; "), wrap: true)
            l.textColor = .systemRed
            views.append(l)
        }
        views.append(button("Reset All Shortcuts") { [weak self] in
            change { $0.shortcuts = Settings.defaultShortcuts }
            self?.rebuild()
        })
        views.append(label("Arrow and Return defaults match Rectangle: quit Rectangle first.", secondary: true))
        return column(views)
    }

    // MARK: Layout

    private func layout() -> NSView {
        let s = SettingsStore.shared.value
        let pct = label("\(Int((s.marginScale * 100).rounded()))%")
        pct.widthAnchor.constraint(equalToConstant: 48).isActive = true
        let slider = NSSlider(value: s.marginScale * 100, minValue: 0, maxValue: 200, target: nil, action: nil)
        slider.isContinuous = true
        slider.widthAnchor.constraint(equalToConstant: 280).isActive = true
        wire(slider) {
            let v = slider.doubleValue.rounded()
            pct.stringValue = "\(Int(v))%"
            // Live percentage readout while dragging; commit and resize windows once on release.
            if NSApp.currentEvent?.type != .leftMouseDragged {
                change { $0.marginScale = v / 100 }
            }
        }
        var views: [NSView] = [label("Margin size (scales the four margins below)"), row([slider, pct])]
        views.append(numberRow("Left margin", value: s.margins.left, min: 0, max: 400, step: 2) { $0.margins.left = $1 })
        views.append(numberRow("Right margin", value: s.margins.right, min: 0, max: 400, step: 2) { $0.margins.right = $1 })
        views.append(numberRow("Top margin", value: s.margins.top, min: 0, max: 400, step: 2) { $0.margins.top = $1 })
        views.append(numberRow("Bottom margin", value: s.margins.bottom, min: 0, max: 400, step: 2) { $0.margins.bottom = $1 })
        views.append(numberRow("Gap between halves", value: s.gap, min: 0, max: 400, step: 2) { $0.gap = $1 })
        views.append(button("Reset Layout Defaults") { [weak self] in
            change {
                $0.marginScale = Settings.defaults.marginScale
                $0.margins = Settings.defaults.margins
                $0.gap = Settings.defaults.gap
            }
            self?.rebuild()
        })
        views.append(label("Changing margins resizes only windows still in the shape fuda gave them.", secondary: true, wrap: true))
        return column(views)
    }

    // MARK: Apps

    private func apps() -> NSView {
        let s = SettingsStore.shared.value
        var views: [NSView] = [label("Windows open in their app's shape. Anything not listed is wide.", secondary: true, wrap: true)]
        for (bundle, rule) in s.rules.sorted(by: { $0.key < $1.key }) {
            let iconView = NSImageView()
            iconView.image = appIcon(bundle)
            iconView.imageScaling = .scaleProportionallyDown
            NSLayoutConstraint.activate([
                iconView.widthAnchor.constraint(equalToConstant: 18),
                iconView.heightAnchor.constraint(equalToConstant: 18),
            ])
            let name = label(appName(bundle))
            name.widthAnchor.constraint(equalToConstant: 210).isActive = true
            let pop = NSPopUpButton(frame: .zero, pullsDown: false)
            pop.addItems(withTitles: ["Wide", "Compact", "Leave alone"])
            pop.selectItem(at: [Rule.wide, .compact, .leave].firstIndex(of: rule) ?? 0)
            wire(pop) { change { $0.rules[bundle] = [Rule.wide, .compact, .leave][pop.indexOfSelectedItem] } }
            views.append(row([iconView, name, pop, button("Remove") { [weak self] in
                change { $0.rules[bundle] = nil }
                self?.rebuild()
            }]))
        }
        views.append(button("Add app…") { [weak self] in self?.addApp() })
        return column(views)
    }

    private func appName(_ bundle: String) -> String {
        NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundle)
            .map { FileManager.default.displayName(atPath: $0.path).replacingOccurrences(of: ".app", with: "") } ?? bundle
    }

    private func appIcon(_ bundle: String) -> NSImage {
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundle) {
            return NSWorkspace.shared.icon(forFile: url.path)
        }
        return NSWorkspace.shared.icon(for: .applicationBundle)
    }

    private func addApp() {
        let p = NSOpenPanel()
        p.allowedContentTypes = [.application]
        p.directoryURL = URL(fileURLWithPath: "/Applications")
        p.begin { [weak self] r in
            guard r == .OK, let url = p.url, let id = Bundle(url: url)?.bundleIdentifier else { return }
            change { $0.rules[id] = .wide }
            self?.rebuild()
        }
    }

    // MARK: Deck

    private func deck() -> NSView {
        let s = SettingsStore.shared.value
        var views: [NSView] = []
        views.append(label("Default deck switcher: ⌥Tab / ⇧⌥Tab (quick tap swaps last two; hold ⌥ to cycle). ⌘Tab stays native macOS.", secondary: true, wrap: true))
        views.append(checkbox("Override ⌘Tab with 2-card swap (also bind Swap in Shortcuts)", s.replaceCmdTab) { v in change { $0.replaceCmdTab = v } })
        views.append(checkbox("Three-finger swipe down flips the deck", s.swipeEnabled) { v in change { $0.swipeEnabled = v } })
        views.append(checkbox("Three-finger swipe up flips backward (reverse-flip)", s.swipeUpReverse) { v in change { $0.swipeUpReverse = v } })
        views.append(checkbox("Block the left screen edge (keeps the Stage Manager strip away)", s.edgeBlock) { v in change { $0.edgeBlock = v } })
        views.append(numberRow("Edge width", value: s.edgeWidth, min: 1, max: 20, step: 1, labelWidth: 96) { $0.edgeWidth = $1 })
        views.append(label("Three-finger swipe needs macOS's own three-finger vertical swipe moved to four fingers (see General).", secondary: true, wrap: true))
        return column(views)
    }
}
