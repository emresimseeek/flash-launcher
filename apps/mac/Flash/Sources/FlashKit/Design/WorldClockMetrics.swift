import AppKit
import Foundation

/// Design tokens, scrub bounds, working-hours thresholds, and Space Black Matte horizontal strip
/// geometry for Floating World Clock & Team Timezone Scrubber Strip HUD. Kept inside `Design/` so
/// `ui-values` stays clean.
public enum WorldClockMetrics {
    /// Maximum cities shown simultaneously in the horizontal strip.
    public static let maxCities = 6
    /// Meeting time scrubber bounds and increment in minutes (`-12h...+12h`, `15m` step).
    public static let minScrubMinutes = -720
    public static let maxScrubMinutes = 720
    public static let scrubStepMinutes = 15
    public static let scrubStepDouble: Double = 15.0
    /// Standard team working hours window (`09:00..<18:00` local time).
    public static let workStartHour = 9
    public static let workEndHour = 18
    /// Time conversion constants.
    public static let minutesPerHour = 60
    public static let secondsPerMinuteDouble: TimeInterval = 60.0
    public static let secondsPerHour = 3_600
    public static let noonHour = 12
    /// Low-overhead clock refresh interval in seconds ONLY while the strip is shown.
    public static let refreshIntervalSeconds: TimeInterval = 15.0

    /// Space Black Matte horizontal strip panel dimensions and spacing in points.
    public static let panelWidth: CGFloat = 620
    public static let minPanelWidth: CGFloat = 460
    public static let panelHeight: CGFloat = 158
    public static let panelCornerRadius: CGFloat = 16
    public static let cardCornerRadius: CGFloat = 10
    public static let buttonCornerRadius: CGFloat = 7
    public static let badgeCornerRadius: CGFloat = 9
    public static let screenMargin: CGFloat = 20
    public static let padding: CGFloat = 12
    public static let rowGap: CGFloat = 8
    public static let itemGap: CGFloat = 6
    public static let cardGap: CGFloat = 8
    public static let cardPadX: CGFloat = 10
    public static let cardPadY: CGFloat = 8
    public static let cardInnerGap: CGFloat = 4
    public static let cardTopRowHeight: CGFloat = 14
    public static let cardTimeRowHeight: CGFloat = 24
    public static let cardBottomRowHeight: CGFloat = 14
    public static let headerHeight: CGFloat = 22
    public static let cardsHeight: CGFloat = 74
    public static let controlsHeight: CGFloat = 26
    public static let buttonHeight: CGFloat = 24
    public static let dotSize: CGFloat = 7
    public static let dotRadius: CGFloat = 3.5
    public static let overlapBadgeWidth: CGFloat = 92
    public static let overlapBadgeHeight: CGFloat = 18
    public static let nowButtonWidth: CGFloat = 40
    public static let formatButtonWidth: CGFloat = 36
    public static let presetButtonWidth: CGFloat = 104
    public static let copyButtonWidth: CGFloat = 78
    public static let iconButtonWidth: CGFloat = 22
    public static let scrubLabelWidth: CGFloat = 56
    public static let minSliderWidth: CGFloat = 100
    public static let sliderTickCount = 9
    public static let controlGapCount: CGFloat = 5
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.96
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let cardFillAlpha: CGFloat = 0.05
    public static let overlapFillAlpha: CGFloat = 0.16
    public static let halfDivisor: CGFloat = 2

    /// Fallback screen size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte floating strip background (`#0B0B0B` at high opacity).
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the strip and city cards.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle card fill behind each timezone tile.
    @MainActor
    public static func cardBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: cardFillAlpha) ?? base
    }

    /// Subtle raised surface fill behind bottom bar buttons.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Green translucent pill background for the "All Working" team overlap badge.
    public static var overlapBadgeBackground: CGColor {
        let base = FlashTokens.Color.Status.success.cgColor(dark: true)
        return base.copy(alpha: overlapFillAlpha) ?? base
    }

    /// Working-hours (`09:00..<18:00`) green indicator dot colour.
    public static var workingDotColor: CGColor {
        FlashTokens.Color.Status.success.cgColor(dark: true)
    }

    /// Off-hours amber indicator dot colour.
    public static var offHoursDotColor: CGColor {
        FlashTokens.Color.Status.warning.cgColor(dark: true)
    }

    /// Semantic green text colour for the overlap badge.
    public static let overlapTextColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)

    /// Warm ivory primary text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Subtle tertiary text colour.
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)

    /// Champagne accent text colour for day-delta badges (`+1d`/`-1d`).
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    /// Typography roles for the World Clock Strip HUD.
    @MainActor public static let titleFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let cityCodeFont: NSFont = .systemFont(ofSize: 11, weight: .bold)
    @MainActor public static let timeFont: NSFont = .monospacedDigitSystemFont(ofSize: 18, weight: .bold)
    @MainActor public static let metaFont: NSFont = .monospacedDigitSystemFont(ofSize: 10, weight: .medium)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let badgeFont: NSFont = .systemFont(ofSize: 10, weight: .bold)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 10, weight: .semibold)
}
