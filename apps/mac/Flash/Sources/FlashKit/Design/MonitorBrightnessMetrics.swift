import AppKit
import Foundation

/// Design tokens, Space Black Matte HUD geometry, blackout-safe brightness bounds, and persistence
/// constants for the External & Per-Display Monitor Brightness HUD. Kept inside `Design/` so
/// `ui-values` stays clean.
public enum MonitorBrightnessMetrics {
    /// Strict blackout-safe brightness bounds (`25%..100%`, max dimmer alpha `<= 0.75`).
    public static let minBrightnessPercent = 25
    public static let maxBrightnessPercent = 100
    public static let stepPercent = 5
    public static let fineStepPercent = 1
    public static let percentDivisor: CGFloat = 100.0
    public static let floatPercentDivisor: Float = 100.0
    public static let minHardwareScalar: Float = 0.25
    public static let maxHardwareScalar: Float = 1.0
    public static let maxDimmerAlpha: CGFloat = 0.75
    public static let sliderMinValue: Double = 25.0
    public static let sliderMaxValue: Double = 100.0

    /// Atomic persistence filenames.
    public static let configFileName = "monitor-brightness.json"
    public static let corruptSuffix = ".corrupt"

    /// Overlay panel dimensions in points.
    public static let panelWidth: CGFloat = 568
    public static let panelHeight: CGFloat = 456
    public static let panelCornerRadius: CGFloat = 16
    public static let panelPadding: CGFloat = 16
    public static let sectionGap: CGFloat = 12
    public static let itemGap: CGFloat = 8
    public static let smallGap: CGFloat = 4
    public static let halfDivisor: CGFloat = 2
    public static let screenMargin: CGFloat = 24
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let selectedBorderWidth: CGFloat = 1.5

    /// Header, toolbar, presets, row, and footer geometry in points.
    public static let headerHeight: CGFloat = 26
    public static let closeButtonSize: CGFloat = 22
    public static let syncButtonWidth: CGFloat = 106
    public static let resetButtonWidth: CGFloat = 86
    public static let presetBarHeight: CGFloat = 28
    public static let presetButtonWidth: CGFloat = 124
    public static let actionButtonHeight: CGFloat = 24
    public static let actionButtonCornerRadius: CGFloat = 6
    public static let footerHeight: CGFloat = 20

    /// Per-display row geometry in points.
    public static let rowHeight: CGFloat = 78
    public static let rowGap: CGFloat = 8
    public static let rowCornerRadius: CGFloat = 11
    public static let rowPadX: CGFloat = 12
    public static let rowPadY: CGFloat = 10
    public static let iconSize: CGFloat = 22
    public static let titleHeight: CGFloat = 18
    public static let subtitleHeight: CGFloat = 15
    public static let pillHeight: CGFloat = 18
    public static let pillCornerRadius: CGFloat = 9
    public static let kindPillWidth: CGFloat = 64
    public static let modePillWidth: CGFloat = 72
    public static let mainPillWidth: CGFloat = 48
    public static let sliderHeight: CGFloat = 20
    public static let percentLabelWidth: CGFloat = 42

    /// Key codes for HUD shortcuts.
    public static let escapeKeyCode: UInt16 = 53
    public static let leftArrowKeyCode: UInt16 = 123
    public static let rightArrowKeyCode: UInt16 = 124
    public static let downArrowKeyCode: UInt16 = 125
    public static let upArrowKeyCode: UInt16 = 126
    public static let syncKeyCode: UInt16 = 1
    public static let resetKeyCode: UInt16 = 15

    /// Opacity tokens.
    public static let panelBackgroundAlpha: CGFloat = 0.96
    public static let rowSurfaceAlpha: CGFloat = 0.06
    public static let rowSelectedFillAlpha: CGFloat = 0.14
    public static let buttonSurfaceAlpha: CGFloat = 0.10
    public static let syncActiveFillAlpha: CGFloat = 0.24
    public static let hardwarePillAlpha: CGFloat = 0.22
    public static let dimmerPillAlpha: CGFloat = 0.22
    public static let mainPillAlpha: CGFloat = 0.20

    /// Fallback screen frame when no `NSScreen` is attached in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte click-through dimmer tint (strictly capped at `maxDimmerAlpha`).
    @MainActor
    public static func dimmerColor(alpha: CGFloat) -> NSColor {
        let clamped = min(max(alpha, 0), maxDimmerAlpha)
        let base = FlashTokens.Color.Bg.window.nsColor(dark: true)
        return base.withAlphaComponent(clamped)
    }

    /// Space Black Matte HUD background.
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: panelBackgroundAlpha) ?? base
    }

    /// Hairline panel border.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Per-display row fill.
    @MainActor
    public static func rowBackground(selected: Bool, for view: NSView) -> CGColor {
        if selected {
            let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
            return base.copy(alpha: rowSelectedFillAlpha) ?? base
        }
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: rowSurfaceAlpha) ?? base
    }

    /// Per-display row border.
    @MainActor
    public static func rowBorder(selected: Bool, for view: NSView) -> CGColor {
        if selected {
            return FlashTokens.Color.Accent.fill.cgColor(dark: true)
        }
        return FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle dark button fill.
    @MainActor
    public static func buttonBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: buttonSurfaceAlpha) ?? base
    }

    /// Champagne accent fill when Sync All is active.
    public static var syncActiveBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: syncActiveFillAlpha) ?? base
    }

    /// Hardware IOKit mode pill fill (emerald).
    public static var hardwarePillBackground: CGColor {
        let base = FlashTokens.Color.Status.success.cgColor(dark: true)
        return base.copy(alpha: hardwarePillAlpha) ?? base
    }

    /// Software dimmer mode pill fill (cool blue).
    public static var dimmerPillBackground: CGColor {
        let base = FlashTokens.Color.AccentPalette.Blue.fill.cgColor(dark: true)
        return base.copy(alpha: dimmerPillAlpha) ?? base
    }

    /// Primary display badge fill (champagne).
    public static var mainPillBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: mainPillAlpha) ?? base
    }

    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)
    public static let hardwareTextColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)
    public static let dimmerTextColor: NSColor = FlashTokens.Color.AccentPalette.Blue.text.nsColor(dark: true)

    @MainActor public static let headerFont: NSFont = .systemFont(ofSize: 14, weight: .semibold)
    @MainActor public static let rowTitleFont: NSFont = .systemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let subtitleFont: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
    @MainActor public static let percentFont: NSFont = .monospacedDigitSystemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let buttonFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let pillFont: NSFont = .systemFont(ofSize: 10, weight: .semibold)
    @MainActor public static let footerFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let emptyStateFont: NSFont = .systemFont(ofSize: 13, weight: .medium)
    @MainActor public static let iconSymbolConfig = NSImage.SymbolConfiguration(pointSize: 15, weight: .medium)
    @MainActor public static let closeSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
