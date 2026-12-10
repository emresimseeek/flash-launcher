import CoreGraphics
import Foundation

/// Annotation drawing tool.
public enum DrawTool: String, Equatable, Sendable, CaseIterable {
    case freehand
    case arrow
    case rectangle
    case highlight

    /// Concise title shown in the toolbar and status summary.
    public var title: String {
        switch self {
        case .freehand: "Pen"
        case .arrow: "Arrow"
        case .rectangle: "Box"
        case .highlight: "Highlight"
        }
    }
}

/// Four studio annotation ink colours.
public enum DrawInk: String, Equatable, Sendable, CaseIterable {
    case champagne
    case amber
    case crimson
    case emerald

    /// Human-readable ink name shown in the summary line.
    public var title: String {
        switch self {
        case .champagne: "Champagne"
        case .amber: "Amber"
        case .crimson: "Crimson"
        case .emerald: "Emerald"
        }
    }
}

/// One completed or in-progress annotation stroke in global AppKit screen coordinates.
public struct DrawStroke: Equatable, Sendable {
    public let tool: DrawTool
    public let ink: DrawInk
    public let thicknessPt: CGFloat
    public var points: [CGPoint]

    public init(tool: DrawTool, ink: DrawInk, thicknessPt: CGFloat, points: [CGPoint]) {
        self.tool = tool
        self.ink = ink
        self.thicknessPt = thicknessPt
        self.points = points
    }

    public var startPoint: CGPoint? { points.first }
    public var endPoint: CGPoint? { points.last }

    /// Axis-aligned bounding rectangle between `startPoint` and `endPoint` (handles reversed drags).
    public var shapeRect: CGRect {
        guard let start = startPoint, let end = endPoint else { return .zero }
        return CGRect(
            x: min(start.x, end.x),
            y: min(start.y, end.y),
            width: abs(end.x - start.x),
            height: abs(end.y - start.y)
        )
    }
}

/// Computed geometry of an arrow's tip and two symmetrical wing endpoints.
public struct ArrowHeadWings: Equatable, Sendable {
    public let tip: CGPoint
    public let leftWing: CGPoint
    public let rightWing: CGPoint

    public init(tip: CGPoint, leftWing: CGPoint, rightWing: CGPoint) {
        self.tip = tip
        self.leftWing = leftWing
        self.rightWing = rightWing
    }
}

/// Immutable state snapshot pushed to the transparent annotation panels and `AppModel`.
public struct ScreenDrawSnapshot: Equatable, Sendable {
    public let isActive: Bool
    public let tool: DrawTool
    public let ink: DrawInk
    public let thicknessPt: CGFloat
    public let strokes: [DrawStroke]
    public let activeStroke: DrawStroke?

    public init(
        isActive: Bool,
        tool: DrawTool,
        ink: DrawInk,
        thicknessPt: CGFloat,
        strokes: [DrawStroke],
        activeStroke: DrawStroke?
    ) {
        self.isActive = isActive
        self.tool = tool
        self.ink = ink
        self.thicknessPt = thicknessPt
        self.strokes = strokes
        self.activeStroke = activeStroke
    }
}

/// Platform driver seam for multi-screen annotation canvases and the floating top-center toolbar.
@MainActor
public protocol ScreenDrawDriver: AnyObject {
    var isActive: Bool { get }
    var overlayCount: Int { get }
    var onBeginStroke: (@MainActor (CGPoint) -> Void)? { get set }
    var onContinueStroke: (@MainActor (CGPoint) -> Void)? { get set }
    var onEndStroke: (@MainActor (CGPoint) -> Void)? { get set }
    var onSelectTool: (@MainActor (DrawTool) -> Void)? { get set }
    var onSelectInk: (@MainActor (DrawInk) -> Void)? { get set }
    var onAdjustThickness: (@MainActor (CGFloat) -> Void)? { get set }
    var onUndo: (@MainActor () -> Void)? { get set }
    var onClear: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func showOrUpdate(snapshot: ScreenDrawSnapshot)
    func tearDown()
}

