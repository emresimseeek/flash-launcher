import CoreGraphics
import Foundation

/// Physical monitor orientation derived from pixel dimensions.
public enum DisplayOrientation: String, Equatable, Sendable, CaseIterable {
    /// Width greater than or equal to height.
    case landscape
    /// Height greater than width.
    case portrait

    /// Human-readable label shown in the technical specification report.
    public var label: String {
        switch self {
        case .landscape: "Landscape"
        case .portrait: "Portrait"
        }
    }

    /// Derives orientation from pixel dimensions.
    public static func from(width: Int, height: Int) -> DisplayOrientation {
        height > width ? .portrait : .landscape
    }
}

/// Snapshot of one attached display monitor in top-left virtual desktop coordinates.
public struct DisplayInfo: Equatable, Sendable {
    /// 1-based display index after primary-first sorting.
    public let index: Int
    /// Underlying CoreGraphics display identifier (`CGDirectDisplayID`).
    public let displayID: UInt32
    /// Localized display name shown in the HUD and clipboard technical report (never logged).
    public let name: String
    /// Native mode width in pixels.
    public let pixelWidth: Int
    /// Native mode height in pixels.
    public let pixelHeight: Int
    /// Backing scale percentage (e.g. `200` for Retina 2x, `100` for 1x).
    public let scalePercent: Int
    /// Refresh rate in Hertz (`0` when unavailable).
    public let refreshHz: Int
    /// True when this is the primary display.
    public let isPrimary: Bool
    /// Physical orientation (`.landscape` or `.portrait`).
    public let orientation: DisplayOrientation
    /// Full display bounds in virtual desktop coordinates (supports negative secondary coordinates).
    public let frame: CGRect
    /// Usable visible bounds excluding menu bar and Dock.
    public let visibleFrame: CGRect

    public init(
        index: Int,
        displayID: UInt32 = 0,
        name: String,
        pixelWidth: Int,
        pixelHeight: Int,
        scalePercent: Int,
        refreshHz: Int,
        isPrimary: Bool,
        orientation: DisplayOrientation,
        frame: CGRect,
        visibleFrame: CGRect
    ) {
        self.index = index
        self.displayID = displayID
        self.name = name
        self.pixelWidth = pixelWidth
        self.pixelHeight = pixelHeight
        self.scalePercent = scalePercent
        self.refreshHz = refreshHz
        self.isPrimary = isPrimary
        self.orientation = orientation
        self.frame = frame
        self.visibleFrame = visibleFrame
    }

    /// Returns a copy with an updated 1-based `index`.
    public func withIndex(_ newIndex: Int) -> DisplayInfo {
        DisplayInfo(
            index: newIndex,
            displayID: displayID,
            name: name,
            pixelWidth: pixelWidth,
            pixelHeight: pixelHeight,
            scalePercent: scalePercent,
            refreshHz: refreshHz,
            isPrimary: isPrimary,
            orientation: orientation,
            frame: frame,
            visibleFrame: visibleFrame
        )
    }
}

/// Opaque target window returned by a `DisplayInspectorDriver` for teleporting.
public struct DisplayWindowTarget: Sendable {
    /// Underlying `WindowHandle` when backed by `WindowAccess`.
    public let handle: WindowHandle?
    /// Opaque numeric token for headless test doubles.
    public let token: UInt64
    /// Current window rectangle in the same top-left desktop space as `DisplayInfo.frame`.
    public let frame: CGRect

    public init(handle: WindowHandle? = nil, token: UInt64 = 0, frame: CGRect) {
        self.handle = handle
        self.token = token
        self.frame = frame
    }
}

/// Result of reading the active foreground window through `DisplayInspectorDriver`.
public enum ActiveWindowLookup: Sendable {
    case window(DisplayWindowTarget)
    case missingAccessibility
    case none
}

/// Result of a window teleport or center request.
public enum DisplayTeleportOutcome: Equatable, Sendable {
    case moved(displayIndex: Int, bounds: CGRect)
    case centered(displayIndex: Int, bounds: CGRect)
    case noDisplays
    case displayNotFound(Int)
    case missingAccessibility
    case noActiveWindow
    case moveFailed

