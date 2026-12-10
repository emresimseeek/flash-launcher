import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

/// Platform boundary for scanning open windows, activating a chosen window, and driving the overlay panel.
@MainActor
public protocol VisualSwitcherDriver: AnyObject {
    var isShown: Bool { get }
    var onQueryChanged: (@MainActor (String) -> Void)? { get set }
    var onNavigate: (@MainActor (VisualSwitcherNavAction) -> Void)? { get set }
    var onSelectIndex: (@MainActor (Int) -> Void)? { get set }
    var onActivateSelected: (@MainActor () -> Void)? { get set }
    var onQuickSelect: (@MainActor (Int) -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func scanWindows() -> [VisualWindowCard]
    func activateWindow(_ card: VisualWindowCard) -> Bool
    func showOrUpdate(snapshot: VisualSwitcherSnapshot)
    func hide()
    func tearDown()
}

/// Live macOS driver using `CGWindowListCopyWindowInfo` + `NSWorkspace.runningApplications`.
/// Never prompts for Screen Recording permission and never nags for Accessibility permission;
/// if Accessibility is already granted, also raises the target window via `AXUIElement`.
@MainActor
public final class LiveVisualSwitcherDriver: VisualSwitcherDriver {
    private var overlay: VisualSwitcherOverlayPanel?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool

    /// Exposes the underlying `NSPanel` for zero-resource inspection in tests (`nil` while hidden).
    public var panel: VisualSwitcherOverlayPanel? {
        overlay
    }

    public var isShown: Bool {
        overlay?.isShown == true
    }

    public var onQueryChanged: (@MainActor (String) -> Void)?
    public var onNavigate: (@MainActor (VisualSwitcherNavAction) -> Void)?
    public var onSelectIndex: (@MainActor (Int) -> Void)?
    public var onActivateSelected: (@MainActor () -> Void)?
    public var onQuickSelect: (@MainActor (Int) -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
    }

    /// Scans visible layer-0 application windows without requesting Screen Recording permission.
    public func scanWindows() -> [VisualWindowCard] {
        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        guard let rawList = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[CFString: Any]] else {
            return []
        }

        let selfPID = ProcessInfo.processInfo.processIdentifier
        let frontPID = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1
        var regularAppsByPID: [Int32: NSRunningApplication] = [:]
        for app in NSWorkspace.shared.runningApplications where app.activationPolicy == .regular {
            regularAppsByPID[app.processIdentifier] = app
        }

        let displayRects = Self.cgDisplayRects()
        var cards: [VisualWindowCard] = []
        var markedFrontmost = false

        for entry in rawList {
            guard let layer = entry[kCGWindowLayer] as? Int, layer == 0,
                let pidNumber = entry[kCGWindowOwnerPID] as? NSNumber,
                let windowNumber = entry[kCGWindowNumber] as? NSNumber
            else {
                continue
            }

            let ownerPID = pidNumber.int32Value
            if ownerPID == selfPID {
                continue
            }
            guard let runningApp = regularAppsByPID[ownerPID] else {
                continue
            }

            guard let boundsDict = entry[kCGWindowBounds] as? NSDictionary else {
                continue
            }
            var bounds = CGRect.zero
            guard CGRectMakeWithDictionaryRepresentation(boundsDict as CFDictionary, &bounds) else {
                continue
            }
            guard bounds.width >= VisualSwitcherMetrics.minWindowWidth,
                bounds.height >= VisualSwitcherMetrics.minWindowHeight
            else {
                continue
            }

            let ownerName = (entry[kCGWindowOwnerName] as? String) ?? ""
            let appName = runningApp.localizedName ?? ownerName
            guard !appName.isEmpty else { continue }

            let rawTitle = (entry[kCGWindowName] as? String) ?? ""
            let isOnScreen = (entry[kCGWindowIsOnscreen] as? Bool) ?? true
            let displayIndex = Self.displayIndex(for: bounds, in: displayRects)

            let isFront: Bool
            if ownerPID == frontPID, !markedFrontmost {
                isFront = true
                markedFrontmost = true
            } else {
                isFront = false
            }

            cards.append(
                VisualWindowCard(
                    windowID: windowNumber.uint32Value,
                    ownerPID: ownerPID,
                    appName: appName,
                    bundleID: runningApp.bundleIdentifier,
                    windowTitle: rawTitle,
                    frame: bounds,
                    displayIndex: displayIndex,
                    isOnScreen: isOnScreen,
                    isMinimized: false,
                    isFrontmost: isFront,
                    bundlePath: runningApp.bundleURL?.path(percentEncoded: false)
                )
            )
        }

        return cards
    }

    /// Activates the target application and, when Accessibility is already trusted, raises the exact window.
    public func activateWindow(_ card: VisualWindowCard) -> Bool {
        guard let app = NSRunningApplication(processIdentifier: card.ownerPID) else {
            return false
        }
        if app.isHidden {
            _ = app.unhide()
        }
        let activated = app.activate(options: [])
        if AXIsProcessTrusted() {
            Self.raiseWindowViaAX(card)
        }
        return activated
    }

