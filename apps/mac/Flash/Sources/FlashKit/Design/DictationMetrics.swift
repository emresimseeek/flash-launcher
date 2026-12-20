import AppKit
import Foundation
import SwiftUI

/// Tokens of the Liquid Glass dictation pill and its audio path. Kept in `Design/` so `ui-values`
/// sees every literal in one place and reads dimensions directly from `FlashTokens.Dictation.*`.
public enum DictationMetrics {
    /// Ducking lowers the sound to this share of its level (20%).
    public static let duckFactor: Float32 = 0.2

    /// Audio: whisper.cpp reads 16 kHz mono 16-bit WAV; the tap hands over this many frames.
    public static let whisperSampleRate: Double = 16_000
    /// whisper.cpp audio context frames represent 20 ms each (50 frames per second).
    public static let whisperAudioFramesPerSecond = 50.0
    /// Full whisper encoder audio context (30 seconds).
    public static let whisperFullAudioContextFrames = 1500
    /// Clips at or above 25 seconds use the full audio context instead of a reduced `-ac`.
    public static let whisperReducedAudioContextMaxDuration = 25.0
    /// Safety margin added to clip duration so dynamic `-ac` never truncates speech.
    public static let whisperAudioContextSafetyMargin = 1.5
    /// Reduced audio context frames round up to this step.
    public static let whisperAudioContextFrameRounding = 64
    /// Floor for reduced audio context frames.
    public static let whisperAudioContextMinimumFrames = 128
    /// Hybrid PCM capture buffer cap: 5 minutes of 16 kHz mono 16-bit PCM (9.6 MB).
    public static let hybridMaxPCMBytes = 16_000 * 2 * 60 * 5
    /// Safe dynamic whisper audio context: `nil` for clips >= 25 s (omit `-ac`, full context).
    public static func whisperAudioContextFrames(durationSeconds: Double) -> Int? {
        guard durationSeconds.isFinite,
            durationSeconds > 0,
            durationSeconds < whisperReducedAudioContextMaxDuration
        else { return nil }
        let step = Double(whisperAudioContextFrameRounding)
        let raw =
            ((durationSeconds + whisperAudioContextSafetyMargin) * whisperAudioFramesPerSecond / step)
            .rounded(.up) * step
        return min(whisperFullAudioContextFrames, max(whisperAudioContextMinimumFrames, Int(raw)))
    }
    /// Fractional-to-whole-percent multiplier for model download progress throttling.
    public static let percentScale: Double = 100
    public static let tapBufferFrames: UInt32 = 1024
    public static let inputBus = 0
    /// RMS of loud speech maps to a full bar; the square root lifts quiet speech so the bars move.
    public static let rmsFullScale: Float = 0.3
    public static let levelSmoothing: Double = 0.45

    /// Hold mode checks the hotkey's key this often while recording.
    public static let holdPollInterval: Duration = .milliseconds(50)
    public static let holdPollTolerance: Duration = .milliseconds(10)
    /// Two presses closer than this are a double-tap.
    public static let doubleTapWindowMs: Int64 = 400
    /// How long the recognizer gets to send its final result after the audio ends.
    public static let finalResultTimeout: Duration = .seconds(2)
    /// The longest whisper-cli may take before Flash gives up on it.
    public static let whisperTimeout: Duration = .seconds(120)
    /// How many vocabulary terms go into the whisper prompt (its context is a few hundred tokens).
    public static let promptTermLimit = 40
    /// The Speech framework's documented ceiling for `contextualStrings`.
    public static let contextualStringLimit = 100
    /// The front app gets this long to take focus back before the paste.
    public static let pasteDelay: Duration = .milliseconds(150)
    /// Short settle delay when the user is already focused in a target app while dictating.
    public static let inPlacePasteDelay: Duration = .milliseconds(30)
    /// Debounce window for coalescing rapid mid-word live dictation partials before typing.
    public static let liveDebounceInterval: Duration = .milliseconds(75)
    /// Speech pause that finishes a Smart Hybrid utterance and refines it with warm Whisper Base.
    public static let hybridPauseDelay: Duration = .milliseconds(550)
    /// Startup budget for `whisper-server` including cold Metal shader compilation (~12 s on M4).
    public static let whisperServerStartupTimeout: Duration = .seconds(25)

    /// Wall-clock milliseconds, the unit of the core's timestamps.
    public static let msPerSecond: Double = 1000
    public static func nowMs() -> Int64 { Int64(Date().timeIntervalSince1970 * msPerSecond) }