/// Pure Swift live screen annotation engine with arrowhead geometry, undo/clear, strict thickness
/// clamping (`2...12 pt`), and memory caps (`200` strokes / `2,000` points per stroke).
@MainActor
public final class ScreenDrawModel {
    public private(set) var isActive = false
    public private(set) var tool: DrawTool = .freehand
    public private(set) var ink: DrawInk = .champagne
    public private(set) var thicknessPt: CGFloat = ScreenDrawMetrics.defaultThicknessPt
    public private(set) var strokes: [DrawStroke] = []
    public private(set) var activeStroke: DrawStroke?

    public init() {}

    /// Concise status summary (e.g. `"Screen Draw · Arrow · Amber · 4pt · 3 strokes"`).
    public var summaryText: String {
        guard isActive else {
            return "Screen Draw \u{00B7} Off"
        }
        let widthInt = Int(thicknessPt.rounded())
        let strokeWord = strokes.count == 1 ? "stroke" : "strokes"
        let parts = [
            "Screen Draw",
            tool.title,
            ink.title,
            "\(widthInt)pt",
            "\(strokes.count) \(strokeWord)",
        ]
        return parts.joined(separator: " \u{00B7} ")
    }

    /// Clamps stroke thickness strictly into `2...12 pt`.
    public static func clampThickness(_ value: CGFloat) -> CGFloat {
        guard value.isFinite else { return ScreenDrawMetrics.defaultThicknessPt }
        return min(
            max(value, ScreenDrawMetrics.minThicknessPt),
            ScreenDrawMetrics.maxThicknessPt
        )
    }

    /// Computes symmetrical arrowhead wing coordinates pointing from `start` to `end`.
    /// Returns `nil` when `start` and `end` are effectively coincident.
    public static func computeArrowHead(
        from start: CGPoint,
        to end: CGPoint,
        thicknessPt: CGFloat
    ) -> ArrowHeadWings? {
        guard start.x.isFinite, start.y.isFinite, end.x.isFinite, end.y.isFinite else {
            return nil
        }
        let dx = Double(end.x - start.x)
        let dy = Double(end.y - start.y)
        let length = hypot(dx, dy)
        guard length >= ScreenDrawMetrics.minArrowVectorLength else {
            return nil
        }
        let angle = atan2(dy, dx)
        let clampedThickness = clampThickness(thicknessPt)
        let headLength = Double(
            ScreenDrawMetrics.arrowHeadBaseLength
                + clampedThickness * ScreenDrawMetrics.arrowHeadThicknessFactor
        )
        let leftAngle = angle + Double.pi - ScreenDrawMetrics.arrowWingAngleRadians
        let rightAngle = angle + Double.pi + ScreenDrawMetrics.arrowWingAngleRadians
        let leftWing = CGPoint(
            x: end.x + CGFloat(cos(leftAngle) * headLength),
            y: end.y + CGFloat(sin(leftAngle) * headLength)
        )
        let rightWing = CGPoint(
            x: end.x + CGFloat(cos(rightAngle) * headLength),
            y: end.y + CGFloat(sin(rightAngle) * headLength)
        )
        return ArrowHeadWings(tip: end, leftWing: leftWing, rightWing: rightWing)
    }

    /// Computes top-center toolbar frame inside a screen's local bounds.
    public static func toolbarFrame(in bounds: NSRect) -> NSRect {
        let width = min(ScreenDrawMetrics.toolbarWidth, bounds.width - ScreenDrawMetrics.toolbarPadX)
        let height = ScreenDrawMetrics.toolbarHeight
        let x = ((bounds.width - width) / ScreenDrawMetrics.halfDivisor).rounded()
        let y = (bounds.height - height - ScreenDrawMetrics.toolbarTopMargin).rounded()
        return NSRect(x: x, y: y, width: width.rounded(), height: height)
    }

