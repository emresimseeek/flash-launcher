import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Bluetooth Audio Quick-Connect & Battery HUD controller stored on `model`.
    public var bluetoothHud: BluetoothHudController? {
        get { model.bluetoothHud }
        set { model.bluetoothHud = newValue }
    }

    /// Wires Bluetooth Audio Quick-Connect & Battery HUD into `AppDelegate` with zero idle scanning.
    func wireBluetoothHud(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any BluetoothHudDriver
        if isRecordMode {
            driver = RecordingBluetoothHudDriver()
        } else {
            driver = LiveBluetoothHudDriver()
        }
        let hud = BluetoothHudController(
            driver: driver,
            log: services.log
        )
        hud.onStateChange = { [weak self] snapshot in
            self?.model.isBluetoothHudVisible = snapshot.isShown
            self?.model.bluetoothHudSummary = self?.bluetoothHud?.summaryText ?? BluetoothHudModel().summaryText
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                self?.probe.write(
                    "bt_hud shown=\(shownFlag) total=\(snapshot.totalCount) connected=\(snapshot.connectedCount) lowBattery=\(snapshot.lowBatteryCount)"
                )
            }
        }
        hud.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        bluetoothHud = hud
        model.isBluetoothHudVisible = hud.isShown
        model.bluetoothHudSummary = hud.summaryText
    }

    /// Toggles the Bluetooth Audio Quick-Connect & Battery HUD visibility.
    public func toggleBluetoothHud() {
        _ = bluetoothHud?.toggle()
    }

    /// Triggers an on-demand refresh of paired Bluetooth devices and battery levels.
    public func refreshBluetoothHud() {
        bluetoothHud?.refresh()
    }

    /// Tears down the floating HUD panel and clears references on app shutdown.
    func shutdownBluetoothHud() {
        bluetoothHud?.shutdown()
        bluetoothHud = nil
        model.isBluetoothHudVisible = false
        model.bluetoothHudSummary = BluetoothHudModel().summaryText
    }
}
