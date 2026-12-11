import AppKit

/// The dark machined family: settings, the system commands and the calculator stand on a
/// graphite squircle with a brighter metallic rim, with their marks in brushed silver.
extension FlashCommandIconArt {
    static let graphiteTop: UInt32 = 0x2C2C31
    static let graphiteBottom: UInt32 = 0x1A1A1E
    static let silverTop: UInt32 = 0xF4F4F7
    static let silverBottom: UInt32 = 0xA9A9B2
    static let emerald: UInt32 = 0x34D98A

    static func graphite(_ ctx: CGContext) {
        tile(ctx, graphiteTop, graphiteBottom, rim: 0.42, gloss: 0.08)
    }

    static func settings(_ ctx: CGContext, _ px: CGFloat) {
        graphite(ctx)
        let teeth = 8
        let outer: CGFloat = 33
        let inner: CGFloat = 25.5
        let gear = CGMutablePath()
        for index in 0..<teeth {
            let mid = CGFloat(index) * 2 * .pi / CGFloat(teeth) - .pi / 2
            let points: [(CGFloat, CGFloat)] = [
                (mid - 0.36, inner), (mid - 0.2, outer), (mid + 0.2, outer), (mid + 0.36, inner),
            ]
            for (offset, (angle, radius)) in points.enumerated() {
                let point = CGPoint(x: 50 + cos(angle) * radius, y: 50 + sin(angle) * radius)
                if index == 0, offset == 0 { gear.move(to: point) } else { gear.addLine(to: point) }
            }
            let next = mid + 2 * .pi / CGFloat(teeth) - 0.36
            gear.addArc(
                center: CGPoint(x: 50, y: 50), radius: inner, startAngle: mid + 0.36, endAngle: next, clockwise: false)
        }
        gear.closeSubpath()
        gear.addPath(circle(50, 50, 10.5))
        shadowed(ctx, px, alpha: 0.45, blur: 3, drop: 1) {
            fill(ctx, gear, rgb(silverTop), rgb(silverBottom), y0: 17, y1: 83, evenOdd: true)
        }
        stroke(ctx, circle(50, 50, 17), rgb(0x6E6E78, 0.55), width: 2.5)
    }

    static func lock(_ ctx: CGContext, _ px: CGFloat) {
        graphite(ctx)
        let shackle = CGMutablePath()
        shackle.move(to: CGPoint(x: 36, y: 48))
        shackle.addLine(to: CGPoint(x: 36, y: 35))
        shackle.addArc(center: CGPoint(x: 50, y: 35), radius: 14, startAngle: .pi, endAngle: 0, clockwise: false)
        shackle.addLine(to: CGPoint(x: 64, y: 48))
        gradientStroke(ctx, shackle, rgb(silverTop), rgb(0x8E8E98), width: 7, y0: 20, y1: 48)
        shadowed(ctx, px, alpha: 0.45, blur: 3, drop: 1) {
            fill(ctx, rounded(26, 45, 48, 37, 8), rgb(silverTop), rgb(silverBottom), y0: 45, y1: 82)
        }
        fill(ctx, circle(50, 60, 5.5), rgb(0x1E1E22))
        fill(ctx, rounded(47.5, 61, 5, 12, 2.5), rgb(0x1E1E22))
    }

    static func darkMode(_ ctx: CGContext, _ px: CGFloat) {
        graphite(ctx)
        let disc = circle(50, 50, 27)
        shadowed(ctx, px, alpha: 0.45, blur: 3, drop: 1) { fill(ctx, disc, rgb(0x1C1C20)) }
        ctx.saveGState()
        ctx.addPath(disc)
        ctx.clip()
        fill(
            ctx, CGPath(rect: CGRect(x: 0, y: 0, width: 50, height: 100), transform: nil), rgb(silverTop),
            rgb(silverBottom), y0: 23, y1: 77)
        ctx.restoreGState()
        gradientStroke(ctx, disc, rgb(silverTop), rgb(0x8E8E98), width: 4, y0: 23, y1: 77)
    }

