import AppKit
import Foundation

/// Design tokens, health thresholds, charge-target constants, IOKit unit scaling, and Space Black
/// Matte card geometry for the Battery Health, Cycle Count & Charge-Target Alert HUD.
/// Kept inside `Design/` so `ui-values` stays clean.
public enum BatteryHealthMetrics {
    /// Percentage bounds, health thresholds, charge-target hysteresis, and low-frequency poll interval.
    public static let minPercent = 0
    public static let maxPercent = 100
    public static let normalHealthThreshold = 80
    public static let fairHealthThreshold = 60
    public static let targetHysteresisDrop = 3
    public static let refreshIntervalSeconds: TimeInterval = 60.0
    public static let minutesPerHour = 60
    public static let maxReasonableMinutes = 1_440
    public static let storeFileName = "battery-health.json"
    public static let corruptSuffix = ".corrupt"

    /// Read-only IOKit `AppleSmartBattery` unit conversion constants.
    public static let deciKelvinScale: Double = 100.0
    public static let kelvinToCelsiusOffset: Double = 273.15
    public static let microWattsPerWatt: Double = 1_000_000.0
    public static let percentScale: Double = 100.0
    public static let decimalRoundScale: Double = 10.0

    /// Space Black Matte floating card dimensions and spacing in points.
    public static let panelWidth: CGFloat = 392
    public static let panelHeight: CGFloat = 348
    public static let panelCornerRadius: CGFloat = 14
    public static let cardCornerRadius: CGFloat = 9
    public static let buttonCornerRadius: CGFloat = 7
    public static let progressCornerRadius: CGFloat = 4
    public static let bannerCornerRadius: CGFloat = 8
    public static let screenMargin: CGFloat = 20
    public static let padding: CGFloat = 12
    public static let rowGap: CGFloat = 9
    public static let itemGap: CGFloat = 6
    public static let headerHeight: CGFloat = 22
    public static let heroHeight: CGFloat = 38
    public static let progressHeight: CGFloat = 8
    public static let gridCardHeight: CGFloat = 50
    public static let cardPadX: CGFloat = 9
    public static let cardPadY: CGFloat = 7
    public static let cardTitleHeight: CGFloat = 14
    public static let cardValueHeight: CGFloat = 18
    public static let bannerHeight: CGFloat = 28
    public static let sectionLabelHeight: CGFloat = 16
    public static let buttonHeight: CGFloat = 24
    public static let iconButtonWidth: CGFloat = 22
    public static let twoColumnCount: CGFloat = 2
    public static let threeColumnCount: CGFloat = 3
    public static let fiveColumnCount: CGFloat = 5
    public static let twoGapCount: CGFloat = 2
    public static let fourGapCount: CGFloat = 4
    public static let halfDivisor: CGFloat = 2
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.96
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let cardFillAlpha: CGFloat = 0.05
    public static let selectedFillAlpha: CGFloat = 0.20
    public static let progressTrackAlpha: CGFloat = 0.14
    public static let alertFillAlpha: CGFloat = 0.18

    /// Fallback screen size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte floating panel background.
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the panel and metric cards.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised surface fill behind buttons.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Subtle card fill behind each health metric tile.
    @MainActor
    public static func cardBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: cardFillAlpha) ?? base
    }

    /// Champagne tinted fill for active target button.
    @MainActor
    public static func selectedBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: selectedFillAlpha) ?? base
    }

    /// Progress track background colour.
    public static var progressTrackColor: CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: progressTrackAlpha) ?? base
    }

    /// Amber translucent banner background when the charge target is reached.
    public static var alertBannerBackground: CGColor {
        let base = FlashTokens.Color.Status.warning.cgColor(dark: true)
        return base.copy(alpha: alertFillAlpha) ?? base
    }

    /// Semantic health colours: green `>= 80%`, amber `60..79%`, red `< 60%`.
    public static var normalHealthCGColor: CGColor { FlashTokens.Color.Status.success.cgColor(dark: true) }
    public static var fairHealthCGColor: CGColor { FlashTokens.Color.Status.warning.cgColor(dark: true) }
    public static var serviceHealthCGColor: CGColor { FlashTokens.Color.Status.danger.cgColor(dark: true) }
    public static var accentCGColor: CGColor { FlashTokens.Color.Accent.fill.cgColor(dark: true) }

    public static let normalHealthColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)
    public static let fairHealthColor: NSColor = FlashTokens.Color.Status.warning.nsColor(dark: true)
    public static let serviceHealthColor: NSColor = FlashTokens.Color.Status.danger.nsColor(dark: true)
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    /// Typography roles for the Battery Health HUD.
    @MainActor public static let titleFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let heroPercentFont: NSFont = .monospacedDigitSystemFont(ofSize: 26, weight: .bold)
    @MainActor public static let metricValueFont: NSFont = .monospacedDigitSystemFont(ofSize: 13, weight: .bold)
    @MainActor public static let metaFont: NSFont = .monospacedDigitSystemFont(ofSize: 10, weight: .medium)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let selectedControlFont: NSFont = .systemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 10, weight: .semibold)
}
