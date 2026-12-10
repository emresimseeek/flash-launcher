import AppKit
import CoreBluetooth
import Foundation
import IOBluetooth
import IOKit

/// Live driver owning lazy `BluetoothHudOverlayPanel` and on-demand `IOBluetooth` + `IOKit`
/// battery lookup. Holds `panel == nil`, zero timers, zero background scans, and zero CPU while hidden.
@MainActor
public final class LiveBluetoothHudDriver: BluetoothHudDriver {
    public private(set) var panel: BluetoothHudOverlayPanel?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let usesSystemBluetooth: Bool

    public var onSelectFilter: (@MainActor (BluetoothHudFilter) -> Void)?
    public var onToggleConnection: (@MainActor (String, Bool) -> Void)?
    public var onRefresh: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        usesSystemBluetooth: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.usesSystemBluetooth = usesSystemBluetooth
    }

    public func showOrUpdate(snapshot: BluetoothHudSnapshot) {
        guard snapshot.isShown else {
            hide()
            return
        }
        ensurePanel().showOrUpdate(snapshot: snapshot)
    }

    public func hide() {
        panel?.tearDown()
        panel = nil
    }

    public func refreshDevices() -> (radioState: BluetoothHudRadioState, devices: [BluetoothDeviceInfo]) {
        guard usesSystemBluetooth else {
            return (.ready, [])
        }
        let auth = CBManager.authorization
        if auth == .denied || auth == .restricted {
            return (.permissionDenied, [])
        }
        guard let host = IOBluetoothHostController.default() else {
            return (.unavailable, [])
        }
        guard host.powerState == kBluetoothHCIPowerStateON else {
            return (.poweredOff, [])
        }

        let batteryMap = Self.readIOKitBatteryPercentages()
        let rawDevices = (IOBluetoothDevice.pairedDevices() as? [IOBluetoothDevice]) ?? []
        var mapped: [BluetoothDeviceInfo] = []
        mapped.reserveCapacity(rawDevices.count)

        for dev in rawDevices {
            guard let addr = dev.addressString, !addr.isEmpty else { continue }
            let name = dev.nameOrAddress ?? addr
            let kind = BluetoothHudModel.classifyKind(
                classMajor: UInt32(dev.deviceClassMajor),
                classMinor: UInt32(dev.deviceClassMinor),
                name: name
            )
            let normAddr = BluetoothHudModel.normalizeAddress(addr)
            let battery = batteryMap.byAddress[normAddr] ?? batteryMap.byProduct[name.lowercased()]
            mapped.append(
                BluetoothDeviceInfo(
                    id: addr,
                    displayName: name,
                    kind: kind,
                    isConnected: dev.isConnected(),
                    isPaired: true,
                    batteryPercent: battery
                )
            )
        }
        return (.ready, mapped)
    }

    public func connect(deviceID: String) -> Bool {
        guard usesSystemBluetooth else { return true }
        guard let dev = IOBluetoothDevice(addressString: deviceID) else { return false }
        let ret = dev.openConnection()
        return ret == kIOReturnSuccess || dev.isConnected()
    }

    public func disconnect(deviceID: String) -> Bool {
        guard usesSystemBluetooth else { return true }
        guard let dev = IOBluetoothDevice(addressString: deviceID) else { return false }
        let ret = dev.closeConnection()
        return ret == kIOReturnSuccess || !dev.isConnected()
    }

    public func tearDown() {
        hide()
    }

    private func ensurePanel() -> BluetoothHudOverlayPanel {
        if let panel {
            return panel
        }
        let created = BluetoothHudOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onSelectFilter = { [weak self] filter in self?.onSelectFilter?(filter) }
        created.onToggleConnection = { [weak self] id, connect in self?.onToggleConnection?(id, connect) }
        created.onRefresh = { [weak self] in self?.onRefresh?() }
        created.onClose = { [weak self] in self?.onClose?() }
        panel = created
        return created
    }

    /// Reads live Bluetooth peripheral battery percentages from IOKit HID event services on demand.
    private static func readIOKitBatteryPercentages() -> (byAddress: [String: Int], byProduct: [String: Int]) {
        var byAddress: [String: Int] = [:]
        var byProduct: [String: Int] = [:]
        guard let matching = IOServiceMatching("AppleDeviceManagementHIDEventService") else {
            return (byAddress, byProduct)
        }
        var iterator: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, matching, &iterator) == KERN_SUCCESS else {
            return (byAddress, byProduct)
        }
        defer { IOObjectRelease(iterator) }

        var service = IOIteratorNext(iterator)
        while service != 0 {
            defer {
                IOObjectRelease(service)
                service = IOIteratorNext(iterator)
            }
            var rawProps: Unmanaged<CFMutableDictionary>?
            guard IORegistryEntryCreateCFProperties(service, &rawProps, kCFAllocatorDefault, 0) == KERN_SUCCESS,
                let dict = rawProps?.takeRetainedValue() as? [String: Any],
                let rawPercent = dict["BatteryPercent"] as? Int,
                let clamped = BluetoothHudModel.clampBattery(rawPercent)
            else {
                continue
            }
            if let addr = dict["DeviceAddress"] as? String, !addr.isEmpty {
                byAddress[BluetoothHudModel.normalizeAddress(addr)] = clamped
            }
            if let product = dict["Product"] as? String, !product.isEmpty {
                byProduct[product.lowercased()] = clamped
            }
        }
        return (byAddress, byProduct)
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites.
/// Never touches real IOBluetooth or IOKit hardware.
@MainActor
public final class RecordingBluetoothHudDriver: BluetoothHudDriver {
    public private(set) var isShown = false
    public private(set) var refreshCount = 0
    public private(set) var updateCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var connectCalls: [String] = []
    public private(set) var disconnectCalls: [String] = []
    public private(set) var lastSnapshot: BluetoothHudSnapshot?

    public var seededRadioState: BluetoothHudRadioState = .ready
    public var seededDevices: [BluetoothDeviceInfo] = []
    public var connectSucceeds = true
    public var disconnectSucceeds = true

    public var onSelectFilter: (@MainActor (BluetoothHudFilter) -> Void)?
    public var onToggleConnection: (@MainActor (String, Bool) -> Void)?
    public var onRefresh: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(seededDevices: [BluetoothDeviceInfo] = []) {
        self.seededDevices = seededDevices
    }

    public func showOrUpdate(snapshot: BluetoothHudSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        isShown = snapshot.isShown
    }

    public func hide() {
        isShown = false
    }

    public func refreshDevices() -> (radioState: BluetoothHudRadioState, devices: [BluetoothDeviceInfo]) {
        refreshCount += 1
        return (seededRadioState, seededDevices)
    }

    public func connect(deviceID: String) -> Bool {
        connectCalls.append(deviceID)
        if connectSucceeds, let idx = seededDevices.firstIndex(where: { $0.id == deviceID }) {
            seededDevices[idx].isConnected = true
        }
        return connectSucceeds
    }

    public func disconnect(deviceID: String) -> Bool {
        disconnectCalls.append(deviceID)
        if disconnectSucceeds, let idx = seededDevices.firstIndex(where: { $0.id == deviceID }) {
            seededDevices[idx].isConnected = false
        }
        return disconnectSucceeds
    }

    public func tearDown() {
        isShown = false
        tearDownCount += 1
    }
}
