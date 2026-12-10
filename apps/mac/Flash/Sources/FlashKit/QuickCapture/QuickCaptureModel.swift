import AppKit
import CoreGraphics
import Foundation

/// Active tool inside the Quick Capture screenshot & annotation editor.
public enum QuickCaptureTool: String, CaseIterable, Equatable, Sendable {
    case select
    case pen
    case line
    case arrow
    case rectangle
    case marker
    case text
    case blur

    public var title: String {
        switch self {
        case .select: return "Move / Resize"
        case .pen: return "Pen (1)"
        case .line: return "Line (2)"
        case .arrow: return "Arrow (3)"
        case .rectangle: return "Rectangle (4)"
        case .marker: return "Highlighter (5)"
        case .text: return "Text (6)"
        case .blur: return "Blur / Pixelate (7)"
        }
    }

    public var symbolName: String {
        switch self {
        case .select: return "cursorarrow"
        case .pen: return "pencil.tip"
        case .line: return "line.diagonal"
        case .arrow: return "arrow.up.right"
        case .rectangle: return "rectangle"
        case .marker: return "highlighter"
        case .text: return "textformat"
        case .blur: return "checkerboard.rectangle"
        }
    }

    public static let drawingTools: [QuickCaptureTool] = [
        .pen, .line, .arrow, .rectangle, .marker, .text, .blur,
    ]
}

/// Tokenized ink choices for screenshot annotations.
public enum QuickCaptureInk: String, CaseIterable, Equatable, Sendable {
    case crimson
    case amber
    case emerald
    case sky
    case champagne
    case black

    public var title: String {
        switch self {
        case .crimson: return "Red"
        case .amber: return "Amber"
        case .emerald: return "Green"
        case .sky: return "Blue"
        case .champagne: return "White"
        case .black: return "Black"
        }
    }

    public var nsColor: NSColor {
        switch self {
        case .crimson: return QuickCaptureMetrics.inkCrimson
        case .amber: return QuickCaptureMetrics.inkAmber
        case .emerald: return QuickCaptureMetrics.inkEmerald
        case .sky: return QuickCaptureMetrics.inkSky
        case .champagne: return QuickCaptureMetrics.inkChampagne
        case .black: return QuickCaptureMetrics.inkBlack
        }
    }

    public func next() -> QuickCaptureInk {
        let all = Self.allCases
        guard let idx = all.firstIndex(of: self) else { return .crimson }
        return all[(idx + 1) % all.count]
    }
}

/// One of the 8 resize handles around the active selection rectangle (AppKit coordinates: y grows upward).
public enum QuickCaptureHandle: CaseIterable, Equatable, Sendable {
    case topLeft
    case top
    case topRight
    case right
    case bottomRight
    case bottom
    case bottomLeft
    case left

    public func position(in rect: CGRect) -> CGPoint {
        switch self {
        case .topLeft: return CGPoint(x: rect.minX, y: rect.maxY)
        case .top: return CGPoint(x: rect.midX, y: rect.maxY)
        case .topRight: return CGPoint(x: rect.maxX, y: rect.maxY)
        case .right: return CGPoint(x: rect.maxX, y: rect.midY)
        case .bottomRight: return CGPoint(x: rect.maxX, y: rect.minY)
        case .bottom: return CGPoint(x: rect.midX, y: rect.minY)
        case .bottomLeft: return CGPoint(x: rect.minX, y: rect.minY)
        case .left: return CGPoint(x: rect.minX, y: rect.midY)
        }
    }
}

/// A single immutable annotation stored in display-local coordinates (origin = display bottom-left).
public struct QuickCaptureAnnotation: Equatable, Sendable {
    public enum Kind: Equatable, Sendable {
        case pen([CGPoint])
        case marker([CGPoint])
        case line(start: CGPoint, end: CGPoint)
        case arrow(start: CGPoint, end: CGPoint)
        case rectangle(CGRect)
        case blur(CGRect)
        case text(origin: CGPoint, text: String, fontSize: CGFloat)
    }

    public let kind: Kind
    public let ink: QuickCaptureInk
    public let thickness: CGFloat

    public init(kind: Kind, ink: QuickCaptureInk, thickness: CGFloat) {
        self.kind = kind
        self.ink = ink
        self.thickness = thickness
    }
}

