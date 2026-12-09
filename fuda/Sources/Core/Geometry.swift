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

let wideRatio = 1594.0 / 938.0
let compactRatio = 4.0 / 3.0
let minWindow = CGSize(width: 400, height: 300)

/// The visible screen below the menu bar minus the scaled margins. If the margins would
/// collapse it below `400 × 300` (clamped to the display), the floor applies, centered in `visible`.
func marginArea(visible: CGRect, margins: Margins, scale: Double) -> CGRect {
    let s = CGFloat(scale)
    let raw = CGRect(x: visible.minX + CGFloat(margins.left) * s,
                     y: visible.minY + CGFloat(margins.top) * s,
                     width: visible.width - CGFloat(margins.left + margins.right) * s,
                     height: visible.height - CGFloat(margins.top + margins.bottom) * s)
    let floorW = min(minWindow.width, visible.width), floorH = min(minWindow.height, visible.height)
    guard raw.width < floorW || raw.height < floorH else { return raw }
    let w = max(raw.width, floorW), h = max(raw.height, floorH)
    let x = raw.width < floorW ? visible.midX - w / 2 : raw.minX
    let y = raw.height < floorH ? visible.midY - h / 2 : raw.minY
    return CGRect(x: x, y: y, width: w, height: h)
}

func centered(_ size: CGSize, in area: CGRect) -> CGRect {
    CGRect(x: area.minX + (area.width - size.width) / 2, y: area.minY + (area.height - size.height) / 2,
           width: size.width, height: size.height)
}

/// The shape sized as large as fits inside the margin area (full height, width capped at the area), centered, whole points.
/// `.leave` has no shape of its own and falls back to wide.
func shapeFrame(_ shape: Rule, visible: CGRect, margins: Margins, scale: Double) -> CGRect {
    let area = marginArea(visible: visible, margins: margins, scale: scale)
    let ratio = CGFloat(shape == .compact ? compactRatio : wideRatio)
    let width = min(area.height * ratio, area.width)
    let r = centered(CGSize(width: width, height: area.height), in: area)
    return CGRect(x: r.minX.rounded(), y: r.minY.rounded(), width: width.rounded(), height: area.height.rounded())
}

/// Each edge within 4 pt: the window is still where we put it.
func isStillShaped(current: CGRect, applied: CGRect) -> Bool {
    abs(current.minX - applied.minX) <= 4 && abs(current.minY - applied.minY) <= 4
        && abs(current.maxX - applied.maxX) <= 4 && abs(current.maxY - applied.maxY) <= 4
}

/// Left or right half of the margin area with `gap` points between the halves. Nil for other actions.
func halfFrame(_ a: Action, area: CGRect, gap: Double) -> CGRect? {
    let w = (area.width - CGFloat(gap)) / 2
    switch a {
    case .leftHalf: return CGRect(x: area.minX, y: area.minY, width: w, height: area.height)
    case .rightHalf: return CGRect(x: area.minX + w + CGFloat(gap), y: area.minY, width: w, height: area.height)
    default: return nil
    }
}
