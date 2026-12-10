import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Battery Health, Cycle Count & Charge-Target Alert controller stored on `model`.
    public var batteryHealth: BatteryHealthController? {
        get { model.batteryHealth }
        set { model.batteryHealth = newValue }
    }

    /// Wires Battery Health HUD into `AppDelegate` with zero timers while hidden and target Off.
    func wireBatteryHealth(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let usesMemoryStore = paths?.switches.usesMemorySettingsStore == true
        let store: any BatteryHealthStore
        if usesMemoryStore || isRecordMode {
            store = InMemoryBatteryHealthStore()
        } else if let dataFolder = paths?.dataFolder {
            store = FileBatteryHealthStore(
                fileURL: dataFolder.appending(path: BatteryHealthMetrics.storeFileName)
            )
        } else {
            store = InMemoryBatteryHealthStore()
        }

        let driver: any BatteryHealthDriver
        if isRecordMode {
            driver = RecordingBatteryHealthDriver()
        } else {
            driver = LiveBatteryHealthDriver()
        }

        let hud = BatteryHealthController(
            store: store,
            driver: driver,
            log: services.log
        )
        hud.onStateChange = { [weak self] snapshot in
            self?.model.isBatteryHealthVisible = snapshot.isShown
            self?.model.batteryChargeTarget = snapshot.chargeTarget
            self?.model.batteryHealthSummary = self?.batteryHealth?.summaryText ?? BatteryHealthModel().summaryText
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                let chargingFlag = snapshot.reading.isCharging ? 1 : 0
                let reachedFlag = snapshot.isTargetReached ? 1 : 0
                self?.probe.write(
                    "battery_health shown=\(shownFlag) pct=\(snapshot.reading.currentPercent) charging=\(chargingFlag) target=\(snapshot.chargeTarget.rawValue) reached=\(reachedFlag)"
                )
            }
        }
        hud.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        batteryHealth = hud
        model.isBatteryHealthVisible = hud.isShown
        model.batteryChargeTarget = hud.chargeTarget
        model.batteryHealthSummary = hud.summaryText
    }

    /// Toggles the Battery Health & Charge-Target Alert HUD visibility.
    public func toggleBatteryHealth() {
        _ = batteryHealth?.toggle()
    }

    /// Refreshes battery health telemetry on demand.
    public func refreshBatteryHealth() {
        _ = batteryHealth?.refresh()
    }

    /// Toggles the 80% charge-target unplug reminder on or off.
    public func toggleBatteryTarget80() {
        _ = batteryHealth?.toggleTarget80()
    }

    /// Selects a specific charge-target threshold (`Off / 75% / 80% / 85% / 90%`).
    public func selectBatteryChargeTarget(_ target: BatteryChargeTarget) {
        batteryHealth?.selectChargeTarget(target)
    }

    /// Stops timers, destroys the panel, and clears references on app shutdown.
    func shutdownBatteryHealth() {
        batteryHealth?.shutdown()
        batteryHealth = nil
        model.isBatteryHealthVisible = false
        model.batteryChargeTarget = .off
        model.batteryHealthSummary = BatteryHealthModel().summaryText
    }
}
