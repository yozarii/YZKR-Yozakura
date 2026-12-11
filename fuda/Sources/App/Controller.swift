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
    private var cycle = DeckCycle<CGWindowID>()
    private var pending: (id: CGWindowID, until: Date)?
    /// Every window ever seen across all Spaces. A creation event for a known window is a visit, not a new window.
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
            guard !fs, let cur = windowFrame(w), let vis = visibleFrame(for: cur) else { return }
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

    /// Hold-modifier MRU step (e.g. hold `⌥`, tap `Tab` / `⇧Tab`).
    func cycleStep(forward: Bool) {
        q.async { [self] in
            guard Guards.shared.canAct else { return }
            let wins = currentWindows()
            let ids = wins.compactMap { $0.windowID }
            known.formUnion(ids)
            deck = merged(deck, current: ids)
            if let p = pending, !ids.contains(p.id) { pending = nil }

            if !cycle.isActive {
                let focused = focusedWindow()
                Guards.shared.fullscreen = focused.map(isFullScreen) ?? false
                if Guards.shared.fullscreen { return }
                applyFocus(focused)

                // If nothing on the deck is focused (e.g. desktop), bring the front card up first.
                if !isFrontWindowOnDeck(focused: focused, wins: wins), pending == nil,
                   let first = deck.first, let w = wins.first(where: { $0.windowID == first }) {
                    pending = (first, Date().addingTimeInterval(1))
                    bringForward(w)
                    return
                }
            }

            guard let t = cycle.step(forward: forward, deck: deck),
                  let w = wins.first(where: { $0.windowID == t }) else { return }
            pending = (t, Date().addingTimeInterval(1))
            bringForward(w)
        }
    }

    func cycleCommit() {
        q.async { [self] in
            guard cycle.isActive else { return }
            deck = cycle.commit(into: deck)
        }
    }

    func cycleCancel() {
        q.async { [self] in
            cycle.reset()
        }
    }

    /// Called whenever focus may have changed (AX observer, app activation, Space change).
    func focusChanged() {
        q.async { [self] in
            refreshContext()
            reconcileFocus()
        }
    }

    /// Seeds the known set across every Space so pre-existing windows are never mistaken for new ones.
    func prime() {
        q.async { [self] in
            known.formUnion(allLiveWindowIDs())
            known.formUnion(currentWindows().compactMap { $0.windowID })
        }
    }

    func spaceChanged() {
        q.async { [self] in
            lastSpaceChange = Date()
            cycle.reset()
        }
        focusChanged()
    }

    /// Newly launched apps often create their first window before AXObserver finishes attaching.
    /// Inspect their initial windows once launched and place any that have never been seen.
    func appLaunched(_ app: NSRunningApplication) {
        let pid = app.processIdentifier
        guard pid != getpid() else { return }
        for delay in [0.25, 0.75] {
            q.asyncAfter(deadline: .now() + delay) { [self] in
                guard Guards.shared.canAct, !app.isTerminated, !app.isHidden else { return }
                for w in windows(of: app) {
                    guard let id = w.windowID, !known.contains(id) else { continue }
                    known.insert(id)
                    place(w, attempt: 0)
                }
            }
        }
    }

    /// AXWindowCreated. "New" is decided now, before the placement delay.
    func windowCreated(_ el: AXUIElement, pid: pid_t) {
        q.async { [self] in
            guard let w = makeWindow(el, pid: pid) else { return }
            let id = w.windowID
            let isNew = id.map { !known.contains($0) } ?? true
            if let id = id { known.insert(id) }
            // With all Spaces seeded in `known`, only guard unnamed windows arriving right after a Space switch.
            let afterSpaceChange = id == nil && Date().timeIntervalSince(lastSpaceChange) < 0.8
            guard isNew, !afterSpaceChange else { return }
            q.asyncAfter(deadline: .now() + 0.15) { [self] in place(w, attempt: 0) }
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

    private func place(_ initial: Window, attempt: Int) {
        let s = SettingsStore.shared.value
        guard Guards.shared.canAct, !mouseButtonDown(), !Guards.shared.recentlyDragged(within: 0.5),
              !isFullScreen(initial) else { return }
        guard let current = windowFrame(initial), current.width > 0, current.height > 0 else {
            if attempt < 2 {
                q.asyncAfter(deadline: .now() + 0.25) { [self] in place(initial, attempt: attempt + 1) }
            }
            return
        }
        // Re-resolve CGWindowID if it was not yet assigned at AXWindowCreated time.
        let resolvedID = initial.windowID ?? axWindowID(initial.element)
        let w = Window(element: initial.element, windowID: resolvedID, pid: initial.pid,
                       bundleID: initial.bundleID, app: initial.app)
        if let id = resolvedID { known.insert(id) }
        let t = traits(of: w)
        if (!t.standard || !t.resizable), attempt == 0 {
            // Some Chromium/Electron windows briefly report incomplete AX traits during creation.
            q.asyncAfter(deadline: .now() + 0.25) { [self] in place(w, attempt: 1) }
            return
        }
        let shape = placement(for: t, newlyCreated: true, rules: s.rules)
        guard shape != .leave, let vis = visibleFrame(for: current) else { return }
        apply(shape, manualToggle: false, to: w, visible: vis, settings: s, settleRetry: true)
    }

    /// Sets the shape; if the app accepts a different size or drifts off-center, centers inside the margin area.
    /// Schedules lightweight verify passes to recover if Stage Manager or app session-restore nudges the frame.
    private func apply(_ shape: Rule, manualToggle: Bool, to w: Window, visible: CGRect, settings s: Settings, settleRetry: Bool = false) {
        let area = marginArea(visible: visible, margins: s.margins, scale: s.marginScale)
        let target = shapeFrame(shape, visible: visible, margins: s.margins, scale: s.marginScale)
        guard var got = setFrame(w, target) else { return }
        var goal = target
        if abs(got.width - target.width) > 2 || abs(got.height - target.height) > 2 {
            goal = centered(got.size, in: area)
            setPosition(w, goal.origin)
            got = windowFrame(w) ?? goal
        } else if abs(got.minX - target.minX) > 2 || abs(got.minY - target.minY) > 2 {
            setPosition(w, target.origin)
            got = windowFrame(w) ?? target
        }
        let id = w.windowID ?? axWindowID(w.element)
        if let id = id { applied[id] = AppliedState(frame: got, shape: shape, manualToggle: manualToggle) }

        let delays: [TimeInterval] = settleRetry ? [0.15, 0.50] : [0.15]
        let expectedGoal = goal
        for delay in delays {
            q.asyncAfter(deadline: .now() + delay) { [self] in
                guard Guards.shared.canAct, !mouseButtonDown(), !Guards.shared.recentlyDragged(within: 0.6),
                      !isFullScreen(w),
                      let id = id, let record = applied[id], record.shape == shape,
                      let now = windowFrame(w), !isStillShaped(current: now, applied: expectedGoal) else { return }
                let needSize = abs(now.width - expectedGoal.width) > 2 || abs(now.height - expectedGoal.height) > 2
                let finalFrame: CGRect
                if needSize {
                    var res = setFrame(w, expectedGoal) ?? expectedGoal
                    if abs(res.width - expectedGoal.width) > 2 || abs(res.height - expectedGoal.height) > 2 {
                        let recentered = centered(res.size, in: area)
                        setPosition(w, recentered.origin)
                        res = windowFrame(w) ?? recentered
                    }
                    finalFrame = res
                } else {
                    setPosition(w, expectedGoal.origin)
                    finalFrame = windowFrame(w) ?? expectedGoal
                }
                applied[id] = AppliedState(frame: finalFrame, shape: shape, manualToggle: manualToggle)
            }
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
                  let cur = windowFrame(w), isStillShaped(current: cur, applied: a.frame),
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
            cycle.reset()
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
            if isFrontWindowOnDeck(focused: focused, wins: wins) || pending != nil {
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

    private func isFrontWindowOnDeck(focused: Window?, wins: [Window]) -> Bool {
        if let f = focused?.windowID, deck.contains(f) { return true }
        if let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier,
           let first = deck.first,
           let w = wins.first(where: { $0.windowID == first }),
           w.pid == pid { return true }
        return false
    }

    /// Keeps the deck in step with focus changes made by mouse, Mission Control or other apps.
    private func reconcileFocus() {
        guard Guards.shared.canAct else { return }
        applyFocus(focusedWindow())
    }

    /// Pending-target rule: for 1 s after we raised a card, intermediate focus states are ignored.
    /// During an active hold-modifier cycle, MRU order stays frozen until the modifier is released.
    private func applyFocus(_ focused: Window?) {
        guard !cycle.isActive, let id = focused?.windowID else { return }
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
