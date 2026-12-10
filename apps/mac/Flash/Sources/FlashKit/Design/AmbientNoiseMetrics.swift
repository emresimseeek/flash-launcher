import AppKit
import Foundation

/// Design tokens, DSP filter coefficients, volume bounds, and Space Black Matte mini mixer geometry
/// for Offline Synthesized Ambient Focus Noise Mixer. Kept inside `Design/` so `ui-values` stays clean.
public enum AmbientNoiseMetrics {
    /// Volume percentage bounds (`0...100%`) and default master level.
    public static let minVolume = 0
    public static let maxVolume = 100
    public static let defaultMasterVolume = 45
    public static let volumeScaleFloat: Float = 100.0
    public static let volumeScaleDouble: Double = 100.0

    /// Preset mix levels (`0...100%`).
    public static let deepFocusBrown = 75
    public static let deepFocusPink = 35
    public static let deepFocusRain = 15
    public static let deepFocusWhite = 0

    public static let rainyStudyBrown = 30
    public static let rainyStudyPink = 20
    public static let rainyStudyRain = 85
    public static let rainyStudyWhite = 5

    public static let cabinRumbleBrown = 90
    public static let cabinRumblePink = 25
    public static let cabinRumbleRain = 0
    public static let cabinRumbleWhite = 10

    /// Audio engine format and sleep timer durations.
    public static let sampleRate: Double = 44_100.0
    public static let stereoChannels: UInt32 = 2
    public static let sleep15mSeconds = 900
    public static let sleep30mSeconds = 1_800
    public static let sleep60mSeconds = 3_600
    public static let msPerSecond: Int64 = 1_000
    public static let msPerSecondDouble: Double = 1_000.0
    public static let secondsPerMinute = 60
    public static let sleepTickIntervalSeconds: TimeInterval = 0.5

    /// Pure Swift DSP synthesis constants (`xorshift64`, leaky brown, Paul Kellet pink, rain LFO).
    public static let defaultSeed: UInt64 = 0x9E37_79B9_7F4A_7C15
    public static let secondarySeed: UInt64 = 0xA3C5_9AC3_7B4E_2F19
    public static let uniformScale: Float = 1.0 / Float(1 << 24)
    public static let uniformTwo: Float = 2.0
    public static let uniformOne: Float = 1.0
    public static let whiteGain: Float = 0.24
    public static let brownLeak: Float = 0.985
    public static let brownStep: Float = 0.045
    public static let brownClamp: Float = 0.95
    public static let brownGain: Float = 2.4
    public static let pinkB0Coeff: Float = 0.99886
    public static let pinkB0White: Float = 0.0555179
    public static let pinkB1Coeff: Float = 0.99332
    public static let pinkB1White: Float = 0.0750759
    public static let pinkB2Coeff: Float = 0.96900
    public static let pinkB2White: Float = 0.1538520
    public static let pinkB3Coeff: Float = 0.86650
    public static let pinkB3White: Float = 0.3104856
    public static let pinkB4Coeff: Float = 0.55000
    public static let pinkB4White: Float = 0.5329522
    public static let pinkB5Coeff: Float = -0.7616
    public static let pinkB5White: Float = -0.0168980
    public static let pinkB6White: Float = 0.115926
    public static let pinkWhiteMix: Float = 0.5362
    public static let pinkGain: Float = 0.09
    public static let rainLpAlpha: Float = 0.24
    public static let rainHpAlpha: Float = 0.04
    public static let rainLfoStep: Float = 0.00018
    public static let rainBaseMod: Float = 0.72
    public static let rainDepthMod: Float = 0.28
    public static let rainGain: Float = 0.95
    public static let softClipDrive: Float = 1.15
    public static let clipBound: Float = 1.0

    /// Space Black Matte mini mixer panel dimensions and spacing in points.
    public static let panelWidth: CGFloat = 348
    public static let panelHeight: CGFloat = 308
    public static let panelCornerRadius: CGFloat = 16
    public static let screenMargin: CGFloat = 20
    public static let minDockWidth: CGFloat = 280
    public static let padding: CGFloat = 14
    public static let rowGap: CGFloat = 10
    public static let itemGap: CGFloat = 8
    public static let headerHeight: CGFloat = 26
    public static let buttonHeight: CGFloat = 26
    public static let buttonCornerRadius: CGFloat = 8
    public static let sliderRowHeight: CGFloat = 24
    public static let sliderLabelWidth: CGFloat = 62
    public static let sliderValueWidth: CGFloat = 38
    public static let playButtonWidth: CGFloat = 64
    public static let iconButtonWidth: CGFloat = 26
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.96
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let selectedFillAlpha: CGFloat = 0.22
    public static let halfDivisor: CGFloat = 2
    public static let threeColumnCount: CGFloat = 3
    public static let twoGapCount: CGFloat = 2
    public static let fourColumnCount: CGFloat = 4
    public static let threeGapCount: CGFloat = 3

    /// Fallback screen size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte floating mixer panel background (`#0B0B0B` at high opacity).
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border around the mini mixer panel.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised fill behind preset, play, and sleep buttons.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Highlighted champagne fill behind the active preset or sleep option.
    @MainActor
    public static func selectedBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: selectedFillAlpha) ?? base
    }

    /// Warm ivory primary text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Champagne accent text colour for selected buttons.
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    /// Typography roles for the Ambient Focus Noise mini mixer.
    @MainActor public static let titleFont: NSFont = .systemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let selectedControlFont: NSFont = .systemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let valueFont: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .medium)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
