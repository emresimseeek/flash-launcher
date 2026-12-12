import AppKit
import Foundation

/// Tokens of the dictation waveform pill and the numbers of its audio path. Kept in `Design/` so
/// `ui-values` sees every literal in one place.
public enum DictationMetrics {
    /// Ducking lowers the sound to this share of its level (20%).
    public static let duckFactor: Float32 = 0.2

    /// Audio: whisper.cpp reads 16 kHz mono 16-bit WAV; the tap hands over this many frames.
    public static let whisperSampleRate: Double = 16_000
    public static let tapBufferFrames: UInt32 = 1024
    public static let inputBus = 0
    /// RMS of loud speech maps to a full bar; the square root lifts quiet speech so the bars move.
    public static let rmsFullScale: Float = 0.3
    public static let levelSmoothing: Double = 0.5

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

    /// Wall-clock milliseconds, the unit of the core's timestamps.
    public static let msPerSecond: Double = 1000
    public static func nowMs() -> Int64 { Int64(Date().timeIntervalSince1970 * msPerSecond) }

    /// Pill geometry.
    public static let pillWidth: CGFloat = 360
    public static let pillHeight: CGFloat = 56
    public static let pillCornerRadius: CGFloat = 28
    public static let pillPadding: CGFloat = 14
    public static let pillGap: CGFloat = 10
    public static let pillBottomInset: CGFloat = 96
    public static let barCount = 14
    public static let barWidth: CGFloat = 3
    public static let barGap: CGFloat = 2
    public static let barMinHeight: CGFloat = 3
    public static let barMaxHeight: CGFloat = 26
    public static let barCornerRadius: CGFloat = 1.5
    public static let badgePadH: CGFloat = 8
    public static let badgePadV: CGFloat = 3
    public static let buttonSize: CGFloat = 26
    public static let waveformWidth: CGFloat = 70
    /// Bars nearer the middle swing further, so the waveform reads as a voice, not a meter.
    public static let barShapeFloor: Double = 0.35

    /// The pill's glass fill, a deep translucent surface of the theme.
    @MainActor
    public static func pillFill(for view: NSView) -> CGColor {
        FlashTokens.Color.Bg.window.cgColor(dark: true)
    }
}
