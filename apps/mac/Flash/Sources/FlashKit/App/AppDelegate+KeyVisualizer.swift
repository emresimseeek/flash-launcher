import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Privacy-First Keystroke & Shortcut Visualizer HUD controller stored on `model`.
    public var keyVisualizer: KeyVisualizerController? {
        get { model.keyVisualizer }
        set { model.keyVisualizer = newValue }
    }

    /// Wires Privacy-First Keystroke Visualizer HUD into `AppDelegate` (default off; zero monitors/timers while off).
    func wireKeyVisualizer(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any KeyVisualizerDriver
        if isRecordMode {
            driver = RecordingKeyVisualizerDriver()
        } else {
            // The password auditor's query field is a plain text field, so secure input never covers it.
            driver = LiveKeyVisualizerDriver(ownFieldIsSensitive: { [weak controller] in
                controller?.session.scope == .passwordAudit
            })
        }
        let visualizer = KeyVisualizerController(
            driver: driver,
            log: services.log
        )
        visualizer.onStateChange = { [weak self] snapshot in
            self?.model.isKeyVisualizerEnabled = snapshot.isEnabled
            self?.model.keyVisualizerMode = snapshot.mode
            self?.model.keyVisualizerSummary = self?.keyVisualizer?.summaryText ?? "Key HUD \u{00B7} Off"
            if isRecordMode {
                let enabledFlag = snapshot.isEnabled ? 1 : 0
                let modeRaw = snapshot.mode.rawValue
                let count = snapshot.capsules.count
                self?.probe.write("key_visualizer enabled=\(enabledFlag) mode=\(modeRaw) capsules=\(count)")
            }
        }
        visualizer.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        keyVisualizer = visualizer
        model.isKeyVisualizerEnabled = visualizer.isEnabled
        model.keyVisualizerMode = visualizer.mode
        model.keyVisualizerSummary = visualizer.summaryText
    }

    /// Toggles the Privacy-First Keystroke & Shortcut Visualizer HUD on or off.
    public func toggleKeyVisualizer() {
        _ = keyVisualizer?.toggle()
    }

    /// Switches the Keystroke Visualizer mode between `Shortcuts Only` and `All Keys`.
    public func toggleKeyVisualizerMode() {
        _ = keyVisualizer?.toggleMode()
    }

    /// Removes all keyboard monitors, invalidates timers, hides HUD, and clears RAM state on app shutdown.
    func shutdownKeyVisualizer() {
        keyVisualizer?.shutdown()
        keyVisualizer = nil
        model.isKeyVisualizerEnabled = false
        model.keyVisualizerMode = .shortcutsOnly
        model.keyVisualizerSummary = KeyVisualizerModel().summaryText
    }
}
