import AppKit

/// Single source of truth for fuda's vector identity: a stacked deck of window cards
/// framed inside a calm margin. Renders both the macOS menu bar template icon and the app bundle icon.
enum FudaIcon {
    enum MenuBarState { case active, paused, untrusted }

    // MARK: Menu bar template icon (18 × 18 pt)

    static func menuBar(state: MenuBarState) -> NSImage {
        let size = NSSize(width: 18, height: 18)
        let img = NSImage(size: size, flipped: false) { _ in
            guard let ctx = NSGraphicsContext.current?.cgContext else { return false }
            ctx.setAllowsAntialiasing(true)
            ctx.setShouldAntialias(true)

            let baseAlpha: CGFloat = (state == .paused) ? 0.48 : 1.0
            let front = CGRect(x: 1.75, y: 2.25, width: 11.75, height: 8.75)
            let back = CGRect(x: 4.5, y: 5.75, width: 11.75, height: 8.75)
            let radius: CGFloat = 2.1

            // Punch a clean negative-space halo around badges so strokes never collide with them.
            func clipBadgeHalo() {
                let badgeClip = CGMutablePath()
                badgeClip.addRect(CGRect(origin: .zero, size: size))
                switch state {
                case .active:
                    return
                case .paused:
                    badgeClip.addPath(CGPath(roundedRect: CGRect(x: 12.1, y: 0.4, width: 5.9, height: 6.4),
                                             cornerWidth: 1.6, cornerHeight: 1.6, transform: nil))
                case .untrusted:
                    badgeClip.addEllipse(in: CGRect(x: 11.5, y: 11.5, width: 6.0, height: 6.0))
                }
                ctx.addPath(badgeClip)
                ctx.clip(using: .evenOdd)
            }

            // Rear card: clipped outside an expanded cutout around the front card (and any badge).
            ctx.saveGState()
            let clip = CGMutablePath()
            clip.addRect(CGRect(origin: .zero, size: size))
            let cutout = front.insetBy(dx: -1.15, dy: -1.15)
            clip.addPath(CGPath(roundedRect: cutout, cornerWidth: radius + 0.9, cornerHeight: radius + 0.9, transform: nil))
            ctx.addPath(clip)
            ctx.clip(using: .evenOdd)
            clipBadgeHalo()

            let backPath = CGPath(roundedRect: back, cornerWidth: radius, cornerHeight: radius, transform: nil)
            ctx.setStrokeColor(NSColor.black.withAlphaComponent(0.68 * baseAlpha).cgColor)
            ctx.setLineWidth(1.3)
            ctx.addPath(backPath)
            ctx.strokePath()
            ctx.restoreGState()

            // Front card: subtle fill + crisp rounded outline + calm top titlebar accent.
            ctx.saveGState()
            clipBadgeHalo()
            let frontPath = CGPath(roundedRect: front, cornerWidth: radius, cornerHeight: radius, transform: nil)
            ctx.setFillColor(NSColor.black.withAlphaComponent(0.14 * baseAlpha).cgColor)
            ctx.addPath(frontPath)
            ctx.fillPath()

            ctx.setStrokeColor(NSColor.black.withAlphaComponent(baseAlpha).cgColor)
            ctx.setLineWidth(1.4)
            ctx.addPath(frontPath)
            ctx.strokePath()

            // Subtle titlebar accent inside the front card so it reads unmistakably as a window card.
            let bar = CGRect(x: front.minX + 2.4, y: front.maxY - 3.1, width: 4.4, height: 1.15)
            let barPath = CGPath(roundedRect: bar, cornerWidth: 0.55, cornerHeight: 0.55, transform: nil)
            ctx.setFillColor(NSColor.black.withAlphaComponent(0.75 * baseAlpha).cgColor)
            ctx.addPath(barPath)
            ctx.fillPath()
            ctx.restoreGState()

            // State badge (paused: two quiet bars in bottom-right; untrusted: alert dot top-right).
            switch state {
            case .active:
                break
            case .paused:
                let b1 = CGRect(x: 13.6, y: 1.5, width: 1.35, height: 4.4)
                let b2 = CGRect(x: 15.85, y: 1.5, width: 1.35, height: 4.4)
                ctx.setFillColor(NSColor.black.withAlphaComponent(0.9).cgColor)
                ctx.addPath(CGPath(roundedRect: b1, cornerWidth: 0.5, cornerHeight: 0.5, transform: nil))
                ctx.addPath(CGPath(roundedRect: b2, cornerWidth: 0.5, cornerHeight: 0.5, transform: nil))
                ctx.fillPath()
            case .untrusted:
                let dot = CGRect(x: 12.6, y: 12.6, width: 3.9, height: 3.9)
                ctx.setFillColor(NSColor.black.cgColor)
                ctx.fillEllipse(in: dot)
            }
            return true
        }
        img.isTemplate = true
        img.accessibilityDescription = {
            switch state {
            case .active: return "fuda — active"
            case .paused: return "fuda — paused"
            case .untrusted: return "fuda — Accessibility permission needed"
            }
        }()
        return img
    }

