import AppKit
import Foundation

/// Design tokens, scroll/font/opacity bounds, and Space Black Matte top-center camera-aligned geometry
/// for Floating Webcam-Aligned Teleprompter HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum TeleprompterMetrics {
    /// Scroll speed bounds and step in points per second (`20...200 pt/s`, default `56 pt/s`).
    public static let minSpeedPtPerSec: CGFloat = 20
    public static let maxSpeedPtPerSec: CGFloat = 200
    public static let defaultSpeedPtPerSec: CGFloat = 56
    public static let speedStepPtPerSec: CGFloat = 12

    /// Script font size bounds and step in points (`14...32 pt`, default `20 pt`).
    public static let minFontSizePt: CGFloat = 14
    public static let maxFontSizePt: CGFloat = 32
    public static let defaultFontSizePt: CGFloat = 20
    public static let fontSizeStepPt: CGFloat = 2

    /// Panel opacity bounds and default (`0.65...0.98`, default `0.92`).
    public static let minOpacity: CGFloat = 0.65
    public static let maxOpacity: CGFloat = 0.98
    public static let defaultOpacity: CGFloat = 0.92

    /// Timing, reading estimate, and unit math constants.
    public static let msPerSecondDouble: Double = 1_000.0
    public static let secondsPerMinute = 60
    public static let secondsPerMinuteDouble: Double = 60.0
    public static let estimatedWordsPerMinute: Double = 140.0
    public static let tickIntervalSeconds: TimeInterval = 1.0 / 60.0
    public static let unitZero: Double = 0.0
    public static let unitFull: Double = 1.0

    /// Space Black Matte top-center webcam-aligned panel dimensions and spacing in points.
    public static let panelWidth: CGFloat = 560
    public static let minPanelWidth: CGFloat = 380
    public static let panelHeight: CGFloat = 224
    public static let topCameraMargin: CGFloat = 8
    public static let horizontalMargin: CGFloat = 24
    public static let panelCornerRadius: CGFloat = 16
    public static let padding: CGFloat = 12
    public static let controlBarHeight: CGFloat = 28
    public static let controlGap: CGFloat = 6
    public static let buttonHeight: CGFloat = 24
    public static let playButtonWidth: CGFloat = 54
    public static let smallButtonWidth: CGFloat = 30
    public static let resetButtonWidth: CGFloat = 46
    public static let pasteButtonWidth: CGFloat = 76
    public static let iconButtonWidth: CGFloat = 24
    public static let buttonCornerRadius: CGFloat = 7
    public static let focusLineOffsetFromTop: CGFloat = 44
    public static let focusBandHeight: CGFloat = 34
    public static let focusMarkerWidth: CGFloat = 4
    public static let focusMarkerCornerRadius: CGFloat = 2
    public static let textInsetX: CGFloat = 16
    public static let textInsetY: CGFloat = 32
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let focusBandAlpha: CGFloat = 0.07
    public static let focusLineAlpha: CGFloat = 0.65
    public static let halfDivisor: CGFloat = 2

    /// Fallback screen size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte floating teleprompter background at the requested clamped `opacity`.
    @MainActor
    public static func panelBackground(for view: NSView, opacity: CGFloat) -> CGColor {
        let clamped = min(max(opacity, minOpacity), maxOpacity)
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: clamped) ?? base
    }

    /// Hairline border around the floating teleprompter panel.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised button background inside the compact control bar.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Subtle translucent focus reading band near the top eye-line.
    public static var focusBandBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: focusBandAlpha) ?? base
    }

    /// Champagne eye-line marker colour.
    public static var focusMarkerColor: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: focusLineAlpha) ?? base
    }

    /// Warm ivory primary script text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary readout text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Subtle tertiary placeholder text colour.
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)

    /// Returns a readable script font clamped to `14...32 pt`.
    @MainActor
    public static func scriptFont(size: CGFloat) -> NSFont {
        let clamped = min(max(size, minFontSizePt), maxFontSizePt)
        return .systemFont(ofSize: clamped, weight: .medium)
    }

    /// Typography roles for the Teleprompter HUD control bar.
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let metaFont: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .medium)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
