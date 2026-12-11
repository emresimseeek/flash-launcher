import AppKit
import CoreText

/// A built-in command's own layered icon: a coloured squircle with a small scene on it (a paper
/// card, a folder, a dial), instead of one white symbol on a gradient, so a column of commands
/// reads like a row of real Mac apps.
public enum FlashCommandIcon: Hashable, Sendable {
    case clipboard
    case snippets
    case store
    case calendar
    case files
    case windows
    case emoji
    case settings
    case lock
    case darkMode
    case monitor
    case power
    case calculator
    case timers
    case quicklinks
    case notes
    case whatsNew
    /// Any other system command: its symbol in brushed silver on the machined graphite tile, so
    /// the whole `system.*` family shares one dark look.
    case machined(symbol: String)

    /// Every drawn scene, for tests and previews; `machined` is open-ended and left out.
    public static let scenes: [FlashCommandIcon] = [
        .clipboard, .snippets, .store, .calendar, .files, .windows, .emoji, .settings, .lock, .darkMode,
        .monitor, .power, .calculator, .timers, .quicklinks, .notes, .whatsNew,
    ]
}

/// Draws the icons on a 100-unit grid with y pointing down. Every colour of the icon set lives
/// here and in `FlashCommandIconArt+Machined.swift`, inside the design adapter.
enum FlashCommandIconArt {
    static let grid: CGFloat = 100
    /// The macOS app-icon squircle: about 22.5 % of the side.
    static let tileRadius: CGFloat = 22.5
    /// The thinnest stroke on the grid: at a 20 pt @1x row icon one unit is a fifth of a pixel,
    /// so anything thinner than this turns to mush.
    static let minimumLineUnits: CGFloat = 4

