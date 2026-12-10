import Foundation

/// Named opacity presets for Focus Dimmer.
public enum FocusDimPreset: String, CaseIterable, Sendable, Equatable {
    case subtle
    case focus
    case deep

    public var opacity: Double {
        switch self {
        case .subtle: FocusDimMetrics.subtleOpacity
        case .focus: FocusDimMetrics.focusOpacity
        case .deep: FocusDimMetrics.deepOpacity
        }
    }

    public var title: String {
        switch self {
        case .subtle: "Subtle (25%)"
        case .focus: "Focus (45%)"
        case .deep: "Deep (65%)"
        }
    }
}

/// Pure Swift state machine for Focus Dimmer / Dim Inactive Windows.
public struct FocusDimModel: Sendable, Equatable {
    public private(set) var isEnabled: Bool
    public private(set) var opacity: Double
    public private(set) var excludedBundleIDs: Set<String>

    public init(
        isEnabled: Bool = false,
        opacity: Double = FocusDimMetrics.defaultOpacity,
        excludedBundleIDs: Set<String> = FocusDimMetrics.defaultExcludedBundleIDs
    ) {
        self.isEnabled = isEnabled
        self.opacity = Self.clamp(opacity)
        self.excludedBundleIDs = Set(
            excludedBundleIDs
                .map(Self.normalize)
                .filter { !$0.isEmpty }
        )
    }

    /// Rounded dimming opacity percentage (`15`...`80`).
    public var opacityPercent: Int {
        Int((opacity * FocusDimMetrics.percentMultiplier).rounded())
    }

    /// Human-readable status line (`Focus Dim · 45%` or `Off`).
    public var statusSummary: String {
        isEnabled ? "Focus Dim \u{00B7} \(opacityPercent)%" : "Off"
    }

    /// Matching preset if the current opacity matches one exactly, else `nil`.
    public var activePreset: FocusDimPreset? {
        let current = opacityPercent
        return FocusDimPreset.allCases.first {
            Int(($0.opacity * FocusDimMetrics.percentMultiplier).rounded()) == current
        }
    }

    /// Clamps `value` to `[minOpacity, maxOpacity]` and rounds to two decimals.
    public static func clamp(_ value: Double) -> Double {
        let finite = value.isFinite ? value : FocusDimMetrics.defaultOpacity
        let bounded = min(max(finite, FocusDimMetrics.minOpacity), FocusDimMetrics.maxOpacity)
        return (bounded * FocusDimMetrics.roundScale).rounded() / FocusDimMetrics.roundScale
    }

    public mutating func setEnabled(_ enabled: Bool) {
        isEnabled = enabled
    }

    public mutating func toggle() {
        isEnabled.toggle()
    }

    public mutating func setOpacity(_ value: Double) {
        opacity = Self.clamp(value)
    }

    public mutating func stepUp() {
        opacity = Self.clamp(opacity + FocusDimMetrics.opacityStep)
    }

    public mutating func stepDown() {
        opacity = Self.clamp(opacity - FocusDimMetrics.opacityStep)
    }

    public mutating func applyPreset(_ preset: FocusDimPreset) {
        opacity = Self.clamp(preset.opacity)
    }

    public mutating func exclude(bundleID: String) {
        let key = Self.normalize(bundleID)
        guard !key.isEmpty else { return }
        excludedBundleIDs.insert(key)
    }

    public mutating func include(bundleID: String) {
        let key = Self.normalize(bundleID)
        guard !key.isEmpty else { return }
        excludedBundleIDs.remove(key)
    }

    public func isExcluded(bundleID: String?) -> Bool {
        guard let raw = bundleID else { return false }
        let key = Self.normalize(raw)
        guard !key.isEmpty else { return false }
        return excludedBundleIDs.contains(key)
    }

    /// True when dim panels should be visible for the currently frontmost application.
    public func shouldDim(frontmostBundleID: String?) -> Bool {
        isEnabled && !isExcluded(bundleID: frontmostBundleID)
    }

    private static func normalize(_ bundleID: String) -> String {
        bundleID.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }
}
