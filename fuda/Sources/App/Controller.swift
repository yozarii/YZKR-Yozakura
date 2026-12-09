import AppKit

/// Owns the deck. All Accessibility work runs on one serial queue, never on the input thread.
final class Controller {
    private let q = DispatchQueue(label: "local.yzkr.fuda.work", qos: .userInteractive)
    private var deck: [CGWindowID] = []
    private var pending: (id: CGWindowID, until: Date)?
    /// Every window ever seen. A creation event for a known window is a visit, not a new window.
    private var known = Set<CGWindowID>()
    private var lastSpaceChange = Date.distantPast
    /// Frames we applied, keyed by window. A window is "still shaped" while it sits at this frame.
    private var applied: [CGWindowID: (frame: CGRect, shape: Rule)] = [:]

    // MARK: actions (safe to call from any thread)

    /// Actions this build implements; others pass through to macOS untouched.
    func handles(_ a: Action) -> Bool {
        switch a {
        case .swap, .flip, .reverseFlip, .leftHalf, .rightHalf, .reshape, .toggleShape: return true
        case .panicReset: return false  // handled by the input tap itself
        }
    }

    func perform(_ a: Action) {
        switch a {
        case .swap: swap()
        case .flip: flip()
        case .reverseFlip: reverseFlip()
        case .leftHalf, .rightHalf, .reshape, .toggleShape: windowAction(a)
        case .panicReset: break
        }
    }

    /// Halves, reshape and toggle act on the focused window, on the display holding its center.
    private func windowAction(_ a: Action) {
        q.async { [self] in
            guard Guards.shared.canAct, let w = focusedWindow(), !isFullScreen(w),
                  let cur = axFrame(w.element), let vis = visibleFrame(for: cur) else { return }
            let s = SettingsStore.shared.value
            let id = w.windowID
            switch a {
            case .leftHalf, .rightHalf:
                let area = marginArea(visible: vis, margins: s.margins, scale: s.marginScale)
                guard let target = halfFrame(a, area: area, gap: s.gap) else { return }
                setFrame(w, target)
                if let id = id { applied[id] = nil }  // a half is not a shape: margin changes leave it alone
            case .reshape:
                let rule = s.rules[w.bundleID] ?? .wide
                apply(rule == .leave ? .wide : rule, to: w, visible: vis, settings: s)
            case .toggleShape:
                let now = id.flatMap { applied[$0]?.shape } ?? s.rules[w.bundleID] ?? .wide
                apply(now == .compact ? .wide : .compact, to: w, visible: vis, settings: s)
            default: break
            }
        }
    }

    func swap() { run(swapped) }
    func flip() { run(flipped) }
    func reverseFlip() { run(reverseFlipped) }

    /// Called whenever focus may have changed (AX observer, Space change).
    func focusChanged() {
        q.async { [self] in
            refreshContext()
            reconcileFocus()
        }
    }

    /// Seeds the known set so windows that already exist are never mistaken for new ones.
    func prime() {
        q.async { [self] in known.formUnion(currentWindows().compactMap { $0.windowID }) }
    }

    func spaceChanged() {
        q.async { [self] in lastSpaceChange = Date() }
        focusChanged()
    }

    /// AXWindowCreated. "New" is decided now, before the placement delay.
    func windowCreated(_ el: AXUIElement, pid: pid_t) {
        q.async { [self] in
            guard let w = makeWindow(el, pid: pid) else { return }
            let id = w.windowID
            let isNew = id.map { !known.contains($0) } ?? true
            if let id = id { known.insert(id) }
            // Windows surfaced by visiting another desktop arrive right after the Space change.
            let afterSpaceChange = Date().timeIntervalSince(lastSpaceChange) < 1.5
            guard isNew, !afterSpaceChange else { return }
            q.asyncAfter(deadline: .now() + 0.15) { [self] in place(w) }
        }
    }

    func settingsChanged() {
        q.async { [self] in reapplyShaped() }
    }

    // MARK: placement (serial queue only)

    private func visibleFrame(for frame: CGRect) -> CGRect? {
        DispatchQueue.main.sync { visibleFrameTopLeft(containing: CGPoint(x: frame.midX, y: frame.midY)) }
    }

