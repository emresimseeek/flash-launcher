import AppKit
import Foundation

/// Design tokens, W3C WCAG 2.1 colour math constants, sRGB conversion helpers, and Space Black Matte
/// panel geometry for Screen Color Loupe & Live Contrast Checker. Kept inside `Design/` so `ui-values` stays clean.
public enum ColorLoupeMetrics {
    /// Maximum number of deduplicated colours kept in RAM history.
    public static let maxHistory = 8

    /// RGB / HSL conversion constants.
    public static let channelMax: Double = 255.0
    public static let percentScale: Double = 100.0
    public static let hueSectorDegrees: Double = 60.0
    public static let hueFullCircle = 360
    public static let half: Double = 0.5
    public static let two: Double = 2.0
    public static let four: Double = 4.0
    public static let six: Double = 6.0
    public static let epsilon: Double = 0.000_000_001

    /// W3C WCAG 2.1 relative luminance and contrast ratio constants.
    public static let srgbLinearThreshold: Double = 0.04045
    public static let srgbLinearDivisor: Double = 12.92
    public static let srgbGammaOffset: Double = 0.055
    public static let srgbGammaDivisor: Double = 1.055
    public static let srgbGammaExponent: Double = 2.4
    public static let lumWeightR: Double = 0.2126
    public static let lumWeightG: Double = 0.7152
    public static let lumWeightB: Double = 0.0722
    public static let contrastOffset: Double = 0.05
    public static let wcagAaaMin: Double = 7.0
    public static let wcagAaMin: Double = 4.5
    public static let wcagAaLargeMin: Double = 3.0

    /// Space Black Matte floating panel dimensions and spacing in points.
    public static let panelWidth: CGFloat = 344
    public static let panelHeight: CGFloat = 256
    public static let panelCornerRadius: CGFloat = 16
    public static let screenMargin: CGFloat = 20
    public static let padding: CGFloat = 14
    public static let rowGap: CGFloat = 10
    public static let itemGap: CGFloat = 8
    public static let headerHeight: CGFloat = 24
    public static let swatchSize: CGFloat = 44
    public static let swatchCornerRadius: CGFloat = 10
    public static let previewHeight: CGFloat = 52
    public static let previewCornerRadius: CGFloat = 10
    public static let buttonHeight: CGFloat = 26
    public static let buttonCornerRadius: CGFloat = 8
    public static let copyButtonWidth: CGFloat = 54
    public static let formatButtonWidth: CGFloat = 48
    public static let iconButtonWidth: CGFloat = 24
    public static let badgeHeight: CGFloat = 22
    public static let badgeCornerRadius: CGFloat = 11
    public static let badgeMinWidth: CGFloat = 112
    public static let historyDotSize: CGFloat = 24
    public static let historyDotRadius: CGFloat = 6
    public static let historyGap: CGFloat = 6
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.96
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let halfDivisor: CGFloat = 2
    public static let fourColumnCount: CGFloat = 4
    public static let threeGapCount: CGFloat = 3
    public static let minDockWidth: CGFloat = 280

    /// Fallback display size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Converts an `RgbColor` into an sRGB `NSColor`.
    public static func nsColor(for color: RgbColor) -> NSColor {
        NSColor(
            srgbRed: CGFloat(Double(color.r) / channelMax),
            green: CGFloat(Double(color.g) / channelMax),
            blue: CGFloat(Double(color.b) / channelMax),
            alpha: 1.0
        )
    }

    /// Converts any sampled `NSColor` into an 8-bit sRGB `RgbColor`, returning `nil` if conversion fails.
    public static func rgbColor(from color: NSColor) -> RgbColor? {
        guard let srgb = color.usingColorSpace(.sRGB) else { return nil }
        let r = UInt8(min(max((Double(srgb.redComponent) * channelMax).rounded(), 0.0), channelMax))
        let g = UInt8(min(max((Double(srgb.greenComponent) * channelMax).rounded(), 0.0), channelMax))
        let b = UInt8(min(max((Double(srgb.blueComponent) * channelMax).rounded(), 0.0), channelMax))
        return RgbColor(r: r, g: g, b: b)
    }

    /// Space Black Matte floating panel background (`#0B0B0B` at high opacity).
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the floating panel and swatch frames.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised surface fill behind buttons and controls.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Semantic badge tint colour for WCAG 2.1 conformance grades.
    public static func wcagBadgeColor(for level: WcagLevel) -> NSColor {
        switch level {
        case .aaa, .aa:
            FlashTokens.Color.Status.success.nsColor(dark: true)
        case .aaLarge:
            FlashTokens.Color.Status.warning.nsColor(dark: true)
        case .fail:
            FlashTokens.Color.Status.danger.nsColor(dark: true)
        }
    }

    /// Warm ivory primary text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Dark ink colour drawn on bright WCAG status pills.
    public static let badgeTextColor: NSColor = FlashTokens.Color.Accent.onFill.nsColor(dark: true)

    /// Typography roles for the Color Loupe & Contrast panel.
    @MainActor public static let titleFont: NSFont = .systemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let codeFont: NSFont = .monospacedSystemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let badgeFont: NSFont = .monospacedSystemFont(ofSize: 11, weight: .bold)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let previewSampleFont: NSFont = .systemFont(ofSize: 14, weight: .semibold)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