/// Snapshot pushed to overlay views and tests.
public struct QuickCaptureSnapshot: Equatable, Sendable {
    public let isActive: Bool
    public let canvasSize: CGSize
    public let selection: CGRect?
    public let tool: QuickCaptureTool
    public let ink: QuickCaptureInk
    public let thickness: CGFloat
    public let annotations: [QuickCaptureAnnotation]
    public let activeAnnotation: QuickCaptureAnnotation?
    public let canUndo: Bool
    public let canRedo: Bool
    public let showColorPicker: Bool
    public let instantCopy: Bool

    public init(
        isActive: Bool,
        canvasSize: CGSize,
        selection: CGRect?,
        tool: QuickCaptureTool,
        ink: QuickCaptureInk,
        thickness: CGFloat,
        annotations: [QuickCaptureAnnotation],
        activeAnnotation: QuickCaptureAnnotation?,
        canUndo: Bool,
        canRedo: Bool,
        showColorPicker: Bool,
        instantCopy: Bool = false
    ) {
        self.isActive = isActive
        self.canvasSize = canvasSize
        self.selection = selection
        self.tool = tool
        self.ink = ink
        self.thickness = thickness
        self.annotations = annotations
        self.activeAnnotation = activeAnnotation
        self.canUndo = canUndo
        self.canRedo = canRedo
        self.showColorPicker = showColorPicker
        self.instantCopy = instantCopy
    }
}

/// Pure, testable state machine for the Quick Capture screenshot selection & annotation editor.
public final class QuickCaptureModel {
    public private(set) var isActive = false
    public private(set) var instantCopy = false
    public private(set) var canvasSize: CGSize = .zero
    public private(set) var selection: CGRect?
    public private(set) var tool: QuickCaptureTool = .select
    public private(set) var ink: QuickCaptureInk = .crimson
    public private(set) var thickness: CGFloat = QuickCaptureMetrics.defaultThickness
    public private(set) var annotations: [QuickCaptureAnnotation] = []
    public private(set) var redoStack: [QuickCaptureAnnotation] = []
    public private(set) var activeAnnotation: QuickCaptureAnnotation?
    public private(set) var showColorPicker = false

    private var dragOrigin: CGPoint?
    private var activeStrokeStart: CGPoint?

    public init() {}

    public func start(canvasSize: CGSize, instantCopy: Bool = false) {
        self.isActive = true
        self.instantCopy = instantCopy
        self.canvasSize = canvasSize
        self.selection = nil
        self.tool = .select
        self.annotations = []
        self.redoStack = []
        self.activeAnnotation = nil
        self.showColorPicker = false
        self.dragOrigin = nil
        self.activeStrokeStart = nil
    }

    public func stop() {
        isActive = false
        instantCopy = false
        selection = nil
        annotations = []
        redoStack = []
        activeAnnotation = nil
        showColorPicker = false
        dragOrigin = nil
        activeStrokeStart = nil
    }

    // MARK: - Selection Geometry

    public func beginSelection(at point: CGPoint) {
        let clamped = clampPoint(point)
        dragOrigin = clamped
        selection = CGRect(origin: clamped, size: .zero)
        showColorPicker = false
    }

    public func updateSelection(to point: CGPoint) {
        guard let origin = dragOrigin else { return }
        let clamped = clampPoint(point)
        selection = Self.normalizedRect(from: origin, to: clamped)
    }

    public func endSelection() {
        dragOrigin = nil
        guard let rect = selection else { return }
        if rect.width < QuickCaptureMetrics.selectionMinSize || rect.height < QuickCaptureMetrics.selectionMinSize {
            selection = nil
        } else {
            selection = clampRect(rect)
        }
    }

    public func selectFullScreen() {
        guard canvasSize.width > 0, canvasSize.height > 0 else { return }
        selection = CGRect(origin: .zero, size: canvasSize)
        showColorPicker = false
    }

    public func moveSelection(by delta: CGPoint) {
        guard let rect = selection else { return }
        let maxX = max(0, canvasSize.width - rect.width)
        let maxY = max(0, canvasSize.height - rect.height)
        let newOrigin = CGPoint(
            x: min(max(0, rect.origin.x + delta.x), maxX),
            y: min(max(0, rect.origin.y + delta.y), maxY)
        )
        selection = CGRect(origin: newOrigin, size: rect.size)
    }

