import CoreGraphics

/// If `p` is inside the strip of `width` points at the left edge of a display
/// that has no neighbour on its left, returns the point pushed to `width`.
/// Returns nil when no rewrite is needed. Rewrites the location only (no cursor warp).
func clampLeftEdge(_ p: CGPoint, displays: [CGRect], width: CGFloat) -> CGPoint? {
    guard let d = displays.first(where: { $0.contains(p) }) else { return nil }
    guard p.x < d.minX + width else { return nil }
    // A display directly to the left means the pointer is crossing, not hitting the strip.
    let probe = CGPoint(x: d.minX - 1, y: p.y)
    if displays.contains(where: { $0 != d && $0.contains(probe) }) { return nil }
    return CGPoint(x: d.minX + width, y: p.y)
}

/// Base margins in points below the menu bar. Scaled by `Settings.marginScale`.
struct Margins: Codable, Equatable {
    var left: Double = 58
    var right: Double = 58
    var top: Double = 68
    var bottom: Double = 68
}