    private func place(_ w: Window) {
        let s = SettingsStore.shared.value
        guard Guards.shared.canAct, !mouseButtonDown(), !isFullScreen(w),
              let current = axFrame(w.element) else { return }
        let shape = placement(for: traits(of: w), newlyCreated: true, rules: s.rules)
        guard shape != .leave, let vis = visibleFrame(for: current) else { return }
        apply(shape, to: w, visible: vis, settings: s)
    }

    /// Sets the shape; if the app accepts a different size, centers that size in the margin area.
    /// If Stage Manager nudges the result, reapplies once.
    private func apply(_ shape: Rule, to w: Window, visible: CGRect, settings s: Settings) {
        let area = marginArea(visible: visible, margins: s.margins, scale: s.marginScale)
        let target = shapeFrame(shape, visible: visible, margins: s.margins, scale: s.marginScale)
        guard var got = setFrame(w, target) else { return }
        var goal = target
        if abs(got.width - target.width) > 2 || abs(got.height - target.height) > 2 {
            goal = centered(got.size, in: area)
            setPosition(w, goal.origin)
        }
        if let again = axFrame(w.element), !isStillShaped(current: again, applied: goal) {
            setPosition(w, goal.origin)
            if abs(again.width - goal.width) > 2 || abs(again.height - goal.height) > 2 { setFrame(w, goal) }
        }
        got = axFrame(w.element) ?? goal
        if let id = w.windowID { applied[id] = (got, shape) }
    }

    /// Margin or rule changes resize only windows still sitting where we put them.
    private func reapplyShaped() {
        guard Guards.shared.canAct, !applied.isEmpty else { return }
        let s = SettingsStore.shared.value
        let wins = currentWindows()
        let live = Set(wins.compactMap { $0.windowID })
        applied = applied.filter { live.contains($0.key) }
        for w in wins {
            guard let id = w.windowID, let a = applied[id], !isFullScreen(w),
                  let cur = axFrame(w.element), isStillShaped(current: cur, applied: a.frame),
                  let vis = visibleFrame(for: cur) else { continue }
            apply(a.shape, to: w, visible: vis, settings: s)
        }
    }

    // MARK: internals (serial queue only)

    private func run(_ step: @escaping ([CGWindowID]) -> [CGWindowID]) {
        q.async { [self] in
            guard Guards.shared.canAct else { return }
            let wins = currentWindows()
            let ids = wins.compactMap { $0.windowID }
            known.formUnion(ids)
            deck = merged(deck, current: ids)
            if let p = pending, !ids.contains(p.id) { pending = nil }  // target closed mid-switch
            let focused = focusedWindow()
            Guards.shared.fullscreen = focused.map(isFullScreen) ?? false
            if Guards.shared.fullscreen { return }
            applyFocus(focused)

            var target: CGWindowID?
            if let f = focused?.windowID, deck.contains(f) || pending != nil {
                let next = step(deck)
                guard next != deck else { return }
                deck = next
                target = next.first
            } else {
                // Nothing focused (e.g. desktop): bring the front card up instead of skipping it.
                target = deck.first
            }
            guard let t = target, let w = wins.first(where: { $0.windowID == t }) else { return }
            pending = (t, Date().addingTimeInterval(1))
            bringForward(w)
        }
    }

    /// Keeps the deck in step with focus changes made by mouse, Mission Control or other apps.
    private func reconcileFocus() {
        guard Guards.shared.canAct else { return }
        applyFocus(focusedWindow())
    }

    /// Pending-target rule: for 1 s after we raised a card, intermediate focus states are ignored.
    private func applyFocus(_ focused: Window?) {
        guard let id = focused?.windowID else { return }
        if let p = pending {
            if id == p.id { pending = nil }
            else if Date() < p.until { return }
            else { pending = nil }
        }
        deck = deck.contains(id) ? broughtToFront(deck, id) : [id] + deck
    }

    private func refreshContext() {
        Guards.shared.fullscreen = focusedWindow().map(isFullScreen) ?? false
    }
}
