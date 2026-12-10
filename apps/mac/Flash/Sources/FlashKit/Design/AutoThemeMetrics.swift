import AppKit
import Foundation

/// Design tokens, schedule defaults, Space Black Matte card dimensions, day/night badge colours,
/// and typography roles for the Auto Day/Night Theme & Wallpaper Switcher HUD.
/// Kept inside `Design/` so `ui-values` stays clean.
public enum AutoThemeMetrics {
    /// Time and schedule constants.
    public static let minutesPerDay = 1_440
    public static let minutesPerHour = 60
    public static let secondsPerMinute: TimeInterval = 60.0
    public static let defaultLightStartMinute = 420
    public static let defaultDarkStartMinute = 1_140
    public static let maxScheduleCheckIntervalSeconds: TimeInterval = 60.0
    public static let minScheduleCheckIntervalSeconds: TimeInterval = 1.0
    public static let storeFileName = "auto-theme.json"

    /// Pure mathematical NOAA solar position constants (kept in `Design/` for `ui-values`).
    public static let solarZenithDegrees = 90.833
    public static let solarHalfCircleDegrees = 180.0
    public static let solarDaysInYear = 365.0
    public static let solarNoonMinutes = 720.0
    public static let solarMinutesPerDegree = 4.0
    public static let solarTwo = 2.0
    public static let solarThree = 3.0
    public static let solarUnitBound = 1.0
    public static let solarEqScale = 229.18
    public static let solarEqC0 = 0.000075
    public static let solarEqC1 = 0.001868
    public static let solarEqC2 = 0.032077
    public static let solarEqC3 = 0.014615
    public static let solarEqC4 = 0.040849
    public static let solarDeclC0 = 0.006918
    public static let solarDeclC1 = 0.399912
    public static let solarDeclC2 = 0.070257
    public static let solarDeclC3 = 0.006758
    public static let solarDeclC4 = 0.000907
    public static let solarDeclC5 = 0.002697
    public static let solarDeclC6 = 0.00148

    /// Space Black Matte panel dimensions and spacing in points.
    public static let panelWidth: CGFloat = 372
    public static let panelHeight: CGFloat = 304
    public static let panelCornerRadius: CGFloat = 14
    public static let buttonCornerRadius: CGFloat = 7
    public static let badgeCornerRadius: CGFloat = 9
    public static let timelineCornerRadius: CGFloat = 4
    public static let screenMargin: CGFloat = 20
    public static let padding: CGFloat = 12
    public static let rowGap: CGFloat = 9
    public static let itemGap: CGFloat = 6
    public static let headerHeight: CGFloat = 22
    public static let statusRowHeight: CGFloat = 22
    public static let timelineHeight: CGFloat = 10
    public static let buttonHeight: CGFloat = 24
    public static let iconButtonWidth: CGFloat = 22
    public static let badgeWidth: CGFloat = 76
    public static let badgeHeight: CGFloat = 20
    public static let clearButtonWidth: CGFloat = 44
    public static let twoColumnCount: CGFloat = 2
    public static let threeColumnCount: CGFloat = 3
    public static let twoGapCount: CGFloat = 2
    public static let halfDivisor: CGFloat = 2
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.96
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let selectedFillAlpha: CGFloat = 0.20
    public static let dayFillAlpha: CGFloat = 0.24
    public static let nightFillAlpha: CGFloat = 0.22

    /// Fallback screen size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte panel background.
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline panel border.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised button surface fill.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Champagne tinted fill for selected mode buttons.
    @MainActor
    public static func selectedBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: selectedFillAlpha) ?? base
    }

    /// Daytime champagne/amber pill and timeline segment fill.
    public static var dayBadgeBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: dayFillAlpha) ?? base
    }

    /// Nighttime cool indigo pill and timeline track fill.
    public static var nightBadgeBackground: CGColor {
        let base = FlashTokens.Color.AccentPalette.Blue.fill.cgColor(dark: true)
        return base.copy(alpha: nightFillAlpha) ?? base
    }

    /// Daytime accent text colour.
    public static let dayTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    /// Nighttime cool text colour.
    public static let nightTextColor: NSColor = FlashTokens.Color.AccentPalette.Blue.text.nsColor(dark: true)

    /// Warm ivory primary text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Subtle tertiary text colour.
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)

    /// Typography roles for the Auto Theme & Wallpaper Switcher HUD.
    @MainActor public static let titleFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let timeFont: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .medium)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let selectedControlFont: NSFont = .systemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let badgeFont: NSFont = .systemFont(ofSize: 10, weight: .bold)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 10, weight: .semibold)
}
