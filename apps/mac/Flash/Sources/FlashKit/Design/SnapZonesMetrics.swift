import AppKit
import Foundation

/// Design tokens, geometry limits, and Space Black Matte palette constants for Custom Snap Zones.
/// Kept inside `Design/` so every UI metric stays centralized and `ui-values` stays clean.
public enum SnapZonesMetrics {
    /// Maximum number of user-defined custom snap zones persisted alongside the built-in presets.
    public static let maxCustomZones = 24
    /// Minimum normalized width or height fraction allowed for any snap zone (`10%`).
    public static let minZoneFraction: Double = 0.10
    /// Maximum normalized coordinate or size fraction (`100%`).
    public static let maxZoneFraction: Double = 1.0
    /// Maximum digit shortcut count (`1` through `9`).
    public static let maxShortcutCount = 9
    /// Percentage conversion multiplier for human-readable zone summaries.
    public static let percentScale: Double = 100.0
    /// Tolerance when checking whether a normalized zone touches the outer display edge.
    public static let edgeEpsilon: Double = 0.0001

    /// Default, minimum, and maximum inter-zone / outer-edge gap in points.
    public static let defaultGap: CGFloat = 10
    public static let minGap: CGFloat = 0
    public static let maxGap: CGFloat = 48
    public static let halfDivisor: CGFloat = 2
    public static let minProjectedSize: CGFloat = 1

    /// Fallback display size when no `NSScreen` is available in headless environments.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Zone card geometry and typography metrics.
    public static let zoneCornerRadius = CGFloat(FlashTokens.Radius.popover)
    public static let zoneBorderWidth: CGFloat = 1.5
    public static let zoneHoveredBorderWidth: CGFloat = 2.0
    public static let badgeSize: CGFloat = 28
    public static let badgeCornerRadius = CGFloat(FlashTokens.Radius.control)
    public static let badgeInset: CGFloat = 12
    public static let labelPadH: CGFloat = 10
    public static let labelStackGap: CGFloat = 3

    /// Top centered Space Black Matte instruction pill metrics.
    public static let hintPillHeight: CGFloat = 30
    public static let hintPillTopMargin: CGFloat = 18
    public static let hintPillPadH: CGFloat = 14
    public static let hintPillRadius = CGFloat(FlashTokens.Radius.popover)
    public static let hintBorderWidth = PanelMetrics.dividerWidth

    /// Overlay opacities.
    public static let backdropScrimAlpha: CGFloat = 0.36
    public static let zoneFillAlpha: CGFloat = 0.72
    public static let zoneHoveredFillAlpha: CGFloat = 0.88
    public static let zoneBorderAlpha: CGFloat = 0.45
    public static let zoneHoveredBorderAlpha: CGFloat = 0.95
    public static let badgeFillAlpha: CGFloat = 0.92
    public static let hintBackgroundAlpha: CGFloat = 0.94

    /// Space Black Matte (`#0B0B0B`), Champagne (`#D6CFC2`), and Warm Ivory (`#F5EFE4`) colours.
    public static let backdropScrimColor: NSColor = FlashTokens.Color.Bg.window.nsColor(
        dark: true, alpha: backdropScrimAlpha)
    public static let zoneFillColor: NSColor = FlashTokens.Color.Bg.window.nsColor(
        dark: true, alpha: zoneFillAlpha)
    public static let zoneHoveredFillColor: NSColor = FlashTokens.Color.Bg.elevated.nsColor(
        dark: true, alpha: zoneHoveredFillAlpha)
    public static let zoneBorderColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(
        dark: true, alpha: zoneBorderAlpha)
    public static let zoneHoveredBorderColor: NSColor = FlashTokens.Color.Text.primary.nsColor(
        dark: true, alpha: zoneHoveredBorderAlpha)
    public static let badgeFillColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(
        dark: true, alpha: badgeFillAlpha)
    public static let badgeHoveredFillColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let badgeTextColor: NSColor = FlashTokens.Color.Accent.onFill.nsColor(dark: true)
    public static let zoneTitleColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let zoneSubtitleColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    @MainActor
    public static func hintBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: hintBackgroundAlpha) ?? base
    }

    @MainActor
    public static func hintBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Seven built-in pro snap zone specifications `(id, name, x, y, width, height)`.
    public static let builtInZoneSpecs:
        [(id: String, name: String, x: Double, y: Double, width: Double, height: Double)] = [
            ("builtin.left_60", "Left 60%", 0.0, 0.0, 0.60, 1.0),
            ("builtin.right_40", "Right 40%", 0.60, 0.0, 0.40, 1.0),
            ("builtin.ultrawide_center_50", "Ultrawide Center 50%", 0.25, 0.0, 0.50, 1.0),
            ("builtin.ultrawide_left_25", "Ultrawide Left 25%", 0.0, 0.0, 0.25, 1.0),
            ("builtin.ultrawide_right_25", "Ultrawide Right 25%", 0.75, 0.0, 0.25, 1.0),
            ("builtin.top_right_pip_30", "Top-Right PiP 30%", 0.70, 0.0, 0.30, 0.30),
            ("builtin.focus_center_70", "Focus Center 70%", 0.15, 0.08, 0.70, 0.84),
        ]

    /// Overlay typography.
    @MainActor public static let badgeFont: NSFont = .monospacedDigitSystemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let zoneTitleFont: NSFont = .systemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let zoneSubtitleFont: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
    @MainActor public static let hintFont: NSFont = .systemFont(ofSize: 12, weight: .medium)
}