    /// True when the window move succeeded.
    public var isSuccess: Bool {
        switch self {
        case .moved, .centered: true
        case .noDisplays, .displayNotFound, .missingAccessibility, .noActiveWindow, .moveFailed: false
        }
    }

    /// Concise user-facing status line (never contains display names or window titles).
    public var statusMessage: String {
        switch self {
        case .moved(let index, _):
            "Moved window to Display \(index)"
        case .centered(let index, _):
            "Centered window on Display \(index)"
        case .noDisplays:
            "No displays detected"
        case .displayNotFound(let index):
            "Display \(index) not found"
        case .missingAccessibility:
            "Accessibility access is needed to move windows"
        case .noActiveWindow:
            "No active window to move"
        case .moveFailed:
            "Could not move active window"
        }
    }
}

/// Immutable state snapshot pushed to the HUD overlay and `AppModel`.
public struct DisplayInspectorSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let displays: [DisplayInfo]
    public let statusMessage: String?

    public init(isShown: Bool, displays: [DisplayInfo], statusMessage: String? = nil) {
        self.isShown = isShown
        self.displays = displays
        self.statusMessage = statusMessage
    }
}

/// Platform seam for enumerating displays, rendering the HUD panel, and moving the active window.
@MainActor
public protocol DisplayInspectorDriver: AnyObject {
    var isShown: Bool { get }
    var onNextDisplay: (@MainActor () -> Void)? { get set }
    var onCenterOnDisplay: (@MainActor (Int) -> Void)? { get set }
    var onCopySpecs: (@MainActor () -> Void)? { get set }
    var onRefresh: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func enumerateDisplays() -> [DisplayInfo]
    func show(snapshot: DisplayInspectorSnapshot)
    func update(snapshot: DisplayInspectorSnapshot)
    func hide()
    func activeWindow() -> ActiveWindowLookup
    func moveWindow(_ target: DisplayWindowTarget, to bounds: CGRect) -> Bool
}

/// Pure Swift multi-monitor inspector, aspect-ratio/scale calculator, and window teleport planner.
@MainActor
public final class DisplayInspectorModel {
    /// Latest sorted snapshot of attached displays (primary first, 1-based indices).
    public private(set) var displays: [DisplayInfo] = []

    public init(displays: [DisplayInfo] = []) {
        self.displays = Self.sortDisplays(displays)
    }

    /// Concise menu bar status text without leaking display names.
    public var summaryText: String {
        switch displays.count {
        case 0:
            return "Display Inspector"
        case 1:
            return "1 Display"
        default:
            return "\(displays.count) Displays"
        }
    }

    /// Replaces `displays` with a primary-first sorted snapshot.
    @discardableResult
    public func updateDisplays(_ raw: [DisplayInfo]) -> [DisplayInfo] {
        displays = Self.sortDisplays(raw)
        return displays
    }

    /// Produces an immutable snapshot for the HUD panel and menu bar model.
    public func snapshot(isShown: Bool, statusMessage: String? = nil) -> DisplayInspectorSnapshot {
        DisplayInspectorSnapshot(isShown: isShown, displays: displays, statusMessage: statusMessage)
    }

    /// Computes a clean GCD-reduced aspect ratio (`"16:9"`, `"16:10"`, `"21:9"`, `"3:2"`, `"9:16"`).
    public static func computeAspectRatio(width: Int, height: Int) -> String {
        guard width > 0, height > 0 else {
            return "0:0"
        }
        let ratio = Double(width) / Double(height)
        if abs(ratio - DisplayInspectorMetrics.ultrawideTargetRatio) < DisplayInspectorMetrics.ultrawideTolerance {
            return "21:9"
        }
        let divisor = gcd(width, height)
        let rw = width / divisor
        let rh = height / divisor
        if rw == 8 && rh == 5 {
            return "16:10"
        }
        if rw > DisplayInspectorMetrics.maxCleanAspectComponent
            || rh > DisplayInspectorMetrics.maxCleanAspectComponent,
            abs(ratio - DisplayInspectorMetrics.notchedMacAspectCenter)
                < DisplayInspectorMetrics.notchedMacAspectTolerance
        {
            return "16:10"
        }
        return "\(rw):\(rh)"
    }

