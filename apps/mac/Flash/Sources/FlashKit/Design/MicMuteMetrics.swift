import AppKit
import Foundation

/// Design tokens, geometry, and Space Black Matte colours for the Global Mic Mute floating LED pill.
/// Kept inside `Design/` so every UI value stays centralized and `ui-values` stays clean.
public enum MicMuteMetrics {
    /// Floating LED pill dimensions and screen docking margin.
    public static let pillWidth: CGFloat = 176
    public static let pillHeight: CGFloat = 36
    public static let pillCornerRadius: CGFloat = 18
    public static let screenMargin: CGFloat = 20
    public static let horizontalPadding: CGFloat = 14
    public static let contentSpacing: CGFloat = 8
    public static let ledSize: CGFloat = 9
    public static let ledGlowRadius: CGFloat = 5
    public static let ledGlowOpacity: Float = 0.85
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.92
    public static let halfDivisor: CGFloat = 2

    /// Fallback display size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Compact LED badge status labels.
    public static let mutedBadgeText = "MIC MUTED"
    public static let liveBadgeText = "MIC LIVE"

    /// Space Black Matte pill background (`#0B0B0B` at high opacity).
    @MainActor
    public static func pillBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the floating LED pill.
    @MainActor
    public static func pillBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// High-visibility red/coral alert LED colour drawn while the microphone is muted.
    public static let mutedLedColor: NSColor = FlashTokens.Color.Status.danger.nsColor(dark: true)

    /// Warm ivory (`#F5EFE4`) pill label colour.
    public static let labelColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Monospaced uppercase badge font for the floating LED capsule.
    @MainActor public static let badgeFont: NSFont = .monospacedSystemFont(ofSize: 12, weight: .semibold)
}
