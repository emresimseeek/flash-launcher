import CoreGraphics
import Foundation

/// Axis-lock mode applied while Shift is held during a ruler drag.
public enum ScreenRulerAxisLock: String, Sendable, Equatable {
    case none
    case horizontal
    case vertical
}

/// Output format produced when copying a Screen Ruler measurement to the clipboard.
public enum ScreenRulerCopyFormat: Sendable, Equatable {
    /// Compact point dimensions (`320×180`).
    case compactDimensions
    /// Point dimensions with units (`320 × 180 pt`).
    case dimensionsPt
    /// Pixel dimensions with backing scale (`640 × 360 px @2x`).
    case dimensionsPx
    /// CSS declaration (`width: 320px; height: 180px;`).
    case css
    /// Swift `CGSize` initializer (`CGSize(width: 320, height: 180)`).
    case swiftCGSize
}

/// Immutable snapshot of one measured span between two screen points.
public struct ScreenRulerMeasurement: Identifiable, Sendable, Equatable {
    public let id: UUID
    public let start: CGPoint
    public let end: CGPoint
    public let scaleFactor: CGFloat
    public let axisLock: ScreenRulerAxisLock

    public init(
        id: UUID = UUID(),
        start: CGPoint,
        end: CGPoint,
        scaleFactor: CGFloat = ScreenRulerMetrics.defaultScaleFactor,
        axisLock: ScreenRulerAxisLock = .none
    ) {
        self.id = id
        self.start = start
        self.end = end
        self.scaleFactor = scaleFactor > 0 ? scaleFactor : ScreenRulerMetrics.defaultScaleFactor
        self.axisLock = axisLock
    }

    public var deltaX: CGFloat { end.x - start.x }
    public var deltaY: CGFloat { end.y - start.y }
    public var widthPt: CGFloat { abs(deltaX) }
    public var heightPt: CGFloat { abs(deltaY) }
    public var diagonalPt: CGFloat { hypot(widthPt, heightPt) }

    public var roundedWidthPt: Int { Int(widthPt.rounded()) }
    public var roundedHeightPt: Int { Int(heightPt.rounded()) }
    public var roundedDiagonalPt: Int { Int(diagonalPt.rounded()) }

    public var widthPx: Int { Int((widthPt * scaleFactor).rounded()) }
    public var heightPx: Int { Int((heightPt * scaleFactor).rounded()) }
    public var diagonalPx: Int { Int((diagonalPt * scaleFactor).rounded()) }

    /// Axis-aligned bounding rectangle of the measurement.
    public var rect: CGRect {
        CGRect(
            x: min(start.x, end.x),
            y: min(start.y, end.y),
            width: widthPt,
            height: heightPt
        )
    }

    /// Angle from `start` to `end` in degrees normalized to `[0, 360)`.
    public var angleDegrees: Double {
        if deltaX == 0 && deltaY == 0 {
            return 0
        }
        let raw = atan2(Double(deltaY), Double(deltaX)) * ScreenRulerMetrics.radiansToDegrees
        let normalized = raw < 0 ? raw + ScreenRulerMetrics.fullCircleDegrees : raw
        let rounded =
            (normalized * ScreenRulerMetrics.angleRoundFactor).rounded()
            / ScreenRulerMetrics.angleRoundFactor
        return rounded >= ScreenRulerMetrics.fullCircleDegrees ? 0 : rounded
    }

    /// Simplified integer aspect ratio (`(16, 9)`, `(4, 3)`, `(1, 1)`), or `nil` when either edge is zero.
    public var aspectRatio: (width: Int, height: Int)? {
        let w = roundedWidthPt
        let h = roundedHeightPt
        guard w > 0, h > 0 else { return nil }
        let divisor = Self.gcd(w, h)
        return (w / divisor, h / divisor)
    }

    public var aspectRatioText: String? {
        guard let ratio = aspectRatio else { return nil }
        return "\(ratio.width):\(ratio.height)"
    }

    /// Display label for the display backing scale (`1x`, `2x`, `1.5x`).
    public var scaleLabel: String {
        let rounded = scaleFactor.rounded()
        if abs(scaleFactor - rounded) == 0 {
            return "\(Int(rounded))x"
        }
        return "\(scaleFactor)x"
    }

    public var compactDimensionsText: String {
        "\(roundedWidthPt)\u{00D7}\(roundedHeightPt)"
    }

    public var ptSummary: String {
        "\(roundedWidthPt) \u{00D7} \(roundedHeightPt) pt"
    }

    public var pxSummary: String {
        "\(widthPx) \u{00D7} \(heightPx) px @\(scaleLabel)"
    }

    public var cssSummary: String {
        "width: \(roundedWidthPt)px; height: \(roundedHeightPt)px;"
    }

    public var swiftCGSizeSummary: String {
        "CGSize(width: \(roundedWidthPt), height: \(roundedHeightPt))"
    }

    public var angleText: String {
        let whole = angleDegrees.rounded()
        if abs(angleDegrees - whole) == 0 {
            return "\(Int(whole))\u{00B0}"
        }
        return String(format: "%.1f\u{00B0}", angleDegrees)
    }

    public var detailSummary: String {
        var parts = ["Diag \(roundedDiagonalPt) pt", angleText]
        if let ratio = aspectRatioText {
            parts.append(ratio)
        }
        switch axisLock {
        case .none: break
        case .horizontal: parts.append("H-lock")
        case .vertical: parts.append("V-lock")
        }
        return parts.joined(separator: " \u{00B7} ")
    }

