import Foundation

/// Coordinates `BluetoothHudModel` and `BluetoothHudDriver` with strictly on-demand refresh
/// (zero scanning while hidden) and privacy-safe logging (logs `shown`, `total`, `connected`,
/// and `lowBattery` counts only; never device names or MAC addresses).
@MainActor
public final class BluetoothHudController {
    public let model: BluetoothHudModel
    private let driver: any BluetoothHudDriver
    private let log: LogSink?

    /// Invoked whenever visibility, filter, radio state, or connected devices change.
    public var onStateChange: (@MainActor (BluetoothHudSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner (never contains device names or addresses).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: BluetoothHudModel = BluetoothHudModel(),
        driver: any BluetoothHudDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.log = log

        driver.onSelectFilter = { [weak self] filter in self?.selectFilter(filter) }
        driver.onToggleConnection = { [weak self] id, connect in
            _ = self?.toggleConnection(deviceID: id, connect: connect)
        }
        driver.onRefresh = { [weak self] in self?.refresh() }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the Bluetooth Audio Quick-Connect & Battery HUD visibility.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Shows the HUD and performs one on-demand refresh of paired devices and battery levels.
    public func show() {
        let reading = driver.refreshDevices()
        model.update(radioState: reading.radioState, devices: reading.devices)
        let snap = model.snapshot(isShown: true)
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
    }

    /// Hides and destroys the HUD panel immediately (zero idle windows, zero scanning).
    public func hide() {
        driver.hide()
        let snap = model.snapshot(isShown: false)
        logState(snap)
        onStateChange?(snap)
    }

    /// Refreshes paired Bluetooth devices and IOKit battery percentages on demand.
    public func refresh() {
        let reading = driver.refreshDevices()
        model.update(radioState: reading.radioState, devices: reading.devices)
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
    }

    /// Switches the active filter tab (`All`, `Audio`, `Connected`).
    public func selectFilter(_ filter: BluetoothHudFilter) {
        model.setFilter(filter)
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        onStateChange?(snap)
    }

    /// Connects or disconnects one paired Bluetooth device by ID and refreshes HUD state.
    @discardableResult
    public func toggleConnection(deviceID: String, connect: Bool) -> Bool {
        let ok = connect ? driver.connect(deviceID: deviceID) : driver.disconnect(deviceID: deviceID)
        if ok {
            model.setConnectionState(deviceID: deviceID, connected: connect)
        }
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        if ok {
            onStatus?(connect ? "Bluetooth device connected" : "Bluetooth device disconnected")
        } else {
            onStatus?(connect ? "Could not connect Bluetooth device" : "Could not disconnect Bluetooth device")
        }
        return ok
    }

    /// Destroys the HUD panel and clears all callbacks cleanly on app shutdown.
    public func shutdown() {
        driver.onSelectFilter = nil
        driver.onToggleConnection = nil
        driver.onRefresh = nil
        driver.onClose = nil
        driver.tearDown()
        onStateChange = nil
        onStatus = nil
    }

    private func logState(_ snap: BluetoothHudSnapshot) {
        let shownFlag = snap.isShown ? 1 : 0
        log?.write(
            .info,
            "bt_hud shown=\(shownFlag) total=\(snap.totalCount) connected=\(snap.connectedCount) lowBattery=\(snap.lowBatteryCount)"
        )
    }
}