    /// Floating capsule geometry (backed by `FlashTokens.Dictation.*`).
    public static let pillWidth = CGFloat(FlashTokens.Dictation.pillWidth)
    public static let pillHeight = CGFloat(FlashTokens.Dictation.pillHeight)
    public static let pillCornerRadius = CGFloat(FlashTokens.Dictation.pillCornerRadius)
    public static let pillPadding: CGFloat = 14
    public static let pillGap: CGFloat = 10
    public static let pillCompactGap: CGFloat = 6
    public static let pillBottomInset: CGFloat = 96
    public static let barCount = Int(FlashTokens.Dictation.barCount)
    public static let barWidth = CGFloat(FlashTokens.Dictation.barWidth)
    public static let barGap = CGFloat(FlashTokens.Dictation.barGap)
    public static let barMinHeight = CGFloat(FlashTokens.Dictation.barMinHeight)
    public static let barMaxHeight = CGFloat(FlashTokens.Dictation.barMaxHeight)
    public static let barCornerRadius: CGFloat = barWidth / 2
    public static let badgePadH: CGFloat = 6
    public static let badgePadV: CGFloat = 2
    public static let badgeRadius: CGFloat = 5
    public static let buttonSize = CGFloat(FlashTokens.Dictation.controlButtonSize)
    public static let statusDotSize = CGFloat(FlashTokens.Dictation.statusDotSize)
    public static let waveformWidth: CGFloat = CGFloat(barCount) * barWidth + CGFloat(max(barCount - 1, 0)) * barGap
    /// Bars nearer the middle swing further, so the waveform reads as a voice, not a meter.
    public static let barShapeFloor: Double = 0.35
    public static let transcribingWaveMin: Double = 0.22
    public static let transcribingWaveSpan: Double = 0.38
    public static let transcribingWaveSpeed: Double = 4.2
    public static let transcribingWavePhaseStep: Double = 0.45
    public static let barAnimation: Animation = .easeOut(duration: 0.08)
    public static let pulseOpacityLow: Double = 0.35
    public static let pulseOpacityHigh: Double = 1.0
    public static let pulsePeriod: Double = 1.1

    public static let badgeFont = Font.system(size: 10, weight: .semibold, design: .monospaced)
    public static let keycapFont = Font.system(size: 10, weight: .medium, design: .monospaced)

    /// Theme-aware translucent Liquid Glass fill for the floating dictation capsule.
    @MainActor
    public static func pillFill(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if isDark {
            let base = FlashColor.cgColor(FlashColor.bgWindow, for: view)
            return base.copy(alpha: 0.72) ?? base
        }
        let base = FlashColor.cgColor(FlashColor.bgWindow, for: view)
        return base.copy(alpha: 0.86) ?? base
    }

    public static func pillBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.16)
            : FlashTokens.Color.Stroke.overlay.swiftUIColor(dark: false, opacity: 0.80)
    }

    public static func quietBadgeFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.09)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.85)
    }

    @MainActor
    public static func accentTintFill(dark: Bool) -> Color {
        FlashStyle.accentFill.opacity(dark ? 0.20 : 0.14)
    }

    public static func cancelButtonFill(hovered: Bool, dark: Bool) -> Color {
        if dark {
            return FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: hovered ? 0.16 : 0.08)
        }
        return FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: hovered ? 0.95 : 0.75)
    }

    @MainActor
    public static func doneButtonFill(hovered: Bool, dark: Bool) -> Color {
        FlashStyle.accentFill.opacity(hovered ? (dark ? 0.34 : 0.24) : (dark ? 0.22 : 0.16))
    }

    @MainActor
    public static func engineCardFill(selected: Bool, dark: Bool) -> Color {
        if selected {
            return FlashStyle.accentFill.opacity(dark ? 0.14 : 0.10)
        }
        return dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.04)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.70)
    }

    @MainActor
    public static func engineCardBorder(selected: Bool, dark: Bool) -> Color {
        if selected {
            return FlashStyle.accentFill.opacity(dark ? 0.50 : 0.45)
        }
        return dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.10)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.70)
    }

    public static let engineCardRadius: CGFloat = 10
    public static let engineCardPadH: CGFloat = 12
    public static let engineCardPadV: CGFloat = 10
    public static let bannerRadius: CGFloat = 10
    public static let statusPillGap: CGFloat = 6
    public static let warningBannerFillOpacity: Double = 0.12
    public static let warningBannerBorderOpacity: Double = 0.32
}
