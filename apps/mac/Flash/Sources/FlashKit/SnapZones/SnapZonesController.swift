import AppKit
import FlashCore
import Foundation

/// Outcome of applying a Snap Zone frame to the frontmost application window.
public enum SnapZoneApplyOutcome: Equatable, Sendable {
    case placed(CGRect)
    case missingAccessibility
    case noWindow
    case failed(WindowAccessError)
}

/// Window placement seam for `SnapZonesController` so logic tests never touch real Accessibility windows.
@MainActor
public protocol SnapZonesApplying: AnyObject {
    func apply(frame: CGRect, visibleFrame: CGRect, primaryScreenMaxY: CGFloat, targetPID: pid_t)
        -> SnapZoneApplyOutcome
}

/// Live applier reusing Flash's Accessibility `WindowAccess` and `ScreenCoordinates.flipRect`.
@MainActor
public final class WindowAccessSnapZonesApplier: SnapZonesApplying {
    private let access: any WindowAccess
    private let ownPID: pid_t

    public init(
        access: any WindowAccess = SystemWindowAccess(),
        ownPID: pid_t = ProcessInfo.processInfo.processIdentifier
    ) {
        self.access = access
        self.ownPID = ownPID
    }

    public func apply(frame: CGRect, visibleFrame: CGRect, primaryScreenMaxY: CGFloat, targetPID: pid_t)
        -> SnapZoneApplyOutcome
    {
        guard access.isTrusted() else {
            return .missingAccessibility
        }
        guard targetPID > 0, targetPID != ownPID else {
            return .noWindow
        }
        switch access.frontWindow(pid: targetPID, ownPID: ownPID, readTitle: false) {
        case .failure(let error):
            return error == .noWindow ? .noWindow : .failed(error)
        case .success(let window):
            let axRect = ScreenCoordinates.flipRect(frame, primaryMaxY: primaryScreenMaxY)
            switch access.setFrame(axRect, on: window) {
            case .success:
                return .placed(frame)
            case .failure(let error):
                return error == .apiDisabled ? .missingAccessibility : .failed(error)
            }
        }
    }
}

/// Headless recording applier used in logic tests and `--system-runner record` runs.
@MainActor
public final class RecordingSnapZonesApplier: SnapZonesApplying {
    public struct RecordedCall: Equatable, Sendable {
        public let frame: CGRect
        public let visibleFrame: CGRect
        public let primaryScreenMaxY: CGFloat
        public let targetPID: pid_t
    }

    public private(set) var calls: [RecordedCall] = []
    public var nextOutcome: SnapZoneApplyOutcome?

    public init() {}

    public func apply(frame: CGRect, visibleFrame: CGRect, primaryScreenMaxY: CGFloat, targetPID: pid_t)
        -> SnapZoneApplyOutcome
    {
        calls.append(
            RecordedCall(
                frame: frame,
                visibleFrame: visibleFrame,
                primaryScreenMaxY: primaryScreenMaxY,
                targetPID: targetPID
            )
        )
        return nextOutcome ?? .placed(frame)
    }
}

/// Owns the transparent Custom Snap Zones overlay, zone storage, and window placement lifecycle.
/// Allocates zero overlay panel state until shown and cleans up cleanly on dismiss or shutdown.
@MainActor
public final class SnapZonesController {
    public struct DisplayContext: Equatable, Sendable {
        public let visibleFrame: CGRect
        public let primaryScreenMaxY: CGFloat

        public init(visibleFrame: CGRect, primaryScreenMaxY: CGFloat) {
            self.visibleFrame = visibleFrame
            self.primaryScreenMaxY = primaryScreenMaxY
        }
    }

    public private(set) var model: SnapZonesModel
    public private(set) var panel: SnapZonesOverlayPanel?
    public private(set) var isActive = false
    public private(set) var lastCapturedPID: pid_t = 0
    public private(set) var lastOutcome: SnapZoneApplyOutcome?

    private let storage: any SnapZonesStorage
    private let applier: any SnapZonesApplying
    private let ownPID: pid_t

    public var presentPanel: @MainActor (SnapZonesOverlayPanel) -> Void
    public var dismissPanel: @MainActor (SnapZonesOverlayPanel) -> Void
    public var displayProvider: @MainActor () -> DisplayContext
    public var frontPIDProvider: @MainActor () -> pid_t
    /// Optional status callback (never receives window titles or paths).
    public var onStatus: (@MainActor (String) -> Void)?

    public init(
        storage: any SnapZonesStorage = InMemorySnapZonesStorage(),
        applier: any SnapZonesApplying = WindowAccessSnapZonesApplier(),
        ownPID: pid_t = ProcessInfo.processInfo.processIdentifier,
        presentPanel: (@MainActor (SnapZonesOverlayPanel) -> Void)? = nil,
        dismissPanel: (@MainActor (SnapZonesOverlayPanel) -> Void)? = nil,
        displayProvider: (@MainActor () -> DisplayContext)? = nil,
        frontPIDProvider: (@MainActor () -> pid_t)? = nil
    ) {
        self.storage = storage
        self.applier = applier
        self.ownPID = ownPID
        self.model = SnapZonesModel(customZones: storage.loadCustomZones())
        self.presentPanel =
            presentPanel ?? { panel in
                panel.makeKeyAndOrderFront(nil)
                panel.orderFrontRegardless()
            }
        self.dismissPanel = dismissPanel ?? { panel in panel.orderOut(nil) }
        self.displayProvider = displayProvider ?? Self.defaultDisplayContext
        self.frontPIDProvider = frontPIDProvider ?? Self.defaultFrontPID
    }

