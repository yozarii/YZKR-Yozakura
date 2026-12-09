import CoreGraphics

/// Three-finger vertical swipe. Feed it normalized touch positions (y up) every frame.
/// Fires once per gesture; rearms only when all fingers lift (`feed([])`).
struct SwipeRecognizer {
    enum Direction { case down, up }

    var threshold: CGFloat = 0.15
    private var start: CGPoint?
    private var fired = false
    private var dead = false  // a four-finger (or more) touch spoils the gesture until all lift

    mutating func feed(_ touches: [CGPoint]) -> Direction? {
        if touches.isEmpty { start = nil; fired = false; dead = false; return nil }
        if touches.count > 3 { dead = true; start = nil }
        guard touches.count == 3, !dead, !fired else { return nil }
        let c = CGPoint(x: touches.map(\.x).reduce(0, +) / 3, y: touches.map(\.y).reduce(0, +) / 3)
        guard let s = start else { start = c; return nil }
        let dx = c.x - s.x, dy = c.y - s.y
        guard abs(dy) >= threshold, abs(dy) > abs(dx) else { return nil }
        fired = true
        return dy < 0 ? .down : .up
    }
}
