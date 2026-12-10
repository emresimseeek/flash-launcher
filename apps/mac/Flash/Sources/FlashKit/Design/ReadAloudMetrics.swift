import AppKit
import Foundation

/// Design tokens, rate presets, speech mapping factors, and Space Black Matte geometry for Native Offline Read Aloud.
/// Kept inside `Design/` so every UI value and floating-point constant lives in one token-checked place.
public enum ReadAloudMetrics {
    /// Maximum character count passed to the speech synthesizer.
    public static let maxCharacters = 16_000

    /// Supported speaking rate presets cycled by the HUD speed button.
    public static let ratePresets: [Double] = [0.85, 1.0, 1.25, 1.5, 2.0]
    public static let minRate: Double = 0.85
    public static let defaultRate: Double = 1.0
    public static let maxRate: Double = 2.0
    public static let rateMatchTolerance: Double = 0.01
    public static let rateRoundingScale: Double = 100.0
    public static let rateTenthRoundingScale: Double = 10.0
    public static let rateDecimalTolerance: Double = 0.000_001

    /// Fraction of the upper `AVSpeechUtterance` range `(defaultRate ... maxRate)` used for `1.0x ... 2.0x`.
    /// Keeps `2.0x` fast yet clear rather than saturating Apple's maximum rate ceiling.
    public static let avUpperSpanFraction: Float = 0.5

    /// Floating HUD capsule dimensions and screen docking margin.
    public static let pillWidth: CGFloat = 356
    public static let pillHeight: CGFloat = 44
    public static let pillCornerRadius: CGFloat = 22
    public static let screenMargin: CGFloat = 20
    public static let horizontalPadding: CGFloat = 14
    public static let itemSpacing: CGFloat = 8
    public static let dotSize: CGFloat = 8
    public static let dotGlowRadius: CGFloat = 5
    public static let dotGlowOpacity: Float = 0.85
    public static let controlHeight: CGFloat = 26
    public static let controlCornerRadius: CGFloat = 13
    public static let iconButtonWidth: CGFloat = 28
    public static let rateButtonWidth: CGFloat = 48
    public static let minStatusWidth: CGFloat = 80
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.94
    public static let controlFillAlpha: CGFloat = 0.10
    public static let halfDivisor: CGFloat = 2

    /// Fallback display size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte capsule background (`#0B0B0B` at high opacity).
    @MainActor
    public static func pillBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the floating HUD capsule.
    @MainActor
    public static func pillBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised surface fill behind interactive HUD capsule buttons.
    @MainActor
    public static func controlBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: controlFillAlpha) ?? base
    }

    /// Emerald status dot shown while actively speaking.
    public static let speakingDotColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)

    /// Amber status dot shown while speech is paused.
    public static let pausedDotColor: NSColor = FlashTokens.Color.Status.warning.nsColor(dark: true)

    /// Warm ivory (`#F5EFE4`) status and control text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Danger coral tint for the Stop control.
    public static let stopTintColor: NSColor = FlashTokens.Color.Status.danger.nsColor(dark: true)

    /// Status line font inside the floating HUD capsule.
    @MainActor public static let statusFont: NSFont = .systemFont(ofSize: 12, weight: .medium)

    /// Monospaced rate pill font (`0.85x` .. `2.0x`).
    @MainActor public static let rateBadgeFont: NSFont = .monospacedSystemFont(ofSize: 11, weight: .semibold)

    /// Symbol configuration for Play/Pause and Stop capsule icons.
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
