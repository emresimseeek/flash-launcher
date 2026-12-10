import Foundation

/// Named Night Warmth & Extra Dim presets covering daylight through deep amber night.
public enum NightDimPreset: String, CaseIterable, Equatable, Sendable {
    case daylight
    case warm
    case amber
    case night

    public var title: String {
        switch self {
        case .daylight: "Daylight 6500K"
        case .warm: "Warm 4500K"
        case .amber: "Amber 3400K"
        case .night: "Night 2700K"
        }
    }

    public var shortLabel: String {
        switch self {
        case .daylight: "Daylight"
        case .warm: "Warm"
        case .amber: "Amber"
        case .night: "Night"
        }
    }

    public var kelvin: Int {
        switch self {
        case .daylight: NightDimMetrics.daylightKelvin
        case .warm: NightDimMetrics.warmKelvin
        case .amber: NightDimMetrics.amberKelvin
        case .night: NightDimMetrics.nightKelvin
        }
    }

    public var dimPercent: Int {
        switch self {
        case .daylight: NightDimMetrics.daylightDimPercent
        case .warm: NightDimMetrics.warmDimPercent
        case .amber: NightDimMetrics.amberDimPercent
        case .night: NightDimMetrics.nightDimPercent
        }
    }
}

/// Deterministic sRGB tint and opacity payload computed from Kelvin warmth and extra dim percentage.
public struct NightDimOverlayTint: Equatable, Sendable {
    public let red: Double
    public let green: Double
    public let blue: Double
    public let alpha: Double
    public let dimAlpha: Double
    public let warmthAlpha: Double
    public let warmthFraction: Double

    public init(
        red: Double,
        green: Double,
        blue: Double,
        alpha: Double,
        dimAlpha: Double,
        warmthAlpha: Double,
        warmthFraction: Double
    ) {
        self.red = red
        self.green = green
        self.blue = blue
        self.alpha = alpha
        self.dimAlpha = dimAlpha
        self.warmthAlpha = warmthAlpha
        self.warmthFraction = warmthFraction
    }
}

/// Immutable state snapshot observed by `AppModel` and tests.
public struct NightDimSnapshot: Equatable, Sendable {
    public let isEnabled: Bool
    public let warmthKelvin: Int
    public let dimPercent: Int
    public let statusText: String
    public let tint: NightDimOverlayTint

    public init(
        isEnabled: Bool,
        warmthKelvin: Int,
        dimPercent: Int,
        statusText: String,
        tint: NightDimOverlayTint
    ) {
        self.isEnabled = isEnabled
        self.warmthKelvin = warmthKelvin
        self.dimPercent = dimPercent
        self.statusText = statusText
        self.tint = tint
    }
}

/// Platform driver seam for applying and removing multi-screen click-through night overlays.
@MainActor
public protocol NightDimDriver: AnyObject {
    var overlayCount: Int { get }
    var isActive: Bool { get }
    func apply(tint: NightDimOverlayTint)
    func removeAll()
}

/// Pure Swift `@MainActor` state machine and amber/dim tint calculator for Night Warmth & Extra Dim.
@MainActor
public final class NightDimModel {
    public private(set) var isEnabled: Bool
    public private(set) var warmthKelvin: Int
    public private(set) var dimPercent: Int

    public init(
        isEnabled: Bool = false,
        warmthKelvin: Int = NightDimMetrics.defaultKelvin,
        dimPercent: Int = NightDimMetrics.defaultDimPercent
    ) {
        self.isEnabled = isEnabled
        self.warmthKelvin = Self.clampKelvin(warmthKelvin)
        self.dimPercent = Self.clampDimPercent(dimPercent)
    }

    /// Clamps colour temperature strictly to `2700...6500` K.
    public static func clampKelvin(_ value: Int) -> Int {
        min(max(value, NightDimMetrics.minKelvin), NightDimMetrics.maxKelvin)
    }

    /// Clamps extra dim percentage strictly to `0...70` so the display never turns unreadable black.
    public static func clampDimPercent(_ value: Int) -> Int {
        min(max(value, NightDimMetrics.minDimPercent), NightDimMetrics.maxDimPercent)
    }