    /// Converts an AppKit `backingScaleFactor` into a rounded integer percentage (e.g. `2.0 -> 200`).
    public static func computeScalePercent(backingScaleFactor: CGFloat) -> Int {
        guard backingScaleFactor.isFinite, backingScaleFactor > 0 else {
            return DisplayInspectorMetrics.defaultScalePercent
        }
        return Int((Double(backingScaleFactor) * DisplayInspectorMetrics.scalePercentBase).rounded())
    }

    /// Sorts displays with Primary first, then left-to-right and top-to-bottom, assigning 1-based indices.
    public static func sortDisplays(_ raw: [DisplayInfo]) -> [DisplayInfo] {
        let ordered = raw.sorted { lhs, rhs in
            if lhs.isPrimary != rhs.isPrimary {
                return lhs.isPrimary
            }
            if lhs.frame.minX != rhs.frame.minX {
                return lhs.frame.minX < rhs.frame.minX
            }
            if lhs.frame.minY != rhs.frame.minY {
                return lhs.frame.minY < rhs.frame.minY
            }
            if lhs.displayID != rhs.displayID {
                return lhs.displayID < rhs.displayID
            }
            return lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
        }
        return ordered.enumerated().map { offset, display in
            display.withIndex(offset + 1)
        }
    }

    /// Formats one concise display summary line
    /// (e.g. `"Display 1 (Primary) · 3024x1964 · 16:10 · 120 Hz · 200%"`).
    public static func formatDisplayLine(_ display: DisplayInfo) -> String {
        let primaryTag = display.isPrimary ? " (Primary)" : ""
        let aspect = computeAspectRatio(width: display.pixelWidth, height: display.pixelHeight)
        let hz = display.refreshHz > 0 ? "\(display.refreshHz) Hz" : "-- Hz"
        let res = "\(display.pixelWidth)x\(display.pixelHeight)"
        let parts = ["Display \(display.index)\(primaryTag)", res, aspect, hz, "\(display.scalePercent)%"]
        return parts.joined(separator: " \u{00B7} ")
    }

    /// Formats the compact spec subtitle rendered inside a HUD card.
    public static func formatCardSpecLine(_ display: DisplayInfo) -> String {
        let aspect = computeAspectRatio(width: display.pixelWidth, height: display.pixelHeight)
        let hz = display.refreshHz > 0 ? "\(display.refreshHz) Hz" : "-- Hz"
        let res = "\(display.pixelWidth)x\(display.pixelHeight)"
        let orient = display.orientation.label
        return "\(res) \u{00B7} \(aspect) \u{00B7} \(hz) \u{00B7} \(display.scalePercent)% \u{00B7} \(orient)"
    }

    /// Formats a multi-monitor technical specification report for clipboard copy (never logged).
    public static func formatTechnicalReport(_ displays: [DisplayInfo]) -> String {
        var lines: [String] = []
        lines.append("Flash Display Inspector Report (\(displays.count) display(s))")
        for display in displays {
            lines.append(formatDisplayLine(display))
            let fx = Int(display.frame.origin.x.rounded())
            let fy = Int(display.frame.origin.y.rounded())
            let fw = Int(display.frame.width.rounded())
            let fh = Int(display.frame.height.rounded())
            let vx = Int(display.visibleFrame.origin.x.rounded())
            let vy = Int(display.visibleFrame.origin.y.rounded())
            let vw = Int(display.visibleFrame.width.rounded())
            let vh = Int(display.visibleFrame.height.rounded())
            let displayName = display.name.isEmpty ? "Display \(display.index)" : display.name
            let frameText = "(\(fx), \(fy), \(fw)x\(fh))"
            let visibleText = "(\(vx), \(vy), \(vw)x\(vh))"
            let detail = [
                "  Name: \(displayName)",
                "Orientation: \(display.orientation.label)",
                "Frame: \(frameText)",
                "Visible: \(visibleText)",
            ].joined(separator: " | ")
            lines.append(detail)
        }
        return lines.joined(separator: "\n") + "\n"
    }

    /// Finds the 0-based index of the display containing the center of `windowFrame`, defaulting to `0`.
    public static func findContainingDisplayIndex(displays: [DisplayInfo], windowFrame: CGRect) -> Int {
        guard !displays.isEmpty else { return -1 }
        let cx = windowFrame.midX
        let cy = windowFrame.midY
        for (index, display) in displays.enumerated() {
            let bounds = display.frame
            if cx >= bounds.minX && cx < bounds.maxX && cy >= bounds.minY && cy < bounds.maxY {
                return index
            }
        }
        return 0
    }