    public func formatted(_ format: ScreenRulerCopyFormat) -> String {
        switch format {
        case .compactDimensions: compactDimensionsText
        case .dimensionsPt: ptSummary
        case .dimensionsPx: pxSummary
        case .css: cssSummary
        case .swiftCGSize: swiftCGSizeSummary
        }
    }

    /// Greatest common divisor for positive integers.
    public static func gcd(_ a: Int, _ b: Int) -> Int {
        var x = abs(a)
        var y = abs(b)
        while y != 0 {
            let remainder = x % y
            x = y
            y = remainder
        }
        return max(x, Int(ScreenRulerMetrics.defaultScaleFactor))
    }

    /// Constrains `rawEnd` horizontally or vertically relative to `start` when Shift is held.
    public static func applyAxisLock(
        from start: CGPoint,
        to rawEnd: CGPoint,
        shiftHeld: Bool
    ) -> (point: CGPoint, lock: ScreenRulerAxisLock) {
        guard shiftHeld else {
            return (rawEnd, .none)
        }
        let dx = abs(rawEnd.x - start.x)
        let dy = abs(rawEnd.y - start.y)
        if dx >= dy {
            return (CGPoint(x: rawEnd.x, y: start.y), .horizontal)
        }
        return (CGPoint(x: start.x, y: rawEnd.y), .vertical)
    }
}

/// Pure Swift state machine for the interactive Screen Ruler overlay.
public struct ScreenRulerModel: Sendable, Equatable {
    public let maxSaved: Int
    public var scaleFactor: CGFloat
    public private(set) var cursorPoint: CGPoint = .zero
    public private(set) var isShiftHeld = false
    public private(set) var isDragging = false
    public private(set) var activeStart: CGPoint?
    public private(set) var activeRawEnd: CGPoint?
    public private(set) var savedMeasurements: [ScreenRulerMeasurement] = []

    public init(
        scaleFactor: CGFloat = ScreenRulerMetrics.defaultScaleFactor,
        maxSaved: Int = ScreenRulerMetrics.maxSavedMeasurements
    ) {
        self.scaleFactor = scaleFactor > 0 ? scaleFactor : ScreenRulerMetrics.defaultScaleFactor
        self.maxSaved = max(maxSaved, 0)
    }

    /// In-progress measurement while the user drags, or `nil` when idle.
    public var activeMeasurement: ScreenRulerMeasurement? {
        guard isDragging, let start = activeStart, let rawEnd = activeRawEnd else {
            return nil
        }
        let resolved = ScreenRulerMeasurement.applyAxisLock(
            from: start,
            to: rawEnd,
            shiftHeld: isShiftHeld
        )
        return ScreenRulerMeasurement(
            start: start,
            end: resolved.point,
            scaleFactor: scaleFactor,
            axisLock: resolved.lock
        )
    }

    /// Active drag measurement if dragging, otherwise the most recently completed measurement.
    public var currentMeasurement: ScreenRulerMeasurement? {
        activeMeasurement ?? savedMeasurements.first
    }

    public mutating func updateCursor(_ point: CGPoint, shiftHeld: Bool) {
        cursorPoint = point
        isShiftHeld = shiftHeld
    }

    public mutating func beginDrag(at point: CGPoint, shiftHeld: Bool) {
        cursorPoint = point
        isShiftHeld = shiftHeld
        isDragging = true
        activeStart = point
        activeRawEnd = point
    }

    public mutating func updateDrag(to point: CGPoint, shiftHeld: Bool) {
        cursorPoint = point
        isShiftHeld = shiftHeld
        if !isDragging {
            isDragging = true
            activeStart = point
        }
        activeRawEnd = point
    }

    public mutating func setShiftHeld(_ shiftHeld: Bool) {
        isShiftHeld = shiftHeld
    }

    /// Finishes the current drag and stores the measurement if it exceeds the minimum threshold.
    @discardableResult
    public mutating func endDrag(at point: CGPoint, shiftHeld: Bool) -> ScreenRulerMeasurement? {
        cursorPoint = point
        isShiftHeld = shiftHeld
        guard isDragging, let start = activeStart else {
            isDragging = false
            activeStart = nil
            activeRawEnd = nil
            return nil
        }
        let resolved = ScreenRulerMeasurement.applyAxisLock(
            from: start,
            to: point,
            shiftHeld: shiftHeld
        )
        let measurement = ScreenRulerMeasurement(
            start: start,
            end: resolved.point,
            scaleFactor: scaleFactor,
            axisLock: resolved.lock
        )
        isDragging = false
        activeStart = nil
        activeRawEnd = nil

        guard measurement.diagonalPt >= ScreenRulerMetrics.minDragDistance else {
            return nil
        }
        if maxSaved > 0 {
            savedMeasurements.insert(measurement, at: 0)
            if savedMeasurements.count > maxSaved {
                savedMeasurements.removeLast(savedMeasurements.count - maxSaved)
            }
        }
        return measurement
    }

    public mutating func clearSaved() {
        savedMeasurements.removeAll()
    }

    public mutating func reset() {
        isDragging = false
        activeStart = nil
        activeRawEnd = nil
        isShiftHeld = false
        savedMeasurements.removeAll()
    }
}