    /// Deterministic Porter-Duff compositing of amber warmth tint over black extra dim.
    public static func computeTint(warmthKelvin: Int, dimPercent: Int) -> NightDimOverlayTint {
        let clampedKelvin = clampKelvin(warmthKelvin)
        let clampedDim = clampDimPercent(dimPercent)

        let warmthFraction = Double(NightDimMetrics.maxKelvin - clampedKelvin) / NightDimMetrics.kelvinSpan
        let dimAlpha = Double(clampedDim) / NightDimMetrics.percentScale
        let warmthAlpha = warmthFraction * NightDimMetrics.amberMaxTintAlpha
        let rawAlpha = warmthAlpha + dimAlpha * (NightDimMetrics.unitOne - warmthAlpha)
        let effectiveAlpha = min(NightDimMetrics.maxCombinedAlpha, rawAlpha)

        guard rawAlpha > 0 else {
            return NightDimOverlayTint(
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
                dimAlpha: 0,
                warmthAlpha: 0,
                warmthFraction: 0
            )
        }

        let colorWeight = warmthAlpha / rawAlpha
        return NightDimOverlayTint(
            red: NightDimMetrics.amberRed * colorWeight,
            green: NightDimMetrics.amberGreen * colorWeight,
            blue: NightDimMetrics.amberBlue * colorWeight,
            alpha: effectiveAlpha,
            dimAlpha: dimAlpha,
            warmthAlpha: warmthAlpha,
            warmthFraction: warmthFraction
        )
    }

    /// Current deterministic overlay colour and alpha payload.
    public var overlayTint: NightDimOverlayTint {
        Self.computeTint(warmthKelvin: warmthKelvin, dimPercent: dimPercent)
    }

    /// Concise status summary (for example `"Night 2700K · Dim 35%"` or `"Off"`).
    public var statusText: String {
        guard isEnabled else { return "Off" }
        return "\(toneLabel) \(warmthKelvin)K \u{00B7} Dim \(dimPercent)%"
    }

    private var toneLabel: String {
        if warmthKelvin <= NightDimMetrics.nightThresholdKelvin {
            return "Night"
        }
        if warmthKelvin <= NightDimMetrics.amberThresholdKelvin {
            return "Amber"
        }
        if warmthKelvin <= NightDimMetrics.warmThresholdKelvin {
            return "Warm"
        }
        return "Daylight"
    }

    /// Returns an immutable snapshot of the current Night Dim state.
    public func snapshot() -> NightDimSnapshot {
        NightDimSnapshot(
            isEnabled: isEnabled,
            warmthKelvin: warmthKelvin,
            dimPercent: dimPercent,
            statusText: statusText,
            tint: overlayTint
        )
    }

    @discardableResult
    public func toggle() -> Bool {
        isEnabled.toggle()
        return isEnabled
    }

    public func setEnabled(_ enabled: Bool) {
        isEnabled = enabled
    }

    @discardableResult
    public func setWarmth(kelvin: Int) -> Int {
        warmthKelvin = Self.clampKelvin(kelvin)
        return warmthKelvin
    }

    @discardableResult
    public func setDim(percent: Int) -> Int {
        dimPercent = Self.clampDimPercent(percent)
        return dimPercent
    }

    public func setPreset(_ preset: NightDimPreset) {
        warmthKelvin = Self.clampKelvin(preset.kelvin)
        dimPercent = Self.clampDimPercent(preset.dimPercent)
    }

    @discardableResult
    public func stepDim(by delta: Int) -> Int {
        setDim(percent: dimPercent + delta)
    }

    @discardableResult
    public func stepWarmth(by delta: Int) -> Int {
        setWarmth(kelvin: warmthKelvin + delta)
    }

    /// Resets colour temperature to neutral 6500K, dim to 0%, and disables the overlay.
    public func reset() {
        isEnabled = false
        warmthKelvin = NightDimMetrics.defaultKelvin
        dimPercent = NightDimMetrics.defaultDimPercent
    }
}
