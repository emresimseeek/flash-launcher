import AppKit
import Foundation

/// Design tokens, timing, layout, and Space Black Matte colours for the Privacy-First Keystroke &
/// Shortcut Visualizer HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum KeyVisualizerMetrics {
    /// Maximum number of concurrent keystroke capsules displayed in the HUD.
    public static let maxCapsules = 4
    /// Maximum consecutive repeat badge count (`⌘C ×99`).
    public static let maxRepeatCount = 99
    /// Inactivity fade duration in milliseconds before capsules and `[Protected]` expire.
    public static let fadeDurationMs: Int64 = 1_600
    /// Expiry timer tick interval in seconds while the HUD shows capsules or the `[Protected]` badge.
    public static let tickIntervalSeconds: TimeInterval = 0.1

    /// Space Black Matte bottom-center floating HUD dimensions and spacing in points.
    public static let hudWidth: CGFloat = 540
    public static let minHudWidth: CGFloat = 240
    public static let hudHeight: CGFloat = 56
    public static let bottomMargin: CGFloat = 36
    public static let horizontalMargin: CGFloat = 32
    public static let panelCornerRadius: CGFloat = 16
    public static let capsuleCornerRadius: CGFloat = 10
    public static let paddingX: CGFloat = 12
    public static let paddingY: CGFloat = 10
    public static let capsulePadX: CGFloat = 14
    public static let capsuleGap: CGFloat = 8
    public static let capsuleHeight: CGFloat = 36
    public static let minCapsuleWidth: CGFloat = 44
    public static let maxCapsuleWidth: CGFloat = 180
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.92
    public static let capsuleFillAlpha: CGFloat = 0.08
    public static let shieldFillAlpha: CGFloat = 0.16
    public static let shieldBorderAlpha: CGFloat = 0.55
    public static let halfDivisor: CGFloat = 2

    /// Fallback display size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte floating HUD background (`#0B0B0B` at high opacity).
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the floating HUD and normal keystroke capsules.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised capsule fill behind each keystroke pill.
    @MainActor
    public static func capsuleBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: capsuleFillAlpha) ?? base
    }

    /// Amber-tinted capsule fill behind the `[Protected]` privacy shield pill.
    @MainActor
    public static func shieldBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Status.warning.cgColor(dark: true)
        return base.copy(alpha: shieldFillAlpha) ?? base
    }

    /// Amber hairline border around the `[Protected]` privacy shield pill.
    @MainActor
    public static func shieldBorder(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Status.warning.cgColor(dark: true)
        return base.copy(alpha: shieldBorderAlpha) ?? base
    }

    /// Champagne primary text colour for keystroke pills.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    /// Amber text colour for the `[Protected]` privacy shield badge.
    public static let shieldTextColor: NSColor = FlashTokens.Color.Status.warning.nsColor(dark: true)

    /// Typography roles for the Keystroke & Shortcut Visualizer HUD.
    @MainActor public static let capsuleFont: NSFont = .monospacedSystemFont(ofSize: 15, weight: .semibold)
    @MainActor public static let shieldFont: NSFont = .monospacedSystemFont(ofSize: 13, weight: .bold)
}
