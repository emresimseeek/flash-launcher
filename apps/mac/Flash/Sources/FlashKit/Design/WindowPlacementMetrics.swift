import Foundation

/// Geometry the window commands keep free, kept inside `Design/` with the other metrics.
public enum WindowPlacementMetrics {
    /// Points kept free for the Stage Manager strip. Apple documents no width; this covers the
    /// strip at its default size with its shadow.
    public static let stageManagerStripWidth: Double = 190
}
