import CoreGraphics
import Foundation

/// Design ratios, clamps, and animation timings for monitor-responsive launcher presets.
public enum ResponsiveWindowMetrics {
    /// Base responsive width share of the active display's logical visible work area.
    public static let baseWidthRatio: CGFloat = 0.42
    public static let baseMinWidth: CGFloat = 700
    public static let baseMaxWidth: CGFloat = 960

    /// Base responsive height share of the active display's logical visible work area.
    public static let baseHeightRatio: CGFloat = 0.48
    public static let baseMinHeight: CGFloat = 450
    public static let baseMaxHeight: CGFloat = 600

    /// User `[ui] window_size` multipliers applied on top of the monitor-responsive base.
    public static let compactScale: CGFloat = 0.88
    public static let defaultScale: CGFloat = 1.0
    public static let largeScale: CGFloat = 1.15

    /// Studio preset (visual editors, inspectors, document tools).
    public static let studioWidthRatio: CGFloat = 0.56
    public static let studioMinWidth: CGFloat = 880
    public static let studioMaxWidth: CGFloat = 1180
    public static let studioHeightRatio: CGFloat = 0.64
    public static let studioMinHeight: CGFloat = 560
    public static let studioMaxHeight: CGFloat = 760

    /// Browser preset (embedded mini-browser, web panel, and native PDF Studio).
    public static let browserWidthRatio: CGFloat = 0.76
    public static let browserMinWidth: CGFloat = 1060
    public static let browserMaxWidth: CGFloat = 1420
    public static let browserHeightRatio: CGFloat = 0.84
    public static let browserMinHeight: CGFloat = 700
    public static let browserMaxHeight: CGFloat = 960

    /// Maximum share of the active display's visible work area any preset may occupy.
    public static let maxWorkAreaFraction: CGFloat = 0.90

    /// Smooth preset transition duration (skipped when Reduce Motion is enabled).
    public static let resizeAnimationDuration: TimeInterval = 0.14
}
