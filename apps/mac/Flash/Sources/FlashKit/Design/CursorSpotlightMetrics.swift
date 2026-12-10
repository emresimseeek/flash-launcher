import AppKit
import Foundation

/// Design tokens, ring geometry, timing cadence, and colour palettes for Presentation Cursor Spotlight.
/// Kept inside `Design/` so every UI value stays centralized and `ui-values` stays clean.
public enum CursorSpotlightMetrics {
    /// Allowed spotlight ring radius bounds and resize step in points.
    public static let minRadius: CGFloat = 24
    public static let maxRadius: CGFloat = 120
    public static let defaultRadius: CGFloat = 44
    public static let radiusStep: CGFloat = 12

    /// Ring stroke, outer glow halo, and window padding metrics in points.
    public static let ringStrokeWidth: CGFloat = 4
    public static let haloStrokeWidth: CGFloat = 8
    public static let outerHaloPadding: CGFloat = 10
    public static let diameterMultiplier: CGFloat = 2
    public static let halfDivisor: CGFloat = 2

    /// Ring and soft halo opacities.
    public static let ringAlpha: CGFloat = 0.90
    public static let haloAlpha: CGFloat = 0.24
    public static let amberFillAlpha: CGFloat = 0.08

    /// ~60 Hz tracking cadence used strictly while active (zero timers while off).
    public static let trackingInterval: TimeInterval = 1.0 / 60.0
    public static let timerTolerance: TimeInterval = 0.004

    /// Presentation palette matching Windows PR #232: Warm Champagne, Amber Halo, Crimson Pointer.
    public static let champagneColor = NSColor(
        srgbRed: 214.0 / 255.0,
        green: 207.0 / 255.0,
        blue: 194.0 / 255.0,
        alpha: 1.0
    )
    public static let amberColor = NSColor(
        srgbRed: 245.0 / 255.0,
        green: 166.0 / 255.0,
        blue: 35.0 / 255.0,
        alpha: 1.0
    )
    public static let crimsonColor = NSColor(
        srgbRed: 229.0 / 255.0,
        green: 83.0 / 255.0,
        blue: 75.0 / 255.0,
        alpha: 1.0
    )

    /// Primary crisp ring stroke colour for `style`.
    public static func strokeColor(for style: CursorSpotlightStyle) -> NSColor {
        baseColor(for: style).withAlphaComponent(ringAlpha)
    }

    /// Soft outer halo stroke colour for `style`.
    public static func haloColor(for style: CursorSpotlightStyle) -> NSColor {
        baseColor(for: style).withAlphaComponent(haloAlpha)
    }

    /// Optional subtle inner spotlight tint (amber halo carries a warm tint; others stay clear).
    public static func fillColor(for style: CursorSpotlightStyle) -> NSColor? {
        guard style == .amberHalo else { return nil }
        return amberColor.withAlphaComponent(amberFillAlpha)
    }

    private static func baseColor(for style: CursorSpotlightStyle) -> NSColor {
        switch style {
        case .champagneRing: champagneColor
        case .amberHalo: amberColor
        case .crimsonPointer: crimsonColor
        }
    }
}
