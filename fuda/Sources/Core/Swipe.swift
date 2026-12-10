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

/// Guards against broken private MultitouchSupport struct layouts without false-tripping
/// on normal trackpad bezel touches (which can briefly dip slightly outside 0...1).
struct TouchPlausibility {
    let threshold: Int
    private var badStreak = 0
    private(set) var isBroken = false

    init(threshold: Int = 10) { self.threshold = max(1, threshold) }

    static func isValid(x: Float, y: Float) -> Bool {
        x.isFinite && y.isFinite && (-0.25...1.25).contains(x) && (-0.25...1.25).contains(y)
    }

    /// Returns true once `threshold` consecutive implausible frames are observed.
    mutating func record(plausible: Bool) -> Bool {
        if plausible { badStreak = 0; return false }
        badStreak += 1
        if badStreak >= threshold { isBroken = true }
        return isBroken
    }
}

/// True only when at least one trackpad preference explicitly disables macOS's 3-finger vertical swipe (0)
/// and none have it enabled. Missing preferences mean macOS defaults apply (not disabled).
func isThreeFingerSwipeDisabled(_ values: [Int?]) -> Bool {
    let present = values.compactMap { $0 }
    return !present.isEmpty && present.allSatisfy { $0 == 0 }
}
