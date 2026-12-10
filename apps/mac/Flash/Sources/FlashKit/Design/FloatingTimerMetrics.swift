import AppKit
import Foundation

/// Design tokens, countdown limits, timing cadence, and Space Black Matte pill layout metrics
/// for Floating Timer & Stopwatch HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum FloatingTimerMetrics {
    /// Countdown bounds and built-in focus presets in seconds.
    public static let minCountdownSeconds = 10
    public static let maxCountdownSeconds = 28_800
    public static let defaultCountdownSeconds = 1_500
    public static let break5Seconds = 300
    public static let sprint15Seconds = 900
    public static let focus25Seconds = 1_500
    public static let deep45Seconds = 2_700
    public static let extend1mSeconds = 60
    public static let extend5mSeconds = 300

    /// Maximum number of recorded stopwatch laps.
    public static let maxLaps = 20

    /// Monotonic time conversion constants.
    public static let msPerSecond: Int64 = 1_000
    public static let msPerTenth: Int64 = 100
    public static let tenthsPerSecond: Int64 = 10
    public static let secondsPerMinute: Int64 = 60
    public static let secondsPerHour: Int64 = 3_600
    public static let roundUpOffsetMs: Int64 = 999
    public static let stopwatchCycleMs: Int64 = 60_000
    public static let stopwatchCycleDouble: Double = 60_000.0
    public static let unitZero: Double = 0.0
    public static let unitOne: Double = 1.0

    /// Active refresh cadence while running (zero timers when idle, paused, completed, or hidden).
    public static let tickInterval: TimeInterval = 0.1
    public static let tickTolerance: TimeInterval = 0.02

    /// Draggable Space Black Matte pill geometry in points.
    public static let pillWidth: CGFloat = 440
    public static let pillHeight: CGFloat = 56
    public static let pillCornerRadius: CGFloat = 18
    public static let screenMargin: CGFloat = 20
    public static let horizontalPadding: CGFloat = 14
    public static let topPadding: CGFloat = 9
    public static let itemSpacing: CGFloat = 6
    public static let controlHeight: CGFloat = 26
    public static let controlCornerRadius: CGFloat = 13
    public static let iconButtonWidth: CGFloat = 28
    public static let extendButtonWidth: CGFloat = 36
    public static let modeButtonWidth: CGFloat = 46
    public static let minClockWidth: CGFloat = 86
    public static let subtitleGap: CGFloat = 2
    public static let progressBarHeight: CGFloat = 3
    public static let progressBarCornerRadius: CGFloat = 1.5
    public static let progressBarBottomInset: CGFloat = 6
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.94
    public static let controlFillAlpha: CGFloat = 0.10
    public static let progressTrackAlpha: CGFloat = 0.14
    public static let halfDivisor: CGFloat = 2
    public static let minDockWidth: CGFloat = 260

    /// Fallback display size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte capsule background (`#0B0B0B` at high opacity).
    @MainActor
    public static func pillBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the floating pill.
    @MainActor
    public static func pillBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle surface fill behind compact capsule buttons.
    @MainActor
    public static func controlBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: controlFillAlpha) ?? base
    }

    /// Subtle track behind the bottom champagne progress bar.
    @MainActor
    public static func progressTrackColor(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: progressTrackAlpha) ?? base
    }

    /// Warm champagne (`#D6CFC2`) progress bar fill.
    public static let champagneProgressColor = NSColor(
        srgbRed: 214.0 / 255.0,
        green: 207.0 / 255.0,
        blue: 194.0 / 255.0,
        alpha: 1.0
    )

    /// Emerald completion accent when countdown reaches `00:00`.
    public static let completedAccentColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)

    /// Warm ivory primary readout colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary label colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Monospaced-digit readout font so digits never jitter as the clock advances.
    @MainActor public static let clockFont: NSFont = .monospacedDigitSystemFont(ofSize: 18, weight: .semibold)

    /// Compact subtitle font (`Focus 25m`, `Stopwatch`, `3 laps`, `Done`).
    @MainActor public static let subtitleFont: NSFont = .systemFont(ofSize: 11, weight: .medium)

    /// Compact monospaced text button font (`+1m`, `+5m`, `Lap`, `SW`).
    @MainActor public static let controlFont: NSFont = .monospacedSystemFont(ofSize: 11, weight: .semibold)

    /// Symbol configuration for compact SF Symbol buttons.
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