    /// Returns the wrap-around next 0-based display index for `windowFrame`, or `nil` when no displays exist.
    public static func nextDisplayIndex(displays: [DisplayInfo], windowFrame: CGRect) -> Int? {
        guard !displays.isEmpty else { return nil }
        let current = findContainingDisplayIndex(displays: displays, windowFrame: windowFrame)
        return (current + 1) % displays.count
    }

    /// Centers `windowFrame` inside `targetVisibleFrame`, clamping dimensions so it never overflows
    /// the visible work area and safely preserving negative secondary-monitor coordinates.
    public static func computeCenteredBounds(windowFrame: CGRect, targetVisibleFrame: CGRect) -> CGRect {
        let maxW = max(DisplayInspectorMetrics.minWindowWidth, targetVisibleFrame.width)
        let maxH = max(DisplayInspectorMetrics.minWindowHeight, targetVisibleFrame.height)
        let rawW =
            (windowFrame.width.isFinite && windowFrame.width > 0)
            ? windowFrame.width
            : (maxW / DisplayInspectorMetrics.halfWindowDivisor)
        let rawH =
            (windowFrame.height.isFinite && windowFrame.height > 0)
            ? windowFrame.height
            : (maxH / DisplayInspectorMetrics.halfWindowDivisor)
        let width = min(max(rawW, DisplayInspectorMetrics.minWindowWidth), maxW).rounded()
        let height = min(max(rawH, DisplayInspectorMetrics.minWindowHeight), maxH).rounded()
        let centeredX =
            targetVisibleFrame.minX + ((targetVisibleFrame.width - width) / DisplayInspectorMetrics.halfWindowDivisor)
        let centeredY =
            targetVisibleFrame.minY
            + ((targetVisibleFrame.height - height) / DisplayInspectorMetrics.halfWindowDivisor)
        let maxOriginX = max(targetVisibleFrame.minX, targetVisibleFrame.maxX - width)
        let maxOriginY = max(targetVisibleFrame.minY, targetVisibleFrame.maxY - height)
        let x = min(max(centeredX.rounded(), targetVisibleFrame.minX), maxOriginX)
        let y = min(max(centeredY.rounded(), targetVisibleFrame.minY), maxOriginY)
        return CGRect(x: x, y: y, width: width, height: height)
    }

    /// Computes the next wrap-around display and centered target bounds for `windowFrame`.
    public static func computeNextDisplayTarget(
        displays: [DisplayInfo],
        windowFrame: CGRect
    ) -> (targetDisplay: DisplayInfo, targetBounds: CGRect)? {
        guard let nextIdx = nextDisplayIndex(displays: displays, windowFrame: windowFrame) else {
            return nil
        }
        let target = displays[nextIdx]
        return (target, computeCenteredBounds(windowFrame: windowFrame, targetVisibleFrame: target.visibleFrame))
    }

    /// Computes the centered HUD frame inside an AppKit screen `visibleFrame`.
    public static func hudFrame(in visibleFrame: NSRect) -> NSRect {
        let width = min(
            DisplayInspectorMetrics.hudWidth,
            max(visibleFrame.width - DisplayInspectorMetrics.screenMargin, DisplayInspectorMetrics.minHudWidth)
        )
        let height = min(
            DisplayInspectorMetrics.hudHeight,
            max(visibleFrame.height - DisplayInspectorMetrics.screenMargin, DisplayInspectorMetrics.minHudHeight)
        )
        let x =
            (visibleFrame.minX + ((visibleFrame.width - width) / DisplayInspectorMetrics.halfDivisor)).rounded()
        let y =
            (visibleFrame.minY + ((visibleFrame.height - height) / DisplayInspectorMetrics.halfDivisor)).rounded()
        return NSRect(x: x, y: y, width: width.rounded(), height: height.rounded())
    }

    private static func gcd(_ a: Int, _ b: Int) -> Int {
        var x = abs(a)
        var y = abs(b)
        while y != 0 {
            let remainder = x % y
            x = y
            y = remainder
        }
        return max(1, x)
    }
}
