import AppKit
import Foundation

/// Design tokens, colour-temperature bounds, dim safety limits, and overlay tint math constants
/// for Night Warmth & Extra Dim. Kept inside `Design/` so `ui-values` stays clean.
public enum NightDimMetrics {
    /// Allowed colour temperature range in Kelvin (2700K warm night amber to 6500K neutral daylight).
    public static let minKelvin = 2700
    public static let maxKelvin = 6500
    public static let defaultKelvin = 6500
    public static let kelvinStep = 400
    public static let kelvinSpan: Double = 3800.0

    /// Allowed extra dim percentage range (strictly capped at 70 so the display stays readable).
    public static let minDimPercent = 0
    public static let maxDimPercent = 70
    public static let defaultDimPercent = 0
    public static let dimStep = 10

    /// Preset colour temperatures and default extra dim percentages.
    public static let daylightKelvin = 6500
    public static let daylightDimPercent = 0
    public static let warmKelvin = 4500
    public static let warmDimPercent = 20
    public static let amberKelvin = 3400
    public static let amberDimPercent = 35
    public static let nightKelvin = 2700
    public static let nightDimPercent = 50

    /// Warmth classification thresholds for concise status labels.
    public static let nightThresholdKelvin = 3000
    public static let amberThresholdKelvin = 3900
    public static let warmThresholdKelvin = 5600

    /// Deterministic amber tint RGB channels and opacity caps (0..1 scale).
    public static let percentScale: Double = 100.0
    public static let unitOne: Double = 1.0
    public static let amberRed: Double = 1.0
    public static let amberGreen: Double = 0.46
    public static let amberBlue: Double = 0.07
    public static let amberMaxTintAlpha: Double = 0.28
    public static let maxCombinedAlpha: Double = 0.78

    /// Builds the sRGB overlay `NSColor` inside `Design/` so overlay code holds zero literal colours.
    public static func overlayColor(red: Double, green: Double, blue: Double, alpha: Double) -> NSColor {
        NSColor(
            srgbRed: CGFloat(red),
            green: CGFloat(green),
            blue: CGFloat(blue),
            alpha: CGFloat(alpha)
        )
    }
}
