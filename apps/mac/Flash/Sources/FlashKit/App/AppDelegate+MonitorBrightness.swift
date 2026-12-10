import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the External & Per-Display Monitor Brightness HUD controller stored on `model`.
    public var monitorBrightness: MonitorBrightnessController? {
        get { model.monitorBrightness }
        set { model.monitorBrightness = newValue }
    }

    /// Wires Monitor Brightness into `AppDelegate` with zero dimmers/timers while idle at 100%.
    func wireMonitorBrightness(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let usesMemoryStore = paths?.switches.usesMemorySettingsStore == true
        let store: any MonitorBrightnessStore
        if usesMemoryStore || isRecordMode {
            store = MemoryMonitorBrightnessStore()
        } else if let dataFolder = paths?.dataFolder {
            store = FileMonitorBrightnessStore(
                fileURL: dataFolder.appending(path: MonitorBrightnessMetrics.configFileName)
            )
        } else {
            store = MemoryMonitorBrightnessStore()
        }

        let driver: any MonitorBrightnessDriver
        if isRecordMode {
            driver = RecordingMonitorBrightnessDriver()
        } else {
            driver = LiveMonitorBrightnessDriver()
        }

        let brightness = MonitorBrightnessController(
            driver: driver,
            store: store,
            log: services.log
        )
        brightness.onStateChange = { [weak self] snapshot, action in
            self?.model.isMonitorBrightnessVisible = snapshot.isShown
            self?.model.isMonitorBrightnessSynced = snapshot.isSynced
            self?.model.monitorBrightnessSummary =
                self?.monitorBrightness?.summaryText ?? MonitorBrightnessModel().summaryText
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                let syncedFlag = snapshot.isSynced ? 1 : 0
                self?.probe.write(
                    "monitor_brightness shown=\(shownFlag) displays=\(snapshot.displays.count) synced=\(syncedFlag) action=\(action)"
                )
            }
        }
        brightness.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        monitorBrightness = brightness
        model.isMonitorBrightnessVisible = brightness.isShown
        model.isMonitorBrightnessSynced = brightness.model.isSynced
        model.monitorBrightnessSummary = brightness.summaryText
    }

    /// Toggles the Monitor Brightness HUD visibility.
    public func toggleMonitorBrightness() {
        _ = monitorBrightness?.toggle()
    }

    /// Toggles Sync All Displays mode in Monitor Brightness.
    public func toggleMonitorBrightnessSync() {
        monitorBrightness?.toggleSync()
    }

    /// Applies one of the 4 quick Monitor Brightness presets (`Day 100%` .. `Night 35%`).
    public func applyMonitorBrightnessPreset(_ preset: MonitorBrightnessPreset) {
        monitorBrightness?.applyPreset(preset)
    }

    /// Resets all displays to 100% and removes every software dimmer panel.
    public func resetMonitorBrightnessAll() {
        monitorBrightness?.resetAll()
    }

    /// Unconditionally removes all dimmers, tears down HUD panel, and clears references on shutdown.
    func shutdownMonitorBrightness() {
        monitorBrightness?.shutdown()
        monitorBrightness = nil
        model.isMonitorBrightnessVisible = false
        model.isMonitorBrightnessSynced = false
        model.monitorBrightnessSummary = MonitorBrightnessModel().summaryText
    }
}