    /// Renders `icon` as a square sRGB bitmap `pixels` wide.
    static func cgImage(_ icon: FlashCommandIcon, pixels: Int) -> CGImage? {
        guard pixels > 0, let space = CGColorSpace(name: CGColorSpace.sRGB),
            let ctx = CGContext(
                data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        let side = CGFloat(pixels)
        ctx.interpolationQuality = .high
        ctx.setShouldAntialias(true)
        ctx.translateBy(x: 0, y: side)
        ctx.scaleBy(x: side / grid, y: -side / grid)
        draw(icon, in: ctx, pixels: side)
        return ctx.makeImage()
    }

    static func draw(_ icon: FlashCommandIcon, in ctx: CGContext, pixels: CGFloat) {
        switch icon {
        case .clipboard: clipboard(ctx, pixels)
        case .snippets: snippets(ctx, pixels)
        case .store: store(ctx, pixels)
        case .calendar: calendar(ctx, pixels)
        case .files: files(ctx, pixels)
        case .windows: windows(ctx, pixels)
        case .emoji: emoji(ctx, pixels)
        case .quicklinks: quicklinks(ctx, pixels)
        case .notes: notes(ctx, pixels)
        case .whatsNew: whatsNew(ctx, pixels)
        case .timers: timers(ctx, pixels)
        case .settings: settings(ctx, pixels)
        case .lock: lock(ctx, pixels)
        case .darkMode: darkMode(ctx, pixels)
        case .monitor: monitor(ctx, pixels)
        case .power: power(ctx, pixels)
        case .calculator: calculator(ctx, pixels)
        case .machined(let symbol): machined(ctx, pixels, symbol: symbol)
        }
    }

    // MARK: primitives

    static func rgb(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
        CGColor(
            srgbRed: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255, alpha: alpha)
    }

    static func rounded(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: CGFloat) -> CGPath {
        CGPath(roundedRect: CGRect(x: x, y: y, width: w, height: h), cornerWidth: r, cornerHeight: r, transform: nil)
    }

    static func circle(_ cx: CGFloat, _ cy: CGFloat, _ r: CGFloat) -> CGPath {
        CGPath(ellipseIn: CGRect(x: cx - r, y: cy - r, width: r * 2, height: r * 2), transform: nil)
    }

    static var tilePath: CGPath { rounded(0, 0, grid, grid, tileRadius) }

    /// Fills `path` with a vertical gradient from `top` (at `y0`) to `bottom` (at `y1`).
    static func fill(
        _ ctx: CGContext, _ path: CGPath, _ top: CGColor, _ bottom: CGColor, y0: CGFloat = 0, y1: CGFloat = 100,
        evenOdd: Bool = false
    ) {
        guard let gradient = CGGradient(colorsSpace: nil, colors: [top, bottom] as CFArray, locations: [0, 1])
        else { return }
        ctx.saveGState()
        ctx.addPath(path)
        if evenOdd { ctx.clip(using: .evenOdd) } else { ctx.clip() }
        ctx.drawLinearGradient(
            gradient, start: CGPoint(x: 0, y: y0), end: CGPoint(x: 0, y: y1),
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
        ctx.restoreGState()
    }

    static func fill(_ ctx: CGContext, _ path: CGPath, _ color: CGColor) {
        ctx.saveGState()
        ctx.addPath(path)
        ctx.setFillColor(color)
        ctx.fillPath()
        ctx.restoreGState()
    }

    /// Strokes `path` with round caps and joins.
    static func stroke(_ ctx: CGContext, _ path: CGPath, _ color: CGColor, width: CGFloat) {
        ctx.saveGState()
        ctx.addPath(path)
        ctx.setStrokeColor(color)
        ctx.setLineWidth(max(width, minimumLineUnits * 0.6))
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)
        ctx.strokePath()
        ctx.restoreGState()
    }

    /// Strokes `path` and paints the stroke with a vertical gradient.
    static func gradientStroke(
        _ ctx: CGContext, _ path: CGPath, _ top: CGColor, _ bottom: CGColor, width: CGFloat, y0: CGFloat,
        y1: CGFloat
    ) {
        let outline = path.copy(strokingWithWidth: width, lineCap: .round, lineJoin: .round, miterLimit: 4)
        fill(ctx, outline, top, bottom, y0: y0, y1: y1)
    }

    static func line(
        _ ctx: CGContext, _ x1: CGFloat, _ y1: CGFloat, _ x2: CGFloat, _ y2: CGFloat, _ color: CGColor,
        width: CGFloat
    ) {
        let path = CGMutablePath()
        path.move(to: CGPoint(x: x1, y: y1))
        path.addLine(to: CGPoint(x: x2, y: y2))
        stroke(ctx, path, color, width: width)
    }

    /// Runs `body` with a soft drop shadow below it. Shadow offsets and blur are in device space,
    /// which the y-down grid transform does not flip, so the offset is negative to fall downward.
    static func shadowed(
        _ ctx: CGContext, _ pixels: CGFloat, alpha: CGFloat = 0.28, blur: CGFloat = 4, drop: CGFloat = 1.5,
        _ body: () -> Void
    ) {
        let scale = pixels / grid
        ctx.saveGState()
        ctx.setShadow(
            offset: CGSize(width: 0, height: -drop * scale), blur: blur * scale, color: rgb(0x000000, alpha))
        ctx.beginTransparencyLayer(auxiliaryInfo: nil)
        body()
        ctx.endTransparencyLayer()
        ctx.restoreGState()
    }

    /// The coloured squircle every icon stands on: a vertical gradient, a soft gloss over the
    /// upper half, and a 1-unit specular rim that is bright at the top and fades downward.
    static func tile(_ ctx: CGContext, _ top: UInt32, _ bottom: UInt32, rim: CGFloat = 0.32, gloss: CGFloat = 0.14) {
        fill(ctx, tilePath, rgb(top), rgb(bottom))
        fill(ctx, tilePath, rgb(0xFFFFFF, gloss), rgb(0xFFFFFF, 0), y0: 0, y1: 55)
        let rimPath = rounded(1, 1, grid - 2, grid - 2, tileRadius - 1)
        gradientStroke(ctx, rimPath, rgb(0xFFFFFF, rim), rgb(0xFFFFFF, rim * 0.15), width: 2, y0: 0, y1: 100)
    }

    /// A white paper card with a hairline shadow.
    static func card(
        _ ctx: CGContext, _ pixels: CGFloat, _ rect: CGRect, radius: CGFloat, top: UInt32 = 0xFFFFFF,
        bottom: UInt32 = 0xF1F1F4
    ) {
        let path = rounded(rect.minX, rect.minY, rect.width, rect.height, radius)
        shadowed(ctx, pixels) { fill(ctx, path, rgb(top), rgb(bottom), y0: rect.minY, y1: rect.maxY) }
    }

    /// Draws `text` centred on `center` in the bold system font, upright in the y-down grid.
    static func text(_ ctx: CGContext, _ text: String, size: CGFloat, center: CGPoint, color: CGColor) {
        let font = NSFont.systemFont(ofSize: size, weight: .bold) as CTFont
        let attributed = NSAttributedString(
            string: text,
            attributes: [
                NSAttributedString.Key(kCTFontAttributeName as String): font,
                NSAttributedString.Key(kCTForegroundColorAttributeName as String): color,
            ])
        let ctLine = CTLineCreateWithAttributedString(attributed)
        var ascent: CGFloat = 0
        var descent: CGFloat = 0
        var leading: CGFloat = 0
        let width = CGFloat(CTLineGetTypographicBounds(ctLine, &ascent, &descent, &leading))
        let capHeight = CTFontGetCapHeight(font)
        ctx.saveGState()
        ctx.translateBy(x: center.x - width / 2, y: center.y + capHeight / 2)
        ctx.scaleBy(x: 1, y: -1)
        ctx.textPosition = .zero
        CTLineDraw(ctLine, ctx)
        ctx.restoreGState()
    }

    /// A four-point sparkle: concave sides pulled toward the centre.
    static func sparkle(_ cx: CGFloat, _ cy: CGFloat, _ r: CGFloat) -> CGPath {
        let path = CGMutablePath()
        let pinch = r * 0.16
        path.move(to: CGPoint(x: cx, y: cy - r))
        path.addQuadCurve(to: CGPoint(x: cx + r, y: cy), control: CGPoint(x: cx + pinch, y: cy - pinch))
        path.addQuadCurve(to: CGPoint(x: cx, y: cy + r), control: CGPoint(x: cx + pinch, y: cy + pinch))
        path.addQuadCurve(to: CGPoint(x: cx - r, y: cy), control: CGPoint(x: cx - pinch, y: cy + pinch))
        path.addQuadCurve(to: CGPoint(x: cx, y: cy - r), control: CGPoint(x: cx - pinch, y: cy - pinch))
        path.closeSubpath()
        return path
    }

    // MARK: colourful scenes

    static func clipboard(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0xFBC04F, 0xEC8420)
        card(ctx, px, CGRect(x: 24, y: 20, width: 52, height: 66), radius: 7)
        let clip = rounded(36, 12, 28, 15, 5.5)
        shadowed(ctx, px, alpha: 0.3, blur: 3, drop: 1) {
            fill(ctx, clip, rgb(0x5A3F1C), rgb(0x3A2810), y0: 12, y1: 27)
        }
        fill(ctx, rounded(42, 16, 16, 4, 2), rgb(0xFFFFFF, 0.35))
        let ink = rgb(0xD9CDBC)
        line(ctx, 33, 42, 67, 42, ink, width: 5)
        line(ctx, 33, 54, 67, 54, ink, width: 5)
        line(ctx, 33, 66, 54, 66, ink, width: 5)
    }