    // MARK: App icon (macOS squircle canvas, calm slate-indigo + layered frosted cards)

    static func appIcon(size: CGFloat = 512) -> NSImage {
        let img = NSImage(size: NSSize(width: size, height: size))
        guard let rep = bitmapRep(points: Int(size), scale: 1) else { return img }
        img.addRepresentation(rep)
        return img
    }

    /// Writes a multi-resolution Apple `.icns` file directly (PNG-compressed chunks, no external tools).
    static func writeICNS(to url: URL) throws {
        let specs: [(String, Int, Int)] = [
            ("icp4", 16, 1), ("ic11", 16, 2),
            ("icp5", 32, 1), ("ic12", 32, 2),
            ("ic07", 128, 1), ("ic13", 128, 2),
            ("ic08", 256, 1), ("ic14", 256, 2),
            ("ic09", 512, 1), ("ic10", 512, 2),
        ]
        var body = Data()
        for (code, pts, scale) in specs {
            guard let rep = bitmapRep(points: pts, scale: scale),
                  let png = rep.representation(using: .png, properties: [:]) else {
                throw NSError(domain: "local.yzkr.fuda.icon", code: 1)
            }
            body.append(contentsOf: code.utf8)
            var len = UInt32(8 + png.count).bigEndian
            withUnsafeBytes(of: &len) { body.append(contentsOf: $0) }
            body.append(png)
        }
        var file = Data("icns".utf8)
        var total = UInt32(8 + body.count).bigEndian
        withUnsafeBytes(of: &total) { file.append(contentsOf: $0) }
        file.append(body)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try file.write(to: url)
    }