    static func monitor(_ ctx: CGContext, _ px: CGFloat) {
        graphite(ctx)
        let center = CGPoint(x: 50, y: 58)
        let start = CGFloat.pi * 0.8
        let end = CGFloat.pi * 2.2
        let track = CGMutablePath()
        track.addArc(center: center, radius: 28, startAngle: start, endAngle: end, clockwise: false)
        stroke(ctx, track, rgb(0xFFFFFF, 0.2), width: 7)
        let reading = CGMutablePath()
        reading.addArc(center: center, radius: 28, startAngle: start, endAngle: .pi * 1.62, clockwise: false)
        stroke(ctx, reading, rgb(emerald), width: 7)
        let angle = CGFloat.pi * 1.62
        shadowed(ctx, px, alpha: 0.4, blur: 2, drop: 1) {
            line(
                ctx, center.x, center.y, center.x + cos(angle) * 22, center.y + sin(angle) * 22, rgb(0xFFFFFF), width: 5
            )
            fill(ctx, circle(center.x, center.y, 6), rgb(silverTop), rgb(silverBottom), y0: 52, y1: 64)
        }
    }

    static func power(_ ctx: CGContext, _ px: CGFloat) {
        graphite(ctx)
        let arc = CGMutablePath()
        arc.addArc(
            center: CGPoint(x: 50, y: 53), radius: 23, startAngle: -.pi / 2 + 0.62, endAngle: -.pi / 2 - 0.62,
            clockwise: false)
        shadowed(ctx, px, alpha: 0.4, blur: 2, drop: 1) {
            gradientStroke(ctx, arc, rgb(silverTop), rgb(silverBottom), width: 7.5, y0: 27, y1: 79)
            line(ctx, 50, 22, 50, 50, rgb(silverTop), width: 7.5)
        }
    }

    static func calculator(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0x3A3A3F, 0x222226, rim: 0.4, gloss: 0.08)
        let keys: [(CGFloat, CGFloat)] = [(19, 19), (53, 19), (19, 53), (53, 53)]
        for (index, key) in keys.enumerated() {
            let path = rounded(key.0, key.1, 28, 28, 8)
            shadowed(ctx, px, alpha: 0.4, blur: 2, drop: 1) {
                if index == 3 {
                    fill(ctx, path, rgb(0xFF9466), rgb(0xF0563A), y0: key.1, y1: key.1 + 28)
                } else {
                    fill(ctx, path, rgb(0xEDEDF1), rgb(0xB8B8C1), y0: key.1, y1: key.1 + 28)
                }
            }
        }
        let ink = rgb(0x2A2A2F)
        line(ctx, 27, 33, 39, 33, ink, width: 4.5)
        line(ctx, 33, 27, 33, 39, ink, width: 4.5)
        line(ctx, 61, 33, 73, 33, ink, width: 4.5)
        line(ctx, 28, 62, 38, 72, ink, width: 4.5)
        line(ctx, 38, 62, 28, 72, ink, width: 4.5)
        line(ctx, 61, 63, 73, 63, rgb(0xFFFFFF), width: 4.5)
        line(ctx, 61, 71, 73, 71, rgb(0xFFFFFF), width: 4.5)
    }

    /// Any other system command: its SF Symbol, filled with the brushed-silver gradient.
    static func machined(_ ctx: CGContext, _ px: CGFloat, symbol: String) {
        graphite(ctx)
        // Drawn large and bold, then scaled into the tile: a regular weight at row size is a hairline.
        let configuration = NSImage.SymbolConfiguration(pointSize: max(px, 64), weight: .bold)
        guard
            let image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
                .withSymbolConfiguration(configuration),
            let mask = image.cgImage(forProposedRect: nil, context: nil, hints: nil)
        else { return }
        let aspect = CGFloat(mask.width) / CGFloat(max(mask.height, 1))
        let height: CGFloat = aspect > 1 ? 58 / aspect : 54
        let width = height * aspect
        let rect = CGRect(x: 50 - width / 2, y: 50 - height / 2, width: width, height: height)
        ctx.saveGState()
        // The grid is y-down; a mask is drawn y-up, so it is flipped around its own rectangle.
        ctx.translateBy(x: 0, y: rect.midY * 2)
        ctx.scaleBy(x: 1, y: -1)
        ctx.clip(to: rect, mask: mask)
        ctx.translateBy(x: 0, y: rect.midY * 2)
        ctx.scaleBy(x: 1, y: -1)
        fill(ctx, CGPath(rect: rect, transform: nil), rgb(silverTop), rgb(silverBottom), y0: rect.minY, y1: rect.maxY)
        ctx.restoreGState()
    }
}
