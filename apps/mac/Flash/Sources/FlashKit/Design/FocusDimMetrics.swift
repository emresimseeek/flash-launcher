import AppKit
import Foundation

/// Design tokens, opacity bounds, presets, and Space Black Matte colours for Focus Dimmer.
/// Lives inside `Design/` so every UI metric stays centralized and `ui-values` stays clean.
public enum FocusDimMetrics {
    /// Allowed dimming opacity bounds and increment step.
    public static let minOpacity: Double = 0.15
    public static let maxOpacity: Double = 0.80
    public static let defaultOpacity: Double = 0.45
    public static let opacityStep: Double = 0.10

    /// Named focus-dimming presets.
    public static let subtleOpacity: Double = 0.25
    public static let focusOpacity: Double = 0.45
    public static let deepOpacity: Double = 0.65

    /// Percentage and two-decimal rounding factors to avoid floating-point step drift.
    public static let percentMultiplier: Double = 100
    public static let roundScale: Double = 100

    /// Smooth fade duration when showing, hiding, or stepping dim opacity.
    public static let fadeDuration: TimeInterval = 0.15

    /// Space Black (`#060606`) scrim tint used by the click-through dim panels.
    public static let dimColor: NSColor = FlashTokens.Color.Accent.onFill.nsColor(dark: true)

    /// Default bundle identifiers excluded from dimming so Flash itself is never dimmed.
    public static let defaultExcludedBundleIDs: Set<String> = [
        "app.flashlauncher.flash"
    ]
}
