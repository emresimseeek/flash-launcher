import Foundation

/// Visual ring styles for Presentation Cursor Spotlight.
public enum CursorSpotlightStyle: String, CaseIterable, Equatable, Sendable {
    case champagneRing
    case amberHalo
    case crimsonPointer

    /// Short display label used in status lines (`Champagne`, `Amber`, `Crimson`).
    public var label: String {
        switch self {
        case .champagneRing: "Champagne"
        case .amberHalo: "Amber"
        case .crimsonPointer: "Crimson"
        }
    }

    /// Full menu item title.
    public var title: String {
        switch self {
        case .champagneRing: "Champagne Ring"
        case .amberHalo: "Amber Halo"
        case .crimsonPointer: "Crimson Pointer"
        }
    }

    /// Next style in the cycle (`champagneRing -> amberHalo -> crimsonPointer -> champagneRing`).
    public var next: CursorSpotlightStyle {
        switch self {
        case .champagneRing: .amberHalo
        case .amberHalo: .crimsonPointer
        case .crimsonPointer: .champagneRing
        }
    }
}

/// Immutable state snapshot observed by `AppModel` and tests.
public struct CursorSpotlightSnapshot: Equatable, Sendable {
    public let isEnabled: Bool
    public let radius: CGFloat
    public let style: CursorSpotlightStyle
    public let summaryText: String

    public init(
        isEnabled: Bool,
        radius: CGFloat,
        style: CursorSpotlightStyle,
        summaryText: String
    ) {
        self.isEnabled = isEnabled
        self.radius = radius
        self.style = style
        self.summaryText = summaryText
    }
}

/// Platform driver seam for rendering and tracking the click-through presentation spotlight ring.
@MainActor
public protocol CursorSpotlightOverlayDriver: AnyObject {
    var isShown: Bool { get }
    var isTracking: Bool { get }
    var currentFrame: NSRect { get }
    func showOrUpdate(radius: CGFloat, style: CursorSpotlightStyle, around point: NSPoint)
    func hide()
}

/// Pure Swift `@MainActor` state machine, style cycle, and multi-screen bounds calculator for Cursor Spotlight.
@MainActor
public final class CursorSpotlightModel {
    public private(set) var isEnabled: Bool
    public private(set) var radius: CGFloat
    public private(set) var style: CursorSpotlightStyle

    public init(
        isEnabled: Bool = false,
        radius: CGFloat = CursorSpotlightMetrics.defaultRadius,
        style: CursorSpotlightStyle = .champagneRing
    ) {
        self.isEnabled = isEnabled
        self.radius = Self.clampRadius(radius)
        self.style = style
    }

    /// Clamps spotlight ring radius strictly to `24...120` pt (returning default for non-finite values).
    public static func clampRadius(_ value: CGFloat) -> CGFloat {
        guard value.isFinite else { return CursorSpotlightMetrics.defaultRadius }
        return min(max(value.rounded(), CursorSpotlightMetrics.minRadius), CursorSpotlightMetrics.maxRadius)
    }

    /// Computes the centered overlay panel rectangle around `point`, safely supporting negative multi-monitor coordinates.
    public static func bounds(around point: NSPoint, radius: CGFloat) -> NSRect {
        let clamped = clampRadius(radius)
        let padding = CursorSpotlightMetrics.ringStrokeWidth + CursorSpotlightMetrics.outerHaloPadding
        let extent = (clamped + padding) * CursorSpotlightMetrics.diameterMultiplier
        let half = extent / CursorSpotlightMetrics.halfDivisor
        let safeX = point.x.isFinite ? point.x : 0
        let safeY = point.y.isFinite ? point.y : 0
        return NSRect(
            x: (safeX - half).rounded(),
            y: (safeY - half).rounded(),
            width: extent,
            height: extent
        )
    }

    /// Concise status summary (for example `"Cursor Spotlight · 44pt · Champagne"` or `"Cursor Spotlight · Off"`).
    public var summaryText: String {
        guard isEnabled else {
            return "Cursor Spotlight \u{00B7} Off"
        }
        let radiusInt = Int(radius.rounded())
        return "Cursor Spotlight \u{00B7} \(radiusInt)pt \u{00B7} \(style.label)"
    }

    /// Returns an immutable snapshot of the current Cursor Spotlight state.
    public func snapshot() -> CursorSpotlightSnapshot {
        CursorSpotlightSnapshot(
            isEnabled: isEnabled,
            radius: radius,
            style: style,
            summaryText: summaryText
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
    public func cycleStyle() -> CursorSpotlightStyle {
        style = style.next
        return style
    }

    public func setStyle(_ newStyle: CursorSpotlightStyle) {
        style = newStyle
    }

    @discardableResult
    public func setRadius(_ value: CGFloat) -> CGFloat {
        radius = Self.clampRadius(value)
        return radius
    }

    @discardableResult
    public func adjustRadius(delta: CGFloat) -> CGFloat {
        setRadius(radius + delta)
    }
}