    public func resizeSelection(handle: QuickCaptureHandle, to point: CGPoint) {
        guard let rect = selection else { return }
        let p = clampPoint(point)
        let minS = QuickCaptureMetrics.selectionMinSize
        var minX = rect.minX
        var maxX = rect.maxX
        var minY = rect.minY
        var maxY = rect.maxY

        switch handle {
        case .topLeft:
            minX = min(p.x, maxX - minS)
            maxY = max(p.y, minY + minS)
        case .top:
            maxY = max(p.y, minY + minS)
        case .topRight:
            maxX = max(p.x, minX + minS)
            maxY = max(p.y, minY + minS)
        case .right:
            maxX = max(p.x, minX + minS)
        case .bottomRight:
            maxX = max(p.x, minX + minS)
            minY = min(p.y, maxY - minS)
        case .bottom:
            minY = min(p.y, maxY - minS)
        case .bottomLeft:
            minX = min(p.x, maxX - minS)
            minY = min(p.y, maxY - minS)
        case .left:
            minX = min(p.x, maxX - minS)
        }

        selection = clampRect(CGRect(x: minX, y: minY, width: maxX - minX, height: maxY - minY))
    }

    public func hitHandle(at point: CGPoint) -> QuickCaptureHandle? {
        guard let rect = selection else { return nil }
        let r = QuickCaptureMetrics.handleHitRadius
        for handle in QuickCaptureHandle.allCases {
            let pos = handle.position(in: rect)
            if hypot(point.x - pos.x, point.y - pos.y) <= r {
                return handle
            }
        }
        return nil
    }

    // MARK: - Tool, Ink, Thickness

    public func selectTool(_ newTool: QuickCaptureTool) {
        if tool == newTool && newTool != .select {
            tool = .select
        } else {
            tool = newTool
        }
        showColorPicker = false
    }

    public func selectInk(_ newInk: QuickCaptureInk) {
        ink = newInk
        showColorPicker = false
    }

    public func toggleColorPicker() {
        showColorPicker.toggle()
    }

    @discardableResult
    public func adjustThickness(delta: CGFloat) -> CGFloat {
        thickness = min(max(thickness + delta, QuickCaptureMetrics.minThickness), QuickCaptureMetrics.maxThickness)
        return thickness
    }

    public var currentTextFontSize: CGFloat {
        QuickCaptureMetrics.textBaseFontSize + (thickness - QuickCaptureMetrics.minThickness)
            * QuickCaptureMetrics.textThicknessFontScale
    }

    // MARK: - Annotations & Undo / Redo

    public func beginAnnotation(at point: CGPoint) {
        guard tool != .select, tool != .text else { return }
        let p = clampPoint(point)
        activeStrokeStart = p
        showColorPicker = false
        switch tool {
        case .pen:
            activeAnnotation = QuickCaptureAnnotation(kind: .pen([p]), ink: ink, thickness: thickness)
        case .marker:
            activeAnnotation = QuickCaptureAnnotation(kind: .marker([p]), ink: ink, thickness: thickness)
        case .line:
            activeAnnotation = QuickCaptureAnnotation(kind: .line(start: p, end: p), ink: ink, thickness: thickness)
        case .arrow:
            activeAnnotation = QuickCaptureAnnotation(kind: .arrow(start: p, end: p), ink: ink, thickness: thickness)
        case .rectangle:
            activeAnnotation = QuickCaptureAnnotation(
                kind: .rectangle(CGRect(origin: p, size: .zero)), ink: ink, thickness: thickness
            )
        case .blur:
            activeAnnotation = QuickCaptureAnnotation(
                kind: .blur(CGRect(origin: p, size: .zero)), ink: ink, thickness: thickness
            )
        case .select, .text:
            break
        }
    }

    public func continueAnnotation(to point: CGPoint, snapAngle: Bool = false) {
        guard let active = activeAnnotation, let start = activeStrokeStart else { return }
        let rawEnd = clampPoint(point)
        let end = snapAngle ? Self.snap45(from: start, to: rawEnd) : rawEnd
        switch active.kind {
        case .pen(var pts):
            if pts.count < QuickCaptureMetrics.maxPointsPerStroke {
                pts.append(rawEnd)
            }
            activeAnnotation = QuickCaptureAnnotation(kind: .pen(pts), ink: active.ink, thickness: active.thickness)
        case .marker(var pts):
            if pts.count < QuickCaptureMetrics.maxPointsPerStroke {
                pts.append(rawEnd)
            }
            activeAnnotation = QuickCaptureAnnotation(kind: .marker(pts), ink: active.ink, thickness: active.thickness)
        case .line:
            activeAnnotation = QuickCaptureAnnotation(
                kind: .line(start: start, end: end), ink: active.ink, thickness: active.thickness
            )
        case .arrow:
            activeAnnotation = QuickCaptureAnnotation(
                kind: .arrow(start: start, end: end), ink: active.ink, thickness: active.thickness
            )
        case .rectangle:
            let r = Self.normalizedRect(from: start, to: rawEnd)
            activeAnnotation = QuickCaptureAnnotation(kind: .rectangle(r), ink: active.ink, thickness: active.thickness)
        case .blur:
            let r = Self.normalizedRect(from: start, to: rawEnd)
            activeAnnotation = QuickCaptureAnnotation(kind: .blur(r), ink: active.ink, thickness: active.thickness)
        case .text:
            break
        }
    }