    public func showOrUpdate(snapshot: VisualSwitcherSnapshot) {
        let panel: VisualSwitcherOverlayPanel
        if let existing = overlay {
            panel = existing
        } else {
            let created = VisualSwitcherOverlayPanel(
                screenFrameProvider: screenFrameProvider,
                ordersOnScreen: ordersOnScreen
            )
            created.onQueryChanged = { [weak self] query in self?.onQueryChanged?(query) }
            created.onNavigate = { [weak self] action in self?.onNavigate?(action) }
            created.onSelectIndex = { [weak self] index in self?.onSelectIndex?(index) }
            created.onActivateSelected = { [weak self] in self?.onActivateSelected?() }
            created.onQuickSelect = { [weak self] digit in self?.onQuickSelect?(digit) }
            created.onClose = { [weak self] in self?.onClose?() }
            overlay = created
            panel = created
        }
        panel.showOrUpdate(snapshot: snapshot)
    }

    public func hide() {
        overlay?.hidePanel()
        overlay?.close()
        overlay = nil
    }

    public func tearDown() {
        hide()
    }

    private static func cgDisplayRects() -> [CGRect] {
        let screens = NSScreen.screens
        guard let primary = screens.first else { return [] }
        let primaryHeight = primary.frame.height
        return screens.map { screen in
            let frame = screen.frame
            let cgY = primaryHeight - (frame.origin.y + frame.height)
            return CGRect(x: frame.origin.x, y: cgY, width: frame.width, height: frame.height)
        }
    }

    private static func displayIndex(for bounds: CGRect, in displayRects: [CGRect]) -> Int {
        guard !displayRects.isEmpty else { return 1 }
        let center = CGPoint(x: bounds.midX, y: bounds.midY)
        if let hit = displayRects.firstIndex(where: { $0.contains(center) }) {
            return hit + 1
        }
        var bestIndex = 0
        var bestArea: CGFloat = 0
        for (idx, rect) in displayRects.enumerated() {
            let intersection = rect.intersection(bounds)
            if !intersection.isNull {
                let area = intersection.width * intersection.height
                if area > bestArea {
                    bestArea = area
                    bestIndex = idx
                }
            }
        }
        return bestIndex + 1
    }

    /// Candidate metadata read from an `AXUIElement` window for deterministic matching against `VisualWindowCard`.
    internal struct AXWindowCandidate: Equatable, Sendable {
        let title: String?
        let frame: CGRect?
        let isMinimized: Bool
    }

    /// Chooses the best-matching `AXUIElement` window index using both frame geometry and title
    /// (avoiding title-only ambiguity when multiple windows share a title or have empty titles).
    internal nonisolated static func selectBestAXWindowIndex(
        card: VisualWindowCard,
        candidates: [AXWindowCandidate]
    ) -> Int? {
        guard !candidates.isEmpty else { return nil }
        let desiredTitle = card.windowTitle.trimmingCharacters(in: .whitespacesAndNewlines)
        let hasValidCardFrame = card.frame.width > 0 && card.frame.height > 0
        let tolerance = VisualSwitcherMetrics.axFrameMatchTolerancePt

        func frameDistance(_ rect: CGRect) -> CGFloat {
            abs(rect.origin.x - card.frame.origin.x)
                + abs(rect.origin.y - card.frame.origin.y)
                + abs(rect.size.width - card.frame.size.width)
                + abs(rect.size.height - card.frame.size.height)
        }

        func frameMatches(_ rect: CGRect) -> Bool {
            guard hasValidCardFrame else { return false }
            return abs(rect.origin.x - card.frame.origin.x) <= tolerance
                && abs(rect.origin.y - card.frame.origin.y) <= tolerance
                && abs(rect.size.width - card.frame.size.width) <= tolerance
                && abs(rect.size.height - card.frame.size.height) <= tolerance
        }

        func titleMatches(_ title: String?) -> Bool {
            guard !desiredTitle.isEmpty, let title else { return false }
            return title.trimmingCharacters(in: .whitespacesAndNewlines) == desiredTitle
        }

        // 1. Exact title + matching frame geometry (strongest disambiguation for duplicate titles).
        var bestBoth: (idx: Int, dist: CGFloat)?
        for (idx, candidate) in candidates.enumerated() {
            if titleMatches(candidate.title), let frame = candidate.frame, frameMatches(frame) {
                let dist = frameDistance(frame)
                if bestBoth == nil || dist < bestBoth!.dist {
                    bestBoth = (idx, dist)
                }
            }
        }
        if let bestBoth { return bestBoth.idx }

        // 2. Frame geometry match within tolerance (works even when window title is empty).
        var bestFrame: (idx: Int, dist: CGFloat)?
        for (idx, candidate) in candidates.enumerated() {
            if let frame = candidate.frame, frameMatches(frame) {
                let dist = frameDistance(frame)
                if bestFrame == nil || dist < bestFrame!.dist {
                    bestFrame = (idx, dist)
                }
            }
        }
        if let bestFrame { return bestFrame.idx }

        // 3. Exact non-empty title match (when a window moved slightly after scan).
        if let titleIndex = candidates.firstIndex(where: { titleMatches($0.title) }) {
            return titleIndex
        }

        // 4. Closest frame distance fallback when card and AX frames are available.
        if hasValidCardFrame {
            var closest: (idx: Int, dist: CGFloat)?
            for (idx, candidate) in candidates.enumerated() {
                guard let frame = candidate.frame else { continue }
                let dist = frameDistance(frame)
                if closest == nil || dist < closest!.dist {
                    closest = (idx, dist)
                }
            }
            if let closest { return closest.idx }
        }

        return 0
    }

