import AppKit
import Foundation

/// Design tokens, capacity caps, Space Black Matte HUD geometry, and export constants for
/// the Local Voice Note & Offline On-Device Dictation HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum VoiceNoteMetrics {
    /// Strict local storage and transcript caps.
    public static let maxNotes = 50
    public static let maxNoteChars = 8_000
    public static let maxCollisionAttempts = 999
    public static let audioTapBufferFrames: UInt32 = 1024
    public static let audioInputBus = 0

    /// File naming and System Settings privacy deep links.
    public static let storeFileName = "voice-notes.json"
    public static let corruptFileSuffix = ".corrupt"
    public static let exportFilePrefix = "flash-voice-note-"
    public static let exportFileExtension = "md"
    public static let microphoneSettingsURL = URL(
        string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
    )!
    public static let speechRecognitionSettingsURL = URL(
        string: "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition"
    )!

    /// Overlay panel dimensions in points.
    public static let panelWidth: CGFloat = 580
    public static let panelHeight: CGFloat = 524
    public static let panelCornerRadius: CGFloat = 16
    public static let panelPadding: CGFloat = 16
    public static let sectionGap: CGFloat = 10
    public static let itemGap: CGFloat = 8
    public static let smallGap: CGFloat = 4
    public static let halfDivisor: CGFloat = 2
    public static let borderWidth = PanelMetrics.dividerWidth

    /// Header, toolbar, transcript, saved-notes list, and footer geometry in points.
    public static let headerHeight: CGFloat = 26
    public static let closeButtonSize: CGFloat = 22
    public static let statePillWidth: CGFloat = 112
    public static let pillHeight: CGFloat = 20
    public static let pillCornerRadius: CGFloat = 10
    public static let primaryRowHeight: CGFloat = 32
    public static let secondaryRowHeight: CGFloat = 26
    public static let buttonCornerRadius: CGFloat = 7
    public static let primaryButtonCornerRadius: CGFloat = 8
    public static let transcriptHeight: CGFloat = 136
    public static let transcriptInset: CGFloat = 8
    public static let transcriptCornerRadius: CGFloat = 10
    public static let sectionHeaderHeight: CGFloat = 20
    public static let clearAllButtonWidth: CGFloat = 76
    public static let noteRowHeight: CGFloat = 46
    public static let noteRowCornerRadius: CGFloat = 8
    public static let noteActionWidth: CGFloat = 52
    public static let noteTimestampHeight: CGFloat = 14
    public static let footerHeight: CGFloat = 20

    /// Key codes for HUD shortcuts (`Esc` and `Space`).
    public static let escapeKeyCode: UInt16 = 53
    public static let spaceKeyCode: UInt16 = 49

    /// Opacity tokens.
    public static let panelBackgroundAlpha: CGFloat = 0.96
    public static let surfaceAlpha: CGFloat = 0.06
    public static let buttonAlpha: CGFloat = 0.10
    public static let selectedFillAlpha: CGFloat = 0.24
    public static let listeningFillAlpha: CGFloat = 0.28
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

    /// Subtle dark card surface for the transcript box and note rows.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceAlpha) ?? base
    }

    /// Neutral dark button background.
    @MainActor
    public static func buttonBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: buttonAlpha) ?? base
    }

    /// Champagne accent fill for primary dictation CTA.
    public static var accentBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: selectedFillAlpha) ?? base
    }

    /// Red fill for live `LISTENING` badge and Stop button.
    public static var listeningBackground: CGColor {
        let base = FlashTokens.Color.Status.danger.cgColor(dark: true)
        return base.copy(alpha: listeningFillAlpha) ?? base
    }

    /// Amber fill for Permission Required / Offline Unavailable / Error states.
    public static var warningBackground: CGColor {
        let base = FlashTokens.Color.Status.warning.cgColor(dark: true)
        return base.copy(alpha: warningFillAlpha) ?? base
    }

    /// Emerald fill for Ready / Saved feedback.
    public static var savedBackground: CGColor {
        let base = FlashTokens.Color.Status.success.cgColor(dark: true)
        return base.copy(alpha: savedFillAlpha) ?? base
    }

    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)
    public static let listeningTextColor: NSColor = FlashTokens.Color.Status.danger.nsColor(dark: true)
    public static let warningTextColor: NSColor = FlashTokens.Color.Status.warning.nsColor(dark: true)
    public static let savedTextColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)

    @MainActor public static let headerFont: NSFont = .systemFont(ofSize: 14, weight: .semibold)
    @MainActor public static let sectionFont: NSFont = .systemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let primaryButtonFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let actionFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let pillFont: NSFont = .monospacedDigitSystemFont(ofSize: 10, weight: .semibold)
    @MainActor public static let transcriptFont: NSFont = .systemFont(ofSize: 13, weight: .regular)
    @MainActor public static let noteTextFont: NSFont = .systemFont(ofSize: 12, weight: .regular)
    @MainActor public static let noteTimeFont: NSFont = .monospacedDigitSystemFont(ofSize: 10, weight: .regular)
    @MainActor public static let footerFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let closeSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
