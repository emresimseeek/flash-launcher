import AppKit
import Foundation

/// Design tokens, trim thresholds, Space Black Matte card geometry, and typography roles for
/// the Fast Video Compressor, Trimmer & Audio Extractor HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum VideoToolsMetrics {
    /// Trim, export, and formatting bounds.
    public static let minTrimSpanSeconds: Double = 0.5
    public static let defaultTrimEndSeconds: Double = 30.0
    public static let cmTimeScale: Int32 = 600
    public static let maxCollisionAttempts = 999
    public static let progressUpdateIntervalSeconds: Double = 0.2
    public static let bytesPerKilobyte: Double = 1_024.0
    public static let bytesPerMegabyte: Double = 1_048_576.0
    public static let percentScale: Double = 100.0
    public static let decimalRoundScale: Double = 10.0
    public static let secondsPerMinute = 60

    /// Space Black Matte floating card dimensions and spacing in points.
    public static let panelWidth: CGFloat = 396
    public static let panelHeight: CGFloat = 328
    public static let panelCornerRadius: CGFloat = 14
    public static let buttonCornerRadius: CGFloat = 7
    public static let inputCornerRadius: CGFloat = 7
    public static let progressCornerRadius: CGFloat = 3
    public static let badgeCornerRadius: CGFloat = 8
    public static let screenMargin: CGFloat = 20
    public static let padding: CGFloat = 12
    public static let rowGap: CGFloat = 9
    public static let itemGap: CGFloat = 6
    public static let headerHeight: CGFloat = 22
    public static let statusHeight: CGFloat = 18
    public static let buttonHeight: CGFloat = 26
    public static let inputHeight: CGFloat = 26
    public static let progressHeight: CGFloat = 6
    public static let iconButtonWidth: CGFloat = 22
    public static let trimLabelWidth: CGFloat = 44
    public static let twoColumnCount: CGFloat = 2
    public static let threeColumnCount: CGFloat = 3
    public static let twoGapCount: CGFloat = 2
    public static let halfDivisor: CGFloat = 2
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.96
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let selectedFillAlpha: CGFloat = 0.20
    public static let progressTrackAlpha: CGFloat = 0.14

    /// Fallback screen size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte floating panel background.
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the card and inputs.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised button and field surface fill.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Champagne tinted fill for active mode and preset buttons.
    @MainActor
    public static func selectedBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: selectedFillAlpha) ?? base
    }

    /// Progress bar background track colour.
    public static var progressTrackColor: CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: progressTrackAlpha) ?? base
    }

    /// Champagne accent fill while exporting.
    public static var progressFillColor: CGColor {
        FlashTokens.Color.Accent.fill.cgColor(dark: true)
    }

    /// Emerald green fill once export finishes cleanly.
    public static var completedFillColor: CGColor {
        FlashTokens.Color.Status.success.cgColor(dark: true)
    }

    /// Warm ivory primary text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Subtle tertiary text colour.
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)

    /// Champagne accent text colour.
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    /// Semantic green completion status text colour.
    public static let successTextColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)

    /// Semantic danger status text colour.
    public static let errorTextColor: NSColor = FlashTokens.Color.Status.danger.nsColor(dark: true)

    /// Typography roles for the Video Tools HUD.
    @MainActor public static let titleFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let metaFont: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .medium)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let selectedControlFont: NSFont = .systemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 10, weight: .semibold)
}
