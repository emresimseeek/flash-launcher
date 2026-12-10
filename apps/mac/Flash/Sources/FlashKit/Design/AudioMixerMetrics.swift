import AppKit
import Foundation

/// Design tokens, Space Black Matte geometry, slider/pill metrics, and keyboard constants for the
/// Audio Device Mixer HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum AudioMixerMetrics {
    /// Volume bounds and step increments.
    public static let volumeMinPercent = 0
    public static let volumeMaxPercent = 100
    public static let volumeStepPercent = 5
    public static let volumeFineStepPercent = 1
    public static let volumePercentDivisor: Float32 = 100.0
    public static let volumeScalarMin: Float32 = 0.0
    public static let volumeScalarMax: Float32 = 1.0
    public static let sliderMinValue: Double = 0.0
    public static let sliderMaxValue: Double = 100.0

    /// Panel geometry in points.
    public static let panelWidth: CGFloat = 568
    public static let panelHeight: CGFloat = 476
    public static let panelCornerRadius: CGFloat = 16
    public static let panelPadding: CGFloat = 16
    public static let sectionGap: CGFloat = 12
    public static let itemGap: CGFloat = 8
    public static let smallGap: CGFloat = 4
    public static let halfDivisor: CGFloat = 2
    public static let screenMargin: CGFloat = 24
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let selectedBorderWidth: CGFloat = 1.5

    /// Header, segmented tabs, presets, and footer metrics in points.
    public static let headerHeight: CGFloat = 26
    public static let closeButtonSize: CGFloat = 22
    public static let tabBarHeight: CGFloat = 32
    public static let tabCornerRadius: CGFloat = 9
    public static let tabInset: CGFloat = 3
    public static let presetBarHeight: CGFloat = 26
    public static let presetButtonWidth: CGFloat = 52
    public static let presetLabelWidth: CGFloat = 94
    public static let footerHeight: CGFloat = 20

    /// Device row metrics in points.
    public static let rowHeight: CGFloat = 78
    public static let rowGap: CGFloat = 8
    public static let rowCornerRadius: CGFloat = 11
    public static let rowPadX: CGFloat = 12
    public static let rowPadY: CGFloat = 10
    public static let iconSize: CGFloat = 22
    public static let titleHeight: CGFloat = 18
    public static let pillHeight: CGFloat = 18
    public static let pillCornerRadius: CGFloat = 9
    public static let transportPillWidth: CGFloat = 72
    public static let defaultPillWidth: CGFloat = 56
    public static let readOnlyPillWidth: CGFloat = 78
    public static let muteButtonWidth: CGFloat = 60
    public static let useButtonWidth: CGFloat = 50
    public static let actionButtonHeight: CGFloat = 24
    public static let actionButtonCornerRadius: CGFloat = 6
    public static let sliderHeight: CGFloat = 20
    public static let volumeLabelWidth: CGFloat = 40

    /// Key codes for HUD navigation and volume control.
    public static let escapeKeyCode: UInt16 = 53
    public static let returnKeyCode: UInt16 = 36
    public static let enterKeyCode: UInt16 = 76
    public static let tabKeyCode: UInt16 = 48
    public static let leftArrowKeyCode: UInt16 = 123
    public static let rightArrowKeyCode: UInt16 = 124
    public static let downArrowKeyCode: UInt16 = 125
    public static let upArrowKeyCode: UInt16 = 126
    public static let muteKeyCode: UInt16 = 46

    /// Opacity tokens.
    public static let panelBackgroundAlpha: CGFloat = 0.96
    public static let tabBarBackgroundAlpha: CGFloat = 0.08
    public static let tabSelectedBackgroundAlpha: CGFloat = 0.22
    public static let rowSurfaceAlpha: CGFloat = 0.06
    public static let rowSelectedFillAlpha: CGFloat = 0.14
    public static let buttonSurfaceAlpha: CGFloat = 0.10
    public static let transportPillAlpha: CGFloat = 0.18
    public static let defaultPillAlpha: CGFloat = 0.24
    public static let readOnlyPillAlpha: CGFloat = 0.22
    public static let mutedFillAlpha: CGFloat = 0.24

    /// Fallback screen size when no `NSScreen` is attached in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte background for the centered overlay panel.
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: panelBackgroundAlpha) ?? base
    }

    /// Subtle hairline border around the overlay panel.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Segmented tab bar track background.
    @MainActor
    public static func tabBarBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: tabBarBackgroundAlpha) ?? base
    }

    /// Selected tab champagne fill.
    @MainActor
    public static func tabSelectedBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: tabSelectedBackgroundAlpha) ?? base
    }

    /// Device row fill (subtle matte surface when idle, champagne wash when selected).
    @MainActor
    public static func rowBackground(selected: Bool, for view: NSView) -> CGColor {
        if selected {
            let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
            return base.copy(alpha: rowSelectedFillAlpha) ?? base
        }
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: rowSurfaceAlpha) ?? base
    }

    /// Device row border (champagne rim when selected).
    @MainActor
    public static func rowBorder(selected: Bool, for view: NSView) -> CGColor {
        if selected {
            return FlashTokens.Color.Accent.fill.cgColor(dark: true)
        }
        return FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle button fill.
    @MainActor
    public static func buttonBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: buttonSurfaceAlpha) ?? base
    }

    /// Transport pill background (cool blue accent).
    public static var transportPillBackground: CGColor {
        let base = FlashTokens.Color.AccentPalette.Blue.fill.cgColor(dark: true)
        return base.copy(alpha: transportPillAlpha) ?? base
    }

    /// Default-device champagne badge fill.
    public static var defaultPillBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: defaultPillAlpha) ?? base
    }

    /// Hardware-locked read-only volume badge fill (amber).
    public static var readOnlyPillBackground: CGColor {
        let base = FlashTokens.Color.Status.warning.cgColor(dark: true)
        return base.copy(alpha: readOnlyPillAlpha) ?? base
    }

    /// Muted state danger fill.
    public static var mutedBackground: CGColor {
        let base = FlashTokens.Color.Status.danger.cgColor(dark: true)
        return base.copy(alpha: mutedFillAlpha) ?? base
    }

    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)
    public static let transportTextColor: NSColor = FlashTokens.Color.AccentPalette.Blue.text.nsColor(dark: true)
    public static let warningTextColor: NSColor = FlashTokens.Color.Status.warning.nsColor(dark: true)
    public static let dangerTextColor: NSColor = FlashTokens.Color.Status.danger.nsColor(dark: true)

    @MainActor public static let headerFont: NSFont = .systemFont(ofSize: 14, weight: .semibold)
    @MainActor public static let tabFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let rowTitleFont: NSFont = .systemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let volumeFont: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let buttonFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let pillFont: NSFont = .systemFont(ofSize: 10, weight: .semibold)
    @MainActor public static let footerFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let emptyStateFont: NSFont = .systemFont(ofSize: 13, weight: .medium)
    @MainActor public static let iconSymbolConfig = NSImage.SymbolConfiguration(pointSize: 15, weight: .medium)
    @MainActor public static let closeSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
