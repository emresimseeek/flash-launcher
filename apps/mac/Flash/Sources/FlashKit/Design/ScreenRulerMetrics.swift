import AppKit
import Foundation

/// Design tokens, geometry, and Space Black Matte palette constants for the Screen Ruler overlay.
/// Lives inside `Design/` so every UI metric stays centralized and `ui-values` stays clean.
public enum ScreenRulerMetrics {
    /// Ruler tick intervals and lengths in points.
    public static let tickStep: CGFloat = 10
    public static let majorTickStep: CGFloat = 50
    public static let minorTickLength: CGFloat = 4
    public static let majorTickLength: CGFloat = 9

    /// Maximum number of recent measurements kept in memory during a session.
    public static let maxSavedMeasurements = 8
    /// Minimum drag distance (in points) required to commit a measurement on mouse-up.
    public static let minDragDistance: CGFloat = 1

    /// Geometry and math constants shared by the ruler model and canvas.
    public static let halfDivisor: CGFloat = 2
    public static let defaultScaleFactor: CGFloat = 1
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900
    public static let fullCircleDegrees: Double = 360
    public static let halfCircleDegrees: Double = 180
    public static let angleRoundFactor: Double = 10
    public static let radiansToDegrees: Double = 180.0 / .pi

    /// Line widths, dash pattern, endpoint dot, and overlay opacities.
    public static let crosshairLineWidth: CGFloat = 1
    public static let measureLineWidth: CGFloat = 1.5
    public static let selectionBorderWidth: CGFloat = 1
    public static let endpointRadius: CGFloat = 3.5
    public static let dashLength: CGFloat = 4
    public static let dashGap: CGFloat = 4
    public static let dashPattern: [CGFloat] = [dashLength, dashGap]
    public static let dashPhase: CGFloat = 0

    public static let backdropScrimAlpha: CGFloat = 0.14
    public static let crosshairAlpha: CGFloat = 0.45
    public static let selectionFillAlpha: CGFloat = 0.12
    public static let tickAlpha: CGFloat = 0.72
    public static let savedLineAlpha: CGFloat = 0.48
    public static let hudBackgroundAlpha: CGFloat = 0.94

    /// Space Black Matte floating HUD pill and top hint pill metrics.
    public static let hudCornerRadius = CGFloat(FlashTokens.Radius.control)
    public static let hudBorderWidth = PanelMetrics.dividerWidth
    public static let hudPadH: CGFloat = 12
    public static let hudPadV: CGFloat = 8
    public static let hudLineGap: CGFloat = 3
    public static let hudOffset: CGFloat = 16
    public static let hudEdgeMargin: CGFloat = 12
    public static let hudMinWidth: CGFloat = 196
    public static let hudMaxWidth: CGFloat = 340

    public static let hintPillHeight: CGFloat = 28
    public static let hintPillTopMargin: CGFloat = 18
    public static let hintPillPadH: CGFloat = 14
    public static let hintPillRadius = CGFloat(FlashTokens.Radius.popover)

    /// Space Black Matte HUD pill background (`#0B0B0B` at high opacity).
    @MainActor
    public static func hudBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: hudBackgroundAlpha) ?? base
    }

    /// Hairline border for the floating HUD and hint pills.
    @MainActor
    public static func hudBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle translucent scrim over the measured display so rulers read clearly on bright pages.
    public static let backdropScrimColor: NSColor = FlashTokens.Color.Bg.window.nsColor(
        dark: true, alpha: backdropScrimAlpha)

    /// Champagne (`#D6CFC2`) crosshair lines extending across the active display.
    public static let crosshairColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(
        dark: true, alpha: crosshairAlpha)

    /// Warm ivory (`#F5EFE4`) active ruler stroke for high contrast against any background.
    public static let measureLineColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Champagne (`#D6CFC2`) accent colour for bounding-box edges and axis lock highlights.
    public static let accentColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    /// Ruler tick mark colour.
    public static let tickColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(
        dark: true, alpha: tickAlpha)

    /// Translucent bounding-box fill while dragging a region.
    public static let selectionFillColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(
        dark: true, alpha: selectionFillAlpha)

    /// Muted champagne stroke for previously saved measurements in the current session.
    public static let savedLineColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(
        dark: true, alpha: savedLineAlpha)

    /// Dark core fill inside ruler endpoint dots.
    public static let endpointFillColor: NSColor = FlashTokens.Color.Bg.window.nsColor(dark: true)
}
