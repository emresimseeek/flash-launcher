import AppKit
import Foundation

/// Design tokens, duration bounds, Box Breathing 4-4-4-2 constants, and Space Black Matte curtain
/// colours for Calm Break & Guided Box-Breathing Multi-Monitor Curtain. Kept inside `Design/` so
/// `ui-values` stays clean.
public enum BreakCurtainMetrics {
    /// Allowed break duration bounds in seconds (`10...600 s`).
    public static let minDurationSeconds = 10
    public static let maxDurationSeconds = 600
    /// Default quick-extend step in seconds (`+30 s`).
    public static let extendStepSeconds = 30
    /// Built-in preset durations in seconds.
    public static let eyeRestSeconds = 20
    public static let stretchSeconds = 120
    public static let pauseSeconds = 300
    /// Time conversion constants.
    public static let msPerSecond: Int64 = 1_000
    public static let msPerSecondDouble: Double = 1_000.0
    public static let secondsPerMinute = 60

    /// Deterministic Box Breathing 4-4-4-2 cycle timings in milliseconds (`14,000 ms` total).
    public static let inhaleMs: Int64 = 4_000
    public static let holdMs: Int64 = 4_000
    public static let exhaleMs: Int64 = 4_000
    public static let restMs: Int64 = 2_000
    public static let cycleMs: Int64 = inhaleMs + holdMs + exhaleMs + restMs
    public static let inhaleDouble: Double = 4_000.0
    public static let holdDouble: Double = 4_000.0
    public static let exhaleDouble: Double = 4_000.0
    public static let restDouble: Double = 2_000.0
    public static let unitFull: Double = 1.0
    public static let unitZero: Double = 0.0

    /// Animation and countdown tick interval in seconds while the curtain is active.
    public static let tickIntervalSeconds: TimeInterval = 0.05
    /// Hardware virtual key code for Escape (`Esc`).
    public static let escKeyCode: UInt16 = 53

    /// Space Black Matte curtain and centered breathing card geometry in points.
    public static let curtainAlpha: CGFloat = 0.86
    public static let cardAlpha: CGFloat = 0.94
    public static let cardWidth: CGFloat = 380
    public static let cardHeight: CGFloat = 336
    public static let cardCornerRadius: CGFloat = 22
    public static let ringBoxSize: CGFloat = 132
    public static let ringMinRadius: CGFloat = 28
    public static let ringMaxRadius: CGFloat = 54
    public static let ringStrokeWidth: CGFloat = 3
    public static let ringHaloStrokeWidth: CGFloat = 8
    public static let ringDiameterMultiplier: CGFloat = 2
    public static let progressWidth: CGFloat = 264
    public static let progressHeight: CGFloat = 5
    public static let progressCornerRadius: CGFloat = 2.5
    public static let buttonWidth: CGFloat = 118
    public static let buttonHeight: CGFloat = 32
    public static let buttonCornerRadius: CGFloat = 10
    public static let buttonGap: CGFloat = 12
    public static let padding: CGFloat = 24
    public static let rowGap: CGFloat = 12
    public static let smallGap: CGFloat = 6
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let trackFillAlpha: CGFloat = 0.14
    public static let ringFillAlpha: CGFloat = 0.12
    public static let ringHaloAlpha: CGFloat = 0.22
    public static let halfDivisor: CGFloat = 2
    public static let secondaryHintWidth: CGFloat = 320
    public static let secondaryHintHeight: CGFloat = 28

    /// Fallback screen size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Translucent Space Black Matte curtain tint covering each attached display.
    public static var curtainColor: NSColor {
        FlashTokens.Color.Bg.window.nsColor(dark: true).withAlphaComponent(curtainAlpha)
    }

    /// Elevated Space Black Matte card surface fill (`#0B0B0B` at high opacity).
    @MainActor
    public static func cardBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: cardAlpha) ?? base
    }

    /// Hairline border for the calm break card and action buttons.
    @MainActor
    public static func cardBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised fill behind `+30s` and `Skip (Esc)` buttons.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Subtle track fill behind the break progress bar.
    @MainActor
    public static func trackBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: trackFillAlpha) ?? base
    }

    /// Champagne accent fill for the elapsed break progress bar.
    public static var progressFillColor: CGColor {
        FlashTokens.Color.Accent.fill.cgColor(dark: true)
    }

    /// Champagne stroke colour for the guided breathing ring.
    public static var ringStrokeColor: NSColor {
        FlashTokens.Color.Accent.fill.nsColor(dark: true)
    }

    /// Soft champagne halo colour drawn around the breathing ring.
    public static var ringHaloColor: NSColor {
        FlashTokens.Color.Accent.fill.nsColor(dark: true).withAlphaComponent(ringHaloAlpha)
    }

    /// Subtle translucent champagne fill inside the breathing ring.
    public static var ringFillColor: NSColor {
        FlashTokens.Color.Accent.fill.nsColor(dark: true).withAlphaComponent(ringFillAlpha)
    }

    /// Warm ivory primary text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Subtle tertiary hint colour.
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)

    /// Typography roles for the Calm Break & Box-Breathing Curtain.
    @MainActor public static let phaseFont: NSFont = .systemFont(ofSize: 18, weight: .semibold)
    @MainActor public static let timerFont: NSFont = .monospacedDigitSystemFont(ofSize: 32, weight: .bold)
    @MainActor public static let subtitleFont: NSFont = .systemFont(ofSize: 13, weight: .medium)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 12, weight: .medium)
    @MainActor public static let hintFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
}