    public func endAnnotation() {
        defer {
            activeAnnotation = nil
            activeStrokeStart = nil
        }
        guard let active = activeAnnotation else { return }
        guard Self.isMeaningful(active) else { return }
        commitAnnotation(active)
    }

    public func addTextAnnotation(_ rawText: String, at origin: CGPoint) {
        let trimmed = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let clamped = clampPoint(origin)
        let item = QuickCaptureAnnotation(
            kind: .text(origin: clamped, text: trimmed, fontSize: currentTextFontSize),
            ink: ink,
            thickness: thickness
        )
        commitAnnotation(item)
    }

    @discardableResult
    public func undo() -> Bool {
        if activeAnnotation != nil {
            activeAnnotation = nil
            activeStrokeStart = nil
            return true
        }
        guard let last = annotations.popLast() else { return false }
        redoStack.append(last)
        return true
    }

    @discardableResult
    public func redo() -> Bool {
        guard let restored = redoStack.popLast() else { return false }
        annotations.append(restored)
        return true
    }

    public func snapshot() -> QuickCaptureSnapshot {
        QuickCaptureSnapshot(
            isActive: isActive,
            canvasSize: canvasSize,
            selection: selection,
            tool: tool,
            ink: ink,
            thickness: thickness,
            annotations: annotations,
            activeAnnotation: activeAnnotation,
            canUndo: !annotations.isEmpty || activeAnnotation != nil,
            canRedo: !redoStack.isEmpty,
            showColorPicker: showColorPicker,
            instantCopy: instantCopy
        )
    }

    // MARK: - Helpers

    private func commitAnnotation(_ item: QuickCaptureAnnotation) {
        if annotations.count >= QuickCaptureMetrics.maxAnnotations {
            annotations.removeFirst()
        }
        annotations.append(item)
        redoStack.removeAll()
    }

    private func clampPoint(_ p: CGPoint) -> CGPoint {
        CGPoint(
            x: min(max(0, p.x), canvasSize.width),
            y: min(max(0, p.y), canvasSize.height)
        )
    }

    private func clampRect(_ r: CGRect) -> CGRect {
        let x0 = min(max(0, r.minX), canvasSize.width)
        let y0 = min(max(0, r.minY), canvasSize.height)
        let x1 = min(max(x0, r.maxX), canvasSize.width)
        let y1 = min(max(y0, r.maxY), canvasSize.height)
        return CGRect(x: x0, y: y0, width: x1 - x0, height: y1 - y0)
    }

    public static func normalizedRect(from a: CGPoint, to b: CGPoint) -> CGRect {
        CGRect(x: min(a.x, b.x), y: min(a.y, b.y), width: abs(b.x - a.x), height: abs(b.y - a.y))
    }

    public static func snap45(from start: CGPoint, to end: CGPoint) -> CGPoint {
        let dx = end.x - start.x
        let dy = end.y - start.y
        let length = hypot(dx, dy)
        guard length > 0 else { return end }
        let step = CGFloat.pi / 4
        let snapped = (atan2(dy, dx) / step).rounded() * step
        return CGPoint(x: start.x + cos(snapped) * length, y: start.y + sin(snapped) * length)
    }

    private static func isMeaningful(_ annotation: QuickCaptureAnnotation) -> Bool {
        switch annotation.kind {
        case .pen(let pts), .marker(let pts):
            return !pts.isEmpty
        case .line(let a, let b), .arrow(let a, let b):
            return hypot(b.x - a.x, b.y - a.y) >= 2
        case .rectangle(let r), .blur(let r):
            return r.width >= 3 && r.height >= 3
        case .text(_, let text, _):
            return !text.isEmpty
        }
    }
}
