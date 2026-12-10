import AppKit
import Foundation

/// Design tokens, mirror frame sizes, circular/rounded-rect radii, ring-light border metrics, and
/// Space Black Matte toolbar geometry for the Quick Camera Mirror Pre-Meeting HUD.
/// Kept inside `Design/` so `ui-values` stays clean.
public enum CameraMirrorMetrics {
    /// Mirror frame dimensions (`compact 240x240`, `medium 320x320`, `wide 400x260`).
    public static let compactSide: CGFloat = 240
    public static let mediumSide: CGFloat = 320
    public static let wideWidth: CGFloat = 400
    public static let wideHeight: CGFloat = 260

    /// Frame corner radius and ring-light border metrics in points.
    public static let roundedRectCornerRadius: CGFloat = 18
    public static let ringLightBorderWidth: CGFloat = 10
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let screenMargin: CGFloat = 20
    public static let halfDivisor: CGFloat = 2

    /// Compact floating toolbar pill geometry.
    public static let toolbarHeight: CGFloat = 32
    public static let toolbarPadX: CGFloat = 6
    public static let toolbarPadY: CGFloat = 4
    public static let toolbarMarginBottom: CGFloat = 12
    public static let toolbarCornerRadius: CGFloat = 10
    public static let buttonSize: CGFloat = 24
    public static let buttonGap: CGFloat = 6
    public static let buttonCornerRadius: CGFloat = 6
    public static let buttonCount: CGFloat = 5
    public static let buttonGapCount: CGFloat = 4

    /// Status placeholder layout when camera permission is missing or no camera is attached.
    public static let statusInset: CGFloat = 20
    public static let statusGap: CGFloat = 8
    public static let statusTitleHeight: CGFloat = 18
    public static let statusSubtitleHeight: CGFloat = 34
    public static let statusButtonWidth: CGFloat = 152
    public static let statusButtonHeight: CGFloat = 26

    /// Key code for `Esc` to dismiss the mirror and stop camera capture immediately.
    public static let escapeKeyCode: UInt16 = 53

    /// Opacity tokens.
    public static let backgroundAlpha: CGFloat = 0.96
    public static let toolbarAlpha: CGFloat = 0.86
    public static let surfaceFillAlpha: CGFloat = 0.12
    public static let selectedFillAlpha: CGFloat = 0.28
    public static let ringLightAlpha: CGFloat = 0.95

    /// Fallback screen frame when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// System Settings Camera privacy deep link.
    public static let cameraPrivacySettingsURL = URL(
        string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera"
    )!

    /// Space Black Matte background behind the preview layer.
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Subtle dark backdrop for the hover control pill.
    @MainActor
    public static func toolbarBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: toolbarAlpha) ?? base
    }

    /// Hairline border when ring light is off.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Bright warm ivory/champagne ring-light edge illuminating the face in dim rooms.
    public static var ringLightBorderColor: CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: ringLightAlpha) ?? base
    }

    /// Subtle button surface fill inside the toolbar.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Champagne tinted fill for active toolbar toggles.
    @MainActor
    public static func selectedBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: selectedFillAlpha) ?? base
    }

    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    @MainActor public static let titleFont: NSFont = .systemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let statusFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