    /// Produces an immutable snapshot of current drawing state.
    public func snapshot() -> ScreenDrawSnapshot {
        ScreenDrawSnapshot(
            isActive: isActive,
            tool: tool,
            ink: ink,
            thicknessPt: thicknessPt,
            strokes: strokes,
            activeStroke: activeStroke
        )
    }

    /// Activates or deactivates annotation mode; deactivating immediately wipes the canvas.
    public func setActive(_ active: Bool) {
        isActive = active
        if !active {
            clear()
        }
    }

    /// Selects a specific drawing tool.
    public func selectTool(_ newTool: DrawTool) {
        tool = newTool
    }

    /// Cycles through `.freehand -> .arrow -> .rectangle -> .highlight -> .freehand`.
    @discardableResult
    public func cycleTool() -> DrawTool {
        let all = DrawTool.allCases
        let nextIndex = ((all.firstIndex(of: tool) ?? 0) + 1) % all.count
        tool = all[nextIndex]
        return tool
    }

    /// Selects a specific studio ink colour.
    public func selectInk(_ newInk: DrawInk) {
        ink = newInk
    }

    /// Cycles through `.champagne -> .amber -> .crimson -> .emerald -> .champagne`.
    @discardableResult
    public func cycleInk() -> DrawInk {
        let all = DrawInk.allCases
        let nextIndex = ((all.firstIndex(of: ink) ?? 0) + 1) % all.count
        ink = all[nextIndex]
        return ink
    }

    /// Adjusts stroke thickness by `delta` clamped strictly to `2...12 pt`.
    @discardableResult
    public func adjustThickness(delta: CGFloat) -> CGFloat {
        thicknessPt = Self.clampThickness(thicknessPt + delta)
        return thicknessPt
    }

    /// Sets stroke thickness explicitly clamped strictly to `2...12 pt`.
    @discardableResult
    public func setThickness(_ value: CGFloat) -> CGFloat {
        thicknessPt = Self.clampThickness(value)
        return thicknessPt
    }

    /// Starts a new stroke at global coordinate `point` (supports negative multi-monitor coordinates).
    public func beginStroke(at point: CGPoint) {
        guard isActive, point.x.isFinite, point.y.isFinite else { return }
        activeStroke = DrawStroke(
            tool: tool,
            ink: ink,
            thicknessPt: thicknessPt,
            points: [point]
        )
    }

    /// Extends the active stroke to `point`, enforcing the `2,000`-point cap for freehand/highlight.
    public func continueStroke(to point: CGPoint) {
        guard isActive, var current = activeStroke, point.x.isFinite, point.y.isFinite else {
            return
        }
        switch current.tool {
        case .arrow, .rectangle:
            if let start = current.points.first {
                current.points = [start, point]
            } else {
                current.points = [point]
            }
        case .freehand, .highlight:
            if current.points.count < ScreenDrawMetrics.maxPointsPerStroke {
                current.points.append(point)
            }
        }
        activeStroke = current
    }

    /// Commits the active stroke to `strokes`, enforcing the `200`-stroke cap.
    public func endStroke(at point: CGPoint? = nil) {
        if let point {
            continueStroke(to: point)
        }
        guard let finished = activeStroke else { return }
        activeStroke = nil
        if strokes.count >= ScreenDrawMetrics.maxStrokes {
            strokes.removeFirst()
        }
        strokes.append(finished)
    }

    /// Removes the active stroke (if in progress) or the most recently committed stroke.
    @discardableResult
    public func undo() -> Bool {
        if activeStroke != nil {
            activeStroke = nil
            return true
        }
        guard !strokes.isEmpty else { return false }
        strokes.removeLast()
        return true
    }

    /// Clears every stroke from the canvas immediately.
    public func clear() {
        activeStroke = nil
        strokes.removeAll(keepingCapacity: false)
    }
}
