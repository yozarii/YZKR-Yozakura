import AppKit

/// Owns the deck. All Accessibility work runs on one serial queue, never on the input thread.
final class Controller {
    private let q = DispatchQueue(label: "local.yzkr.fuda.work", qos: .userInteractive)
    private var deck: [CGWindowID] = []
    private var pending: (id: CGWindowID, until: Date)?

    // MARK: actions (safe to call from any thread)

    /// Actions this build implements; others pass through to macOS untouched.
    func handles(_ a: Action) -> Bool {
        switch a {
        case .swap, .flip, .reverseFlip: return true
        default: return false
        }
    }

    func perform(_ a: Action) {
        switch a {
        case .swap: swap()
        case .flip: flip()
        case .reverseFlip: reverseFlip()
        default: break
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

    // MARK: internals (serial queue only)

    private func run(_ step: @escaping ([CGWindowID]) -> [CGWindowID]) {
        q.async { [self] in
            guard Guards.shared.canAct else { return }
            let wins = currentWindows()
            let ids = wins.compactMap { $0.windowID }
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
