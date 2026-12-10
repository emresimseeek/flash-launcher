import Foundation

/// Sampling cadence, alert thresholds, and compact display constants for the Menu Bar Mini System Monitor.
/// Kept inside `Design/` so every metric and label constant is centralized and `ui-values` stays clean.
public enum MenuBarMonitorMetrics {
    /// Sampling interval while the menu bar monitor is enabled (0 timers run while disabled).
    public static let sampleInterval: Duration = .seconds(2)
    public static let sampleIntervalSeconds: TimeInterval = 2.0
    public static let sampleTolerance: Duration = .milliseconds(250)

    /// High-load warning threshold percentage for CPU or memory utilization.
    public static let highLoadThresholdPercent: Double = 85.0
    public static let percentScale: Double = 100.0
    public static let nanosecondsPerSecond: Double = 1_000_000_000.0

    /// Binary unit divisors for compact memory and network throughput formatting.
    public static let kibibyte: Double = 1_024.0
    public static let mebibyte: Double = 1_048_576.0
    public static let gibibyte: Double = 1_073_741_824.0

    /// `StatusItemHost` key for the transient menu bar monitor item.
    public static let statusItemKey = "monitor.menubar"

    /// SF Symbols for normal and high-load states.
    public static let normalSymbolName = "gauge.with.dots.needle.33percent"
    public static let highLoadSymbolName = "exclamationmark.triangle.fill"

    /// Compact title separators and fallback glyphs.
    public static let separator = " \u{00B7} "
    public static let downArrow = "\u{2193}"
    public static let upArrow = "\u{2191}"
    public static let placeholder = "--"
}
