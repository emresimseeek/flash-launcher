import Foundation

/// Coordinates `DisplayInspectorModel`, the platform `DisplayInspectorDriver`, and clipboard spec export.
/// Privacy: never logs display names or window titles; logs display counts, resolutions, Hz, and outcomes only.
@MainActor
public final class DisplayInspectorController {
    public let model: DisplayInspectorModel
    private let driver: any DisplayInspectorDriver
    private let copyText: @MainActor (String) -> Void
    private let log: LogSink?

    /// Invoked whenever HUD visibility or the display snapshot changes.
    public var onStateChange: (@MainActor (DisplayInspectorSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner.
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: DisplayInspectorModel = DisplayInspectorModel(),
        driver: any DisplayInspectorDriver,
        copyText: @escaping @MainActor (String) -> Void = { _ in },
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.copyText = copyText
        self.log = log

        driver.onNextDisplay = { [weak self] in _ = self?.teleportActiveToNextDisplay() }
        driver.onCenterOnDisplay = { [weak self] index in _ = self?.centerActiveOnDisplay(index) }
        driver.onCopySpecs = { [weak self] in _ = self?.copySpecs() }
        driver.onRefresh = { [weak self] in _ = self?.refresh(announce: true) }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the Display Inspector & Window Teleport HUD visibility.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Refreshes attached displays and shows the floating HUD.
    public func show() {
        let displays = model.updateDisplays(driver.enumerateDisplays())
        let status = "Display Inspector (\(displays.count))"
        let snap = model.snapshot(isShown: true, statusMessage: status)
        driver.show(snapshot: snap)
        logSnapshot(snap)
        onStateChange?(snap)
        onStatus?(status)
    }

    /// Hides the floating HUD cleanly with zero active timers.
    public func hide() {
        driver.hide()
        let snap = model.snapshot(isShown: false)
        logSnapshot(snap)
        onStateChange?(snap)
    }

    /// Re-enumerates displays and updates the HUD when shown.
    @discardableResult
    public func refresh(announce: Bool = false) -> [DisplayInfo] {
        let displays = model.updateDisplays(driver.enumerateDisplays())
        let message = announce ? "Refreshed \(displays.count) display(s)" : nil
        let snap = model.snapshot(isShown: driver.isShown, statusMessage: message)
        if driver.isShown {
            driver.update(snapshot: snap)
        }
        logSnapshot(snap)
        onStateChange?(snap)
        if let message {
            onStatus?(message)
        }
        return displays
    }

    /// Teleports the active window to the next attached display in wrap-around order, centered inside `visibleFrame`.
    @discardableResult
    public func teleportActiveToNextDisplay() -> DisplayTeleportOutcome {
        let displays = model.updateDisplays(driver.enumerateDisplays())
        guard !displays.isEmpty else {
            return finishTeleport(.noDisplays)
        }
        let targetWindow: DisplayWindowTarget
        switch driver.activeWindow() {
        case .window(let win):
            targetWindow = win
        case .missingAccessibility:
            return finishTeleport(.missingAccessibility)
        case .none:
            return finishTeleport(.noActiveWindow)
        }
        guard
            let plan = DisplayInspectorModel.computeNextDisplayTarget(
                displays: displays,
                windowFrame: targetWindow.frame
            )
        else {
            return finishTeleport(.noDisplays)
        }
        let moved = driver.moveWindow(targetWindow, to: plan.targetBounds)
        let outcome: DisplayTeleportOutcome =
            moved ? .moved(displayIndex: plan.targetDisplay.index, bounds: plan.targetBounds) : .moveFailed
        return finishTeleport(outcome)
    }

    /// Centers the active window inside `visibleFrame` of the specified 1-based display index.
    @discardableResult
    public func centerActiveOnDisplay(_ displayIndex: Int) -> DisplayTeleportOutcome {
        let displays = model.updateDisplays(driver.enumerateDisplays())
        guard let targetDisplay = displays.first(where: { $0.index == displayIndex }) else {
            return finishTeleport(.displayNotFound(displayIndex))
        }
        let targetWindow: DisplayWindowTarget
        switch driver.activeWindow() {
        case .window(let win):
            targetWindow = win
        case .missingAccessibility:
            return finishTeleport(.missingAccessibility)
        case .none:
            return finishTeleport(.noActiveWindow)
        }
        let bounds = DisplayInspectorModel.computeCenteredBounds(
            windowFrame: targetWindow.frame,
            targetVisibleFrame: targetDisplay.visibleFrame
        )
        let moved = driver.moveWindow(targetWindow, to: bounds)
        let outcome: DisplayTeleportOutcome =
            moved ? .centered(displayIndex: targetDisplay.index, bounds: bounds) : .moveFailed
        return finishTeleport(outcome)
    }

    /// Refreshes attached displays and copies the technical multi-monitor report to the clipboard.
    @discardableResult
    public func copySpecs() -> String {
        let displays = model.updateDisplays(driver.enumerateDisplays())
        let report = DisplayInspectorModel.formatTechnicalReport(displays)
        copyText(report)
        let message = "Copied specs for \(displays.count) display(s)"
        let snap = model.snapshot(isShown: driver.isShown, statusMessage: message)
        if driver.isShown {
            driver.update(snapshot: snap)
        }
        log?.write(.info, "display_inspector copy_specs count=\(displays.count)")
        onStateChange?(snap)
        onStatus?(message)
        return report
    }

    /// Hides the HUD and clears all callbacks cleanly on app shutdown.
    public func shutdown() {
        driver.onNextDisplay = nil
        driver.onCenterOnDisplay = nil
        driver.onCopySpecs = nil
        driver.onRefresh = nil
        driver.onClose = nil
        driver.hide()
        onStateChange = nil
        onStatus = nil
    }

    private func finishTeleport(_ outcome: DisplayTeleportOutcome) -> DisplayTeleportOutcome {
        let snap = model.snapshot(isShown: driver.isShown, statusMessage: outcome.statusMessage)
        if driver.isShown {
            driver.update(snapshot: snap)
        }
        let okFlag = outcome.isSuccess ? 1 : 0
        switch outcome {
        case .moved(let idx, _), .centered(let idx, _):
            log?.write(.info, "display_inspector teleport ok=\(okFlag) target=\(idx) count=\(model.displays.count)")
        default:
            log?.write(.info, "display_inspector teleport ok=\(okFlag) count=\(model.displays.count)")
        }
        onStateChange?(snap)
        onStatus?(outcome.statusMessage)
        return outcome
    }

    private func logSnapshot(_ snap: DisplayInspectorSnapshot) {
        let shownFlag = snap.isShown ? 1 : 0
        if let primary = snap.displays.first {
            let mode = "\(primary.pixelWidth)x\(primary.pixelHeight)@\(primary.refreshHz)Hz"
            log?.write(
                .info,
                "display_inspector shown=\(shownFlag) count=\(snap.displays.count) primary=\(mode)"
            )
        } else {
            log?.write(.info, "display_inspector shown=\(shownFlag) count=0")
        }
    }
}
