import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Multi-Monitor Display Inspector & Window Teleport controller stored on `model`.
    public var displayInspector: DisplayInspectorController? {
        get { model.displayInspector }
        set { model.displayInspector = newValue }
    }

    /// Wires Multi-Monitor Display Inspector & Window Teleport into `AppDelegate` with zero timers while hidden.
    func wireDisplayInspector(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any DisplayInspectorDriver
        if isRecordMode {
            driver = RecordingDisplayInspectorDriver()
        } else {
            driver = LiveDisplayInspectorDriver()
        }
        let pasteboard = services.pasteboard
        let inspector = DisplayInspectorController(
            driver: driver,
            copyText: { text in
                pasteboard.copy(text)
            },
            log: services.log
        )
        inspector.onStateChange = { [weak self] snapshot in
            self?.model.isDisplayInspectorVisible = snapshot.isShown
            self?.model.displayInspectorSummary = self?.displayInspector?.summaryText ?? "Display Inspector"
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                self?.probe.write("display_inspector shown=\(shownFlag) count=\(snapshot.displays.count)")
            }
        }
        inspector.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        displayInspector = inspector
        model.isDisplayInspectorVisible = inspector.isShown
        model.displayInspectorSummary = inspector.summaryText
    }

    /// Toggles the Display Inspector & Window Teleport HUD visibility.
    public func toggleDisplayInspector() {
        _ = displayInspector?.toggle()
    }

    /// Teleports the active foreground window to the next attached display.
    public func teleportActiveWindowToNextDisplay() {
        _ = displayInspector?.teleportActiveToNextDisplay()
    }

    /// Copies the multi-monitor technical specification report to the clipboard.
    public func copyDisplaySpecs() {
        _ = displayInspector?.copySpecs()
    }

    /// Hides the Display Inspector HUD and releases references cleanly on app shutdown.
    func shutdownDisplayInspector() {
        displayInspector?.shutdown()
        displayInspector = nil
        model.isDisplayInspectorVisible = false
        model.displayInspectorSummary = DisplayInspectorModel().summaryText
    }
}