    private static func readAXFrame(of window: AXUIElement) -> CGRect? {
        var posRef: CFTypeRef?
        var sizeRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(window, kAXPositionAttribute as CFString, &posRef) == .success,
            AXUIElementCopyAttributeValue(window, kAXSizeAttribute as CFString, &sizeRef) == .success,
            let posRef, let sizeRef,
            CFGetTypeID(posRef) == AXValueGetTypeID(),
            CFGetTypeID(sizeRef) == AXValueGetTypeID()
        else {
            return nil
        }
        let posVal = unsafeDowncast(posRef, to: AXValue.self)
        let sizeVal = unsafeDowncast(sizeRef, to: AXValue.self)
        var point = CGPoint.zero
        var size = CGSize.zero
        guard AXValueGetValue(posVal, .cgPoint, &point), AXValueGetValue(sizeVal, .cgSize, &size) else {
            return nil
        }
        return CGRect(origin: point, size: size)
    }

    private static func raiseWindowViaAX(_ card: VisualWindowCard) {
        let appElement = AXUIElementCreateApplication(card.ownerPID)
        _ = AXUIElementSetMessagingTimeout(appElement, VisualSwitcherMetrics.axMessagingTimeoutSeconds)
        var windowsValue: CFTypeRef?
        let copyResult = AXUIElementCopyAttributeValue(appElement, kAXWindowsAttribute as CFString, &windowsValue)
        guard copyResult == .success, let windows = windowsValue as? [AXUIElement], !windows.isEmpty else {
            return
        }

        let candidates: [AXWindowCandidate] = windows.map { window in
            _ = AXUIElementSetMessagingTimeout(window, VisualSwitcherMetrics.axMessagingTimeoutSeconds)
            var titleRef: CFTypeRef?
            let title: String? =
                if AXUIElementCopyAttributeValue(window, kAXTitleAttribute as CFString, &titleRef) == .success {
                    titleRef as? String
                } else {
                    nil
                }
            let frame = readAXFrame(of: window)
            var minimizedRef: CFTypeRef?
            let minimized: Bool =
                if AXUIElementCopyAttributeValue(window, kAXMinimizedAttribute as CFString, &minimizedRef) == .success,
                    let value = minimizedRef as? Bool
                {
                    value
                } else {
                    false
                }
            return AXWindowCandidate(title: title, frame: frame, isMinimized: minimized)
        }

        guard let targetIndex = selectBestAXWindowIndex(card: card, candidates: candidates) else {
            return
        }
        let targetWindow = windows[targetIndex]
        if candidates[targetIndex].isMinimized {
            _ = AXUIElementSetAttributeValue(targetWindow, kAXMinimizedAttribute as CFString, kCFBooleanFalse)
        }
        _ = AXUIElementSetAttributeValue(targetWindow, kAXMainAttribute as CFString, kCFBooleanTrue)
        _ = AXUIElementPerformAction(targetWindow, kAXRaiseAction as CFString)
    }
}

/// Deterministic headless driver for tests and `--system-runner record` runs.
@MainActor
public final class RecordingVisualSwitcherDriver: VisualSwitcherDriver {
    public var stubWindows: [VisualWindowCard]
    public var activationResult: Bool
    public private(set) var isShown: Bool = false
    public private(set) var scanCount: Int = 0
    public private(set) var showCount: Int = 0
    public private(set) var hideCount: Int = 0
    public private(set) var tearDownCount: Int = 0
    public private(set) var lastSnapshot: VisualSwitcherSnapshot?
    public private(set) var activatedWindows: [VisualWindowCard] = []

    public var onQueryChanged: (@MainActor (String) -> Void)?
    public var onNavigate: (@MainActor (VisualSwitcherNavAction) -> Void)?
    public var onSelectIndex: (@MainActor (Int) -> Void)?
    public var onActivateSelected: (@MainActor () -> Void)?
    public var onQuickSelect: (@MainActor (Int) -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(stubWindows: [VisualWindowCard] = [], activationResult: Bool = true) {
        self.stubWindows = stubWindows
        self.activationResult = activationResult
    }

    public func scanWindows() -> [VisualWindowCard] {
        scanCount += 1
        return stubWindows
    }

    public func activateWindow(_ card: VisualWindowCard) -> Bool {
        activatedWindows.append(card)
        return activationResult
    }

    public func showOrUpdate(snapshot: VisualSwitcherSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func hide() {
        isShown = false
        hideCount += 1
    }

    public func tearDown() {
        isShown = false
        tearDownCount += 1
    }
}
