import AppKit
import Foundation

/// Design tokens, RAM/frame safety caps, Space Black Matte HUD geometry, and export constants for
/// the Quick Animated GIF Screen Recorder HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum ScreenRecorderMetrics {
    /// Strict RAM and duration caps (`<= 300` frames, `<= 960 px` max width).
    public static let maxFrames = 300
    public static let maxGifWidthPx = 960
    public static let countdownSeconds = 3
    public static let oneSecondInterval: TimeInterval = 1.0
    public static let oneSecondDouble: Double = 1.0
    public static let secondsPerMinute = 60
    public static let bytesPerPixel = 4
    public static let bitsPerComponent = 8
    public static let maxCollisionAttempts = 999

    /// Preset region dimensions in points.
    public static let centerWideWidth: CGFloat = 960
    public static let centerWideHeight: CGFloat = 540
    public static let centerCompactWidth: CGFloat = 640
    public static let centerCompactHeight: CGFloat = 480
    public static let minWindowExtent: CGFloat = 1

    /// Collision-free GIF naming & System Settings deep link.
    public static let exportFilePrefix = "flash-recording-"
    public static let exportFileExtension = "gif"
    public static let screenRecordingSettingsURL = URL(
        string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
    )!

    /// Overlay panel dimensions in points.
    public static let panelWidth: CGFloat = 556
    public static let panelHeight: CGFloat = 464
    public static let panelCornerRadius: CGFloat = 16
    public static let panelPadding: CGFloat = 16
    public static let sectionGap: CGFloat = 12
    public static let itemGap: CGFloat = 8
    public static let smallGap: CGFloat = 4
    public static let halfDivisor: CGFloat = 2
    public static let screenMargin: CGFloat = 24
    public static let borderWidth = PanelMetrics.dividerWidth

    /// Header, pills, chips, buttons, and footer geometry in points.
    public static let headerHeight: CGFloat = 26
    public static let closeButtonSize: CGFloat = 22
    public static let statePillWidth: CGFloat = 112
    public static let pillHeight: CGFloat = 20
    public static let pillCornerRadius: CGFloat = 10
    public static let sectionLabelHeight: CGFloat = 16
    public static let optionRowHeight: CGFloat = 28
    public static let optionButtonCornerRadius: CGFloat = 7
    public static let primaryRowHeight: CGFloat = 34
    public static let primaryButtonCornerRadius: CGFloat = 8
    public static let actionRowHeight: CGFloat = 28
    public static let footerHeight: CGFloat = 20

    /// Key codes for HUD shortcuts.
    public static let escapeKeyCode: UInt16 = 53

    /// Opacity tokens.
    public static let panelBackgroundAlpha: CGFloat = 0.96
    public static let buttonAlpha: CGFloat = 0.10
    public static let selectedFillAlpha: CGFloat = 0.24
    public static let recordingFillAlpha: CGFloat = 0.28
    public static let warningFillAlpha: CGFloat = 0.22
    public static let savedFillAlpha: CGFloat = 0.22

    /// Fallback screen frame when no `NSScreen` is attached in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte HUD background.
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: panelBackgroundAlpha) ?? base
    }

    /// Hairline border around the overlay panel.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Neutral dark button background.
    @MainActor
    public static func buttonBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: buttonAlpha) ?? base
    }

    /// Champagne accent fill for active option chips and start CTA.
    public static var selectedBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: selectedFillAlpha) ?? base
    }

    /// Red fill for live `REC` badge and Stop Recording button.
    public static var recordingBackground: CGColor {
        let base = FlashTokens.Color.Status.danger.cgColor(dark: true)
        return base.copy(alpha: recordingFillAlpha) ?? base
    }

    /// Amber fill for Countdown and Permission Required states.
    public static var warningBackground: CGColor {
        let base = FlashTokens.Color.Status.warning.cgColor(dark: true)
        return base.copy(alpha: warningFillAlpha) ?? base
    }

    /// Emerald fill for Saved confirmation badge.
    public static var savedBackground: CGColor {
        let base = FlashTokens.Color.Status.success.cgColor(dark: true)
        return base.copy(alpha: savedFillAlpha) ?? base
    }

    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)
    public static let recordingTextColor: NSColor = FlashTokens.Color.Status.danger.nsColor(dark: true)
    public static let warningTextColor: NSColor = FlashTokens.Color.Status.warning.nsColor(dark: true)
    public static let savedTextColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)

    @MainActor public static let headerFont: NSFont = .systemFont(ofSize: 14, weight: .semibold)
    @MainActor public static let sectionFont: NSFont = .systemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let primaryButtonFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let optionFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let pillFont: NSFont = .monospacedDigitSystemFont(ofSize: 10, weight: .semibold)
    @MainActor public static let footerFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let closeSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
