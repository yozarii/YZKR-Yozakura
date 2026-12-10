import AppKit

/// Owns the deck and window framing. All Accessibility work runs on one serial queue, never on the input thread.
final class Controller {
    private struct AppliedState {
        var frame: CGRect
        var shape: Rule
        var manualToggle: Bool
    }

    private let q = DispatchQueue(label: "local.yzkr.fuda.work", qos: .userInteractive)
    private var deck: [CGWindowID] = []
    private var pending: (id: CGWindowID, until: Date)?
    /// Every window ever seen. A creation event for a known window is a visit, not a new window.
    private var known = Set<CGWindowID>()
    private var lastSpaceChange = Date.distantPast
    /// Frames we applied, keyed by window. A window is "still shaped" while it sits at this frame.
    private var applied: [CGWindowID: AppliedState] = [:]

    // MARK: actions (safe to call from any thread)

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
            guard Guards.shared.canAct, let w = focusedWindow() else { return }
            let fs = isFullScreen(w)
            Guards.shared.fullscreen = fs
            guard !fs, let cur = axFrame(w.element), let vis = visibleFrame(for: cur) else { return }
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
                apply(rule == .leave ? .wide : rule, manualToggle: false, to: w, visible: vis, settings: s)
            case .toggleShape:
                let now = id.flatMap { applied[$0]?.shape } ?? s.rules[w.bundleID] ?? .wide
                apply(now == .compact ? .wide : .compact, manualToggle: true, to: w, visible: vis, settings: s)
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
            let afterSpaceChange = Date().timeIntervalSince(lastSpaceChange) < 0.8
            guard isNew, !afterSpaceChange else { return }
            q.asyncAfter(deadline: .now() + 0.15) { [self] in place(w) }
        }
    }

    func settingsChanged(layoutChanged: Bool) {
        guard layoutChanged else { return }
        q.async { [self] in reapplyShaped() }
    }

    // MARK: placement (serial queue only)

    private func visibleFrame(for frame: CGRect) -> CGRect? {
        Guards.shared.cachedVisibleFrame(containing: CGPoint(x: frame.midX, y: frame.midY))
    }

    private func place(_ initial: Window) {
        let s = SettingsStore.shared.value
        guard Guards.shared.canAct, !mouseButtonDown(), !isFullScreen(initial),
              let current = axFrame(initial.element) else { return }
        // Re-resolve CGWindowID if it was not yet assigned at AXWindowCreated time.
        let resolvedID = initial.windowID ?? axWindowID(initial.element)
        let w = Window(element: initial.element, windowID: resolvedID, pid: initial.pid,
                       bundleID: initial.bundleID, app: initial.app)
        if let id = resolvedID { known.insert(id) }
        let shape = placement(for: traits(of: w), newlyCreated: true, rules: s.rules)
        guard shape != .leave, let vis = visibleFrame(for: current) else { return }
        apply(shape, manualToggle: false, to: w, visible: vis, settings: s)
    }

    /// Sets the shape; if the app accepts a different size, centers that size in the margin area.
    /// Schedules one lightweight verify pass to recover if Stage Manager nudges the frame asynchronously.
    private func apply(_ shape: Rule, manualToggle: Bool, to w: Window, visible: CGRect, settings s: Settings) {
        let area = marginArea(visible: visible, margins: s.margins, scale: s.marginScale)
        let target = shapeFrame(shape, visible: visible, margins: s.margins, scale: s.marginScale)
        guard var got = setFrame(w, target) else { return }
        var goal = target
        if abs(got.width - target.width) > 2 || abs(got.height - target.height) > 2 {
            goal = centered(got.size, in: area)
            setPosition(w, goal.origin)
            got = axFrame(w.element) ?? goal
        }
        let id = w.windowID ?? axWindowID(w.element)
        if let id = id { applied[id] = AppliedState(frame: got, shape: shape, manualToggle: manualToggle) }

        // One delayed verification for asynchronous Stage Manager adjustments.
        let expectedGoal = goal
        q.asyncAfter(deadline: .now() + 0.15) { [self] in
            guard Guards.shared.canAct, !mouseButtonDown(), !isFullScreen(w),
                  let id = id, let record = applied[id], record.shape == shape,
                  let now = axFrame(w.element), !isStillShaped(current: now, applied: expectedGoal) else { return }
            let needSize = abs(now.width - expectedGoal.width) > 2 || abs(now.height - expectedGoal.height) > 2
            let finalFrame: CGRect
            if needSize {
                finalFrame = setFrame(w, expectedGoal) ?? expectedGoal
            } else {
                setPosition(w, expectedGoal.origin)
                finalFrame = axFrame(w.element) ?? expectedGoal
            }
            applied[id] = AppliedState(frame: finalFrame, shape: shape, manualToggle: manualToggle)
        }
    }

    /// Margin or rule changes resize only windows still sitting where we put them.
    /// Prunes only windows that no longer exist on any Space so other Spaces keep their tracking.
    private func reapplyShaped() {
        guard Guards.shared.canAct, !applied.isEmpty else { return }
        let s = SettingsStore.shared.value
        let allLive = allLiveWindowIDs()
        applied = applied.filter { allLive.contains($0.key) }
        known.formIntersection(allLive)

        for w in currentWindows() {
            guard let id = w.windowID, let a = applied[id], !isFullScreen(w),
                  let cur = axFrame(w.element), isStillShaped(current: cur, applied: a.frame),
                  let vis = visibleFrame(for: cur) else { continue }
            let targetShape: Rule
            if a.manualToggle {
                targetShape = a.shape
            } else {
                let rule = s.rules[w.bundleID] ?? .wide
                if rule == .leave {
                    applied[id] = nil
                    continue
                }
                targetShape = rule
            }
            apply(targetShape, manualToggle: a.manualToggle, to: w, visible: vis, settings: s)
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
