import AppKit
import Foundation

/// Design tokens, battery thresholds, Space Black Matte card geometry, and typography roles for
/// the Bluetooth Audio Quick-Connect & Battery HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum BluetoothHudMetrics {
    /// Battery bounds, low-battery threshold (`<= 20%`), and device list cap.
    public static let minBatteryPercent = 0
    public static let maxBatteryPercent = 100
    public static let lowBatteryThreshold = 20
    public static let maxDevices = 64

    /// Bluetooth Class of Device (CoD) major/minor constants matching `BluetoothAssignedNumbers.h`.
    public static let codMajorAudio: UInt32 = 0x04
    public static let codMajorPeripheral: UInt32 = 0x05
    public static let codMinorAudioLoudspeaker: UInt32 = 0x05
    public static let codMinorAudioPortable: UInt32 = 0x07
    public static let codMinorAudioHiFi: UInt32 = 0x0A
    public static let codMinorPeripheralKeyboardMask: UInt32 = 0x10
    public static let codMinorPeripheralPointingMask: UInt32 = 0x20

    /// Space Black Matte floating card dimensions and spacing in points.
    public static let panelWidth: CGFloat = 380
    public static let panelHeight: CGFloat = 352
    public static let panelCornerRadius: CGFloat = 14
    public static let rowCornerRadius: CGFloat = 9
    public static let buttonCornerRadius: CGFloat = 7
    public static let badgeCornerRadius: CGFloat = 8
    public static let screenMargin: CGFloat = 20
    public static let padding: CGFloat = 12
    public static let rowGap: CGFloat = 8
    public static let itemGap: CGFloat = 6
    public static let headerHeight: CGFloat = 22
    public static let filterHeight: CGFloat = 24
    public static let rowHeight: CGFloat = 46
    public static let rowPadX: CGFloat = 10
    public static let rowPadY: CGFloat = 7
    public static let rowTitleHeight: CGFloat = 16
    public static let rowMetaHeight: CGFloat = 14
    public static let iconSize: CGFloat = 20
    public static let batteryBadgeWidth: CGFloat = 64
    public static let batteryBadgeHeight: CGFloat = 20
    public static let actionButtonWidth: CGFloat = 80
    public static let buttonHeight: CGFloat = 24
    public static let iconButtonWidth: CGFloat = 22
    public static let emptyLabelHeight: CGFloat = 22
    public static let threeColumnCount: CGFloat = 3
    public static let twoGapCount: CGFloat = 2
    public static let halfDivisor: CGFloat = 2
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.96
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let selectedFillAlpha: CGFloat = 0.20
    public static let rowFillAlpha: CGFloat = 0.05
    public static let connectedFillAlpha: CGFloat = 0.16
    public static let lowBatteryFillAlpha: CGFloat = 0.18

    /// Fallback screen size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte panel background.
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the panel and device rows.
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

    /// Champagne tinted fill for active filter tab.
    @MainActor
    public static func selectedBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: selectedFillAlpha) ?? base
    }

    /// Subtle card fill behind each device row.
    @MainActor
    public static func rowBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: rowFillAlpha) ?? base
    }

    /// Connected green translucent badge background.
    public static var connectedBadgeBackground: CGColor {
        let base = FlashTokens.Color.Status.success.cgColor(dark: true)
        return base.copy(alpha: connectedFillAlpha) ?? base
    }

    /// Low-battery (`<= 20%`) amber translucent badge background.
    public static var lowBatteryBadgeBackground: CGColor {
        let base = FlashTokens.Color.Status.warning.cgColor(dark: true)
        return base.copy(alpha: lowBatteryFillAlpha) ?? base
    }

    /// Connected semantic green text/tint colour.
    public static let connectedColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)

    /// Low-battery (`<= 20%`) amber text/tint colour.
    public static let lowBatteryColor: NSColor = FlashTokens.Color.Status.warning.nsColor(dark: true)

    /// Warm ivory primary text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Subtle tertiary text colour.
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)

    /// Champagne accent text colour.
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    /// Typography roles for the Bluetooth Audio Quick-Connect & Battery HUD.
    @MainActor public static let titleFont: NSFont = .monospacedDigitSystemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let deviceNameFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let metaFont: NSFont = .monospacedDigitSystemFont(ofSize: 10, weight: .medium)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let selectedControlFont: NSFont = .systemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let badgeFont: NSFont = .monospacedDigitSystemFont(ofSize: 10, weight: .bold)
    @MainActor public static let rowSymbolConfig = NSImage.SymbolConfiguration(pointSize: 14, weight: .medium)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 10, weight: .semibold)
}