    static func snippets(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0x52AAFF, 0x1F6DE3)
        card(ctx, px, CGRect(x: 21, y: 18, width: 58, height: 64), radius: 8)
        fill(ctx, rounded(29, 28, 32, 12, 6), rgb(0x8FD0FF), rgb(0x5BB4FF), y0: 28, y1: 40)
        let ink = rgb(0xD3DCE7)
        line(ctx, 31, 52, 69, 52, ink, width: 5)
        line(ctx, 31, 63, 69, 63, ink, width: 5)
        line(ctx, 31, 74, 52, 74, ink, width: 5)
    }

    static func store(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0xFF8370, 0xE0434C)
        let handle = CGMutablePath()
        handle.addArc(center: CGPoint(x: 50, y: 36), radius: 12, startAngle: .pi, endAngle: 0, clockwise: false)
        stroke(ctx, handle, rgb(0xFFFFFF), width: 6)
        card(ctx, px, CGRect(x: 22, y: 34, width: 56, height: 46), radius: 8)
        fill(ctx, rounded(32, 46, 36, 5, 2.5), rgb(0xF6D3CF))
        shadowed(ctx, px, alpha: 0.3, blur: 3, drop: 1) {
            fill(ctx, circle(72, 73, 15), rgb(0xFFFFFF))
            fill(ctx, circle(72, 73, 12), rgb(0x4C94FF), rgb(0x1F6BEF), y0: 61, y1: 85)
        }
        let check = CGMutablePath()
        check.move(to: CGPoint(x: 66, y: 73.5))
        check.addLine(to: CGPoint(x: 70.5, y: 78))
        check.addLine(to: CGPoint(x: 78, y: 68.5))
        stroke(ctx, check, rgb(0xFFFFFF), width: 4.5)
    }

    static func calendar(_ ctx: CGContext, _ px: CGFloat) {
        fill(ctx, tilePath, rgb(0xFFFFFF), rgb(0xE9E9EE))
        ctx.saveGState()
        ctx.addPath(tilePath)
        ctx.clip()
        fill(
            ctx, CGPath(rect: CGRect(x: 0, y: 0, width: 100, height: 31), transform: nil), rgb(0xFF6A5E), rgb(0xE8433A),
            y0: 0, y1: 31)
        fill(ctx, CGPath(rect: CGRect(x: 0, y: 30, width: 100, height: 1.5), transform: nil), rgb(0x000000, 0.12))
        ctx.restoreGState()
        fill(ctx, circle(30, 15.5, 3.4), rgb(0xFFFFFF, 0.9))
        fill(ctx, circle(70, 15.5, 3.4), rgb(0xFFFFFF, 0.9))
        text(ctx, "11", size: 46, center: CGPoint(x: 50, y: 65), color: rgb(0x1D1D1F))
        gradientStroke(
            ctx, rounded(1, 1, 98, 98, tileRadius - 1), rgb(0x000000, 0.10), rgb(0x000000, 0.18), width: 2, y0: 0,
            y1: 100)
    }

    static func files(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0x2A5687, 0x12274A, rim: 0.36)
        let back = CGMutablePath()
        back.move(to: CGPoint(x: 18, y: 32))
        back.addLine(to: CGPoint(x: 18, y: 28))
        back.addQuadCurve(to: CGPoint(x: 23, y: 23), control: CGPoint(x: 18, y: 23))
        back.addLine(to: CGPoint(x: 38, y: 23))
        back.addLine(to: CGPoint(x: 44, y: 29))
        back.addLine(to: CGPoint(x: 77, y: 29))
        back.addQuadCurve(to: CGPoint(x: 82, y: 34), control: CGPoint(x: 82, y: 29))
        back.addLine(to: CGPoint(x: 82, y: 60))
        back.addLine(to: CGPoint(x: 18, y: 60))
        back.closeSubpath()
        fill(ctx, back, rgb(0x5DB5F7), rgb(0x2F86D8), y0: 23, y1: 60)
        shadowed(ctx, px, alpha: 0.32, blur: 4, drop: 1) {
            fill(ctx, rounded(16, 36, 68, 42, 6), rgb(0x86D2FF), rgb(0x3E9CEB), y0: 36, y1: 78)
        }
        fill(ctx, rounded(16, 36, 68, 2.5, 1.2), rgb(0xFFFFFF, 0.45))
        shadowed(ctx, px, alpha: 0.35, blur: 3, drop: 1) {
            stroke(ctx, circle(58, 58, 11.5), rgb(0xFFFFFF), width: 5.5)
            line(ctx, 66.5, 66.5, 77, 77, rgb(0xFFFFFF), width: 7)
        }
        fill(ctx, circle(58, 58, 8.75), rgb(0xFFFFFF, 0.22))
    }

    static func windows(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0x8C7BFA, 0x4E3ED3)
        let frame = rounded(14, 20, 72, 60, 9)
        shadowed(ctx, px, alpha: 0.3) { fill(ctx, frame, rgb(0xFFFFFF, 0.28), rgb(0xFFFFFF, 0.16), y0: 20, y1: 80) }
        stroke(ctx, frame, rgb(0xFFFFFF, 0.55), width: 2)
        fill(ctx, circle(22, 27.5, 2.6), rgb(0xFF6B61))
        fill(ctx, circle(29.5, 27.5, 2.6), rgb(0xFFC23D))
        fill(ctx, circle(37, 27.5, 2.6), rgb(0x3CCB5A))
        fill(ctx, rounded(19, 34, 30, 41, 4.5), rgb(0xFFFFFF), rgb(0xEDEBFF), y0: 34, y1: 75)
        fill(ctx, rounded(52, 34, 29, 41, 4.5), rgb(0xFFFFFF, 0.62), rgb(0xFFFFFF, 0.45), y0: 34, y1: 75)
        fill(ctx, rounded(23, 40, 18, 4, 2), rgb(0xC9C2FF))
        fill(ctx, rounded(23, 48, 22, 4, 2), rgb(0xDCD7FF))
    }

    static func emoji(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0xFFCF45, 0xF39C1E)
        shadowed(ctx, px, alpha: 0.25, blur: 4, drop: 1.5) {
            fill(ctx, circle(50, 51, 31), rgb(0xFFF09A), rgb(0xFFC83A), y0: 20, y1: 82)
        }
        let ink = rgb(0x5B3A08)
        fill(ctx, CGPath(ellipseIn: CGRect(x: 36, y: 37, width: 8, height: 12), transform: nil), ink)
        fill(ctx, CGPath(ellipseIn: CGRect(x: 56, y: 37, width: 8, height: 12), transform: nil), ink)
        let smile = CGMutablePath()
        smile.addArc(
            center: CGPoint(x: 50, y: 52), radius: 17, startAngle: .pi * 0.18, endAngle: .pi * 0.82, clockwise: false)
        stroke(ctx, smile, ink, width: 5.5)
        fill(ctx, CGPath(ellipseIn: CGRect(x: 26, y: 55, width: 10, height: 6), transform: nil), rgb(0xFF8A5B, 0.35))
        fill(ctx, CGPath(ellipseIn: CGRect(x: 64, y: 55, width: 10, height: 6), transform: nil), rgb(0xFF8A5B, 0.35))
    }

    static func quicklinks(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0x4AD2F4, 0x1A8BCB)
        if let glow = CGGradient(
            colorsSpace: nil, colors: [rgb(0xFFFFFF, 0.38), rgb(0xFFFFFF, 0)] as CFArray, locations: [0, 1])
        {
            ctx.saveGState()
            ctx.addPath(tilePath)
            ctx.clip()
            ctx.drawRadialGradient(
                glow, startCenter: CGPoint(x: 28, y: 24), startRadius: 0, endCenter: CGPoint(x: 28, y: 24),
                endRadius: 46, options: [])
            ctx.restoreGState()
        }
        shadowed(ctx, px, alpha: 0.3, blur: 3, drop: 1) {
            for link in [CGPoint(x: 39, y: 61), CGPoint(x: 61, y: 39)] {
                var turn = CGAffineTransform(translationX: link.x, y: link.y).rotated(by: -.pi / 4)
                let ring = CGPath(
                    roundedRect: CGRect(x: -17, y: -10, width: 34, height: 20), cornerWidth: 10, cornerHeight: 10,
                    transform: &turn)
                stroke(ctx, ring, rgb(0xFFFFFF), width: 7)
            }
        }
    }

    static func notes(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0xF8D27A, 0xE6A43A)
        let rect = CGRect(x: 23, y: 15, width: 54, height: 70)
        card(ctx, px, rect, radius: 7, top: 0xFFFDF6, bottom: 0xF7F1E2)
        ctx.saveGState()
        ctx.addPath(rounded(rect.minX, rect.minY, rect.width, rect.height, 7))
        ctx.clip()
        fill(
            ctx, CGPath(rect: CGRect(x: 23, y: 15, width: 54, height: 16), transform: nil), rgb(0xFFDC4A),
            rgb(0xF9C623),
            y0: 15, y1: 31)
        ctx.restoreGState()
        let ink = rgb(0xE2D6BD)
        line(ctx, 31, 44, 69, 44, ink, width: 4.5)
        line(ctx, 31, 55, 69, 55, ink, width: 4.5)
        line(ctx, 31, 66, 69, 66, ink, width: 4.5)
        line(ctx, 31, 77, 52, 77, ink, width: 4.5)
    }

    static func whatsNew(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0xFF6C8C, 0xC92C7E)
        shadowed(ctx, px, alpha: 0.28, blur: 4, drop: 1) {
            fill(ctx, sparkle(43, 57, 27), rgb(0xFFFFFF), rgb(0xFFE3EE), y0: 30, y1: 84)
            fill(ctx, sparkle(71, 29, 13), rgb(0xFFFFFF), rgb(0xFFE3EE), y0: 16, y1: 42)
            fill(ctx, sparkle(74, 70, 8), rgb(0xFFFFFF, 0.92))
        }
    }

    static func timers(_ ctx: CGContext, _ px: CGFloat) {
        tile(ctx, 0xF55E7D, 0xC2234A)
        fill(ctx, rounded(44, 12, 12, 9, 2.5), rgb(0xFFFFFF), rgb(0xF0D3DA), y0: 12, y1: 21)
        shadowed(ctx, px, alpha: 0.3) {
            fill(ctx, circle(50, 55, 29), rgb(0xFFFFFF), rgb(0xEDEDF1), y0: 26, y1: 84)
        }
        let tick = rgb(0x3A3A40, 0.55)
        line(ctx, 50, 31, 50, 35, tick, width: 3.5)
        line(ctx, 74, 55, 70, 55, tick, width: 3.5)
        line(ctx, 50, 79, 50, 75, tick, width: 3.5)
        line(ctx, 26, 55, 30, 55, tick, width: 3.5)
        line(ctx, 50, 55, 63, 41, rgb(0xF2453D), width: 5)
        line(ctx, 50, 55, 50, 40, rgb(0x2C2C30), width: 4)
        fill(ctx, circle(50, 55, 4.5), rgb(0xF2453D))
    }
}