    private static func bitmapRep(points: Int, scale: Int) -> NSBitmapImageRep? {
        let px = points * scale
        guard let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px,
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
        ) else { return nil }
        rep.size = NSSize(width: points, height: points)
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        guard let gctx = NSGraphicsContext(bitmapImageRep: rep) else { return nil }
        NSGraphicsContext.current = gctx
        drawAppIcon(in: gctx.cgContext, size: CGFloat(points))
        return rep
    }

    private static func drawAppIcon(in ctx: CGContext, size: CGFloat) {
        let s = size / 1024.0
        ctx.saveGState()
        ctx.scaleBy(x: s, y: s)
        ctx.setAllowsAntialiasing(true)
        ctx.setShouldAntialias(true)

        let cs = CGColorSpaceCreateDeviceRGB()

        // Standard macOS icon squircle inset (824 × 824 centered in 1024 × 1024).
        let bgRect = CGRect(x: 100, y: 100, width: 824, height: 824)
        let bgPath = squirclePath(in: bgRect, radius: 186)

        // Soft ambient drop shadow beneath the icon tile.
        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -18), blur: 34, color: CGColor(red: 0.03, green: 0.02, blue: 0.08, alpha: 0.42))
        ctx.setFillColor(CGColor(red: 0.11, green: 0.10, blue: 0.17, alpha: 1))
        ctx.addPath(bgPath)
        ctx.fillPath()
        ctx.restoreGState()

        // Background gradient: deep calm obsidian-indigo (aligns with YZKR palette).
        ctx.saveGState()
        ctx.addPath(bgPath)
        ctx.clip()
        if let grad = CGGradient(
            colorsSpace: cs,
            colors: [
                CGColor(red: 0.17, green: 0.15, blue: 0.27, alpha: 1),
                CGColor(red: 0.10, green: 0.09, blue: 0.16, alpha: 1),
            ] as CFArray,
            locations: [0, 1]
        ) {
            ctx.drawLinearGradient(grad, start: CGPoint(x: 512, y: 924), end: CGPoint(x: 512, y: 100), options: [])
        }

        // Subtle lavender wallpaper glow behind the stacked cards.
        if let glow = CGGradient(
            colorsSpace: cs,
            colors: [
                CGColor(red: 0.62, green: 0.56, blue: 0.90, alpha: 0.24),
                CGColor(red: 0.62, green: 0.56, blue: 0.90, alpha: 0.0),
            ] as CFArray,
            locations: [0, 1]
        ) {
            ctx.drawRadialGradient(glow, startCenter: CGPoint(x: 512, y: 540), startRadius: 20,
                                   endCenter: CGPoint(x: 512, y: 520), endRadius: 430, options: [])
        }

        // Three layered deck cards floating inside a generous margin (back → middle → front).
        drawCard(in: ctx, cs: cs,
                 rect: CGRect(x: 274, y: 454, width: 476, height: 300), radius: 44,
                 topColor: CGColor(red: 0.36, green: 0.33, blue: 0.51, alpha: 1),
                 bottomColor: CGColor(red: 0.27, green: 0.25, blue: 0.40, alpha: 1),
                 rimAlpha: 0.20, shadowBlur: 18, shadowAlpha: 0.26)

        drawCard(in: ctx, cs: cs,
                 rect: CGRect(x: 236, y: 368, width: 552, height: 344), radius: 50,
                 topColor: CGColor(red: 0.60, green: 0.57, blue: 0.78, alpha: 1),
                 bottomColor: CGColor(red: 0.47, green: 0.44, blue: 0.65, alpha: 1),
                 rimAlpha: 0.30, shadowBlur: 26, shadowAlpha: 0.34)

        let frontRect = CGRect(x: 196, y: 270, width: 632, height: 386)
        drawCard(in: ctx, cs: cs,
                 rect: frontRect, radius: 56,
                 topColor: CGColor(red: 0.96, green: 0.95, blue: 0.99, alpha: 1),
                 bottomColor: CGColor(red: 0.86, green: 0.83, blue: 0.95, alpha: 1),
                 rimAlpha: 0.75, shadowBlur: 38, shadowAlpha: 0.46)

        // Quiet minimalist window-bar accent on the front card (clean pill + subtle cyan active dot).
        let pill = CGRect(x: frontRect.minX + 64, y: frontRect.maxY - 76, width: 144, height: 24)
        ctx.setFillColor(CGColor(red: 0.31, green: 0.27, blue: 0.46, alpha: 0.26))
        ctx.addPath(CGPath(roundedRect: pill, cornerWidth: 12, cornerHeight: 12, transform: nil))
        ctx.fillPath()

        let accentDot = CGRect(x: frontRect.maxX - 88, y: frontRect.maxY - 76, width: 24, height: 24)
        ctx.setFillColor(CGColor(red: 0.42, green: 0.77, blue: 0.88, alpha: 0.92))
        ctx.fillEllipse(in: accentDot)

        ctx.restoreGState()

        // Crisp 1-unit specular inner rim around the squircle.
        ctx.setStrokeColor(CGColor(red: 0.88, green: 0.86, blue: 1.0, alpha: 0.18))
        ctx.setLineWidth(4)
        ctx.addPath(squirclePath(in: bgRect.insetBy(dx: 2, dy: 2), radius: 184))
        ctx.strokePath()

        ctx.restoreGState()
    }

    private static func drawCard(
        in ctx: CGContext, cs: CGColorSpace, rect: CGRect, radius: CGFloat,
        topColor: CGColor, bottomColor: CGColor, rimAlpha: CGFloat,
        shadowBlur: CGFloat, shadowAlpha: CGFloat
    ) {
        let path = CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil)

        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: shadowBlur,
                      color: CGColor(red: 0.04, green: 0.03, blue: 0.10, alpha: shadowAlpha))
        ctx.setFillColor(topColor)
        ctx.addPath(path)
        ctx.fillPath()
        ctx.restoreGState()

        ctx.saveGState()
        ctx.addPath(path)
        ctx.clip()
        if let grad = CGGradient(colorsSpace: cs, colors: [topColor, bottomColor] as CFArray, locations: [0, 1]) {
            ctx.drawLinearGradient(grad, start: CGPoint(x: rect.midX, y: rect.maxY),
                                   end: CGPoint(x: rect.midX, y: rect.minY), options: [])
        }
        ctx.restoreGState()

        ctx.setStrokeColor(CGColor(red: 1, green: 1, blue: 1, alpha: rimAlpha))
        ctx.setLineWidth(3)
        ctx.addPath(CGPath(roundedRect: rect.insetBy(dx: 1.5, dy: 1.5), cornerWidth: radius - 1.5, cornerHeight: radius - 1.5, transform: nil))
        ctx.strokePath()
    }

    private static func squirclePath(in rect: CGRect, radius: CGFloat) -> CGPath {
        NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius).cgPathCompatible
    }
}

private extension NSBezierPath {
    var cgPathCompatible: CGPath {
        if #available(macOS 14.0, *) { return cgPath }
        let path = CGMutablePath()
        var pts = [NSPoint](repeating: .zero, count: 3)
        for i in 0..<elementCount {
            switch element(at: i, associatedPoints: &pts) {
            case .moveTo: path.move(to: pts[0])
            case .lineTo: path.addLine(to: pts[0])
            case .curveTo: path.addCurve(to: pts[2], control1: pts[0], control2: pts[1])
            case .closePath: path.closeSubpath()
            case .cubicCurveTo: path.addCurve(to: pts[2], control1: pts[0], control2: pts[1])
            case .quadraticCurveTo: path.addQuadCurve(to: pts[1], control: pts[0])
            @unknown default: break
            }
        }
        return path
    }
}