    public var allZones: [SnapZone] { model.allZones }
    public var customZones: [SnapZone] { model.customZones }

    /// Shows the full-screen Snap Zones preview overlay over the active display's visible frame.
    public func show() {
        let candidatePID = frontPIDProvider()
        if candidatePID > 0, candidatePID != ownPID {
            lastCapturedPID = candidatePID
        }
        let display = displayProvider()
        let active = ensurePanel(frame: display.visibleFrame)
        active.setFrame(display.visibleFrame, display: false)
        active.render(model: model)
        isActive = true
        presentPanel(active)
    }

    /// Dismisses the Snap Zones overlay without moving any window.
    public func dismiss() {
        guard let panel else {
            isActive = false
            return
        }
        isActive = false
        dismissPanel(panel)
    }

    /// Toggles the Snap Zones overlay on or off.
    public func toggle() {
        if isActive {
            dismiss()
        } else {
            show()
        }
    }

    /// Snaps the captured frontmost window into the zone mapped to digit `1...9`, then closes the overlay.
    @discardableResult
    public func selectDigit(_ digit: Int) -> SnapZoneApplyOutcome? {
        guard let zone = model.zone(forShortcut: digit) else { return nil }
        return selectZone(id: zone.id)
    }

    /// Snaps the captured frontmost window into `zoneID`, then closes the overlay.
    @discardableResult
    public func selectZone(id zoneID: String) -> SnapZoneApplyOutcome? {
        guard let zone = model.zone(id: zoneID) else { return nil }
        let display = displayProvider()
        let target = zone.targetFrame(in: display.visibleFrame, gap: model.gap)
        dismiss()
        let pid = resolvedTargetPID()
        let outcome = applier.apply(
            frame: target,
            visibleFrame: display.visibleFrame,
            primaryScreenMaxY: display.primaryScreenMaxY,
            targetPID: pid
        )
        lastOutcome = outcome
        switch outcome {
        case .placed:
            onStatus?("Snapped window")
        case .missingAccessibility:
            onStatus?(WindowAccessError.apiDisabled.statusMessage)
        case .noWindow:
            onStatus?(WindowAccessError.noWindow.statusMessage)
        case .failed(let error):
            onStatus?(error.statusMessage)
        }
        return outcome
    }

    // MARK: Custom Zone CRUD

    @discardableResult
    public func addCustomZone(
        id: String? = nil,
        name: String,
        x: Double,
        y: Double,
        width: Double,
        height: Double
    ) -> SnapZone? {
        guard let added = model.addCustomZone(id: id, name: name, x: x, y: y, width: width, height: height) else {
            return nil
        }
        persistAndRefresh()
        return added
    }

    @discardableResult
    public func updateCustomZone(
        id: String,
        name: String,
        x: Double,
        y: Double,
        width: Double,
        height: Double
    ) -> SnapZone? {
        guard let updated = model.updateCustomZone(id: id, name: name, x: x, y: y, width: width, height: height) else {
            return nil
        }
        persistAndRefresh()
        return updated
    }

    @discardableResult
    public func deleteCustomZone(id: String) -> Bool {
        guard model.deleteCustomZone(id: id) else { return false }
        persistAndRefresh()
        return true
    }

    public func resetCustomZones() {
        model.resetCustomZones()
        persistAndRefresh()
    }

    /// Dismisses the overlay and releases panel callbacks during app shutdown.
    public func shutdown() {
        if let panel {
            dismissPanel(panel)
            panel.releaseCallbacks()
        }
        panel = nil
        isActive = false
        lastCapturedPID = 0
        onStatus = nil
    }

    // MARK: Private

    private func persistAndRefresh() {
        storage.saveCustomZones(model.customZones)
        if isActive {
            panel?.render(model: model)
        }
    }

    private func resolvedTargetPID() -> pid_t {
        if lastCapturedPID > 0, lastCapturedPID != ownPID {
            return lastCapturedPID
        }
        let current = frontPIDProvider()
        return current != ownPID ? current : 0
    }

    private func ensurePanel(frame: NSRect) -> SnapZonesOverlayPanel {
        if let existing = panel {
            return existing
        }
        let created = SnapZonesOverlayPanel(contentRect: frame)
        created.onDismiss = { [weak self] in self?.dismiss() }
        created.onSelectDigit = { [weak self] digit in _ = self?.selectDigit(digit) }
        created.onSelectZone = { [weak self] id in _ = self?.selectZone(id: id) }
        panel = created
        return created
    }

    private static func defaultDisplayContext() -> DisplayContext {
        let screens = NSScreen.screens
        let primaryMaxY = screens.first?.frame.maxY ?? SnapZonesMetrics.fallbackScreenHeight
        let mouse = NSEvent.mouseLocation
        let screen = screens.first { $0.frame.contains(mouse) } ?? NSScreen.main ?? screens.first
        let visible =
            screen?.visibleFrame
            ?? CGRect(
                x: 0,
                y: 0,
                width: SnapZonesMetrics.fallbackScreenWidth,
                height: SnapZonesMetrics.fallbackScreenHeight
            )
        return DisplayContext(visibleFrame: visible, primaryScreenMaxY: primaryMaxY)
    }

    private static func defaultFrontPID() -> pid_t {
        NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0
    }
}
