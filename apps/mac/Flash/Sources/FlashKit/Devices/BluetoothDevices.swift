import CoreBluetooth
import FlashCore
import Foundation
import IOBluetooth

/// Result of reading paired Bluetooth devices and radio state.
public struct BluetoothReadResult: Sendable, Equatable {
    public let status: RadioStatus
    public let records: [BluetoothDeviceRecord]
    public let dropped: Int

    public init(status: RadioStatus, records: [BluetoothDeviceRecord], dropped: Int = 0) {
        self.status = status
        self.records = records
        self.dropped = dropped
    }

    /// Returns a copy of `records` with the matching device marked `.connecting` or `.disconnecting`.
    public func markingPending(address: String, connect: Bool) -> [BluetoothDeviceRecord] {
        records.map { rec in
            guard rec.address == address else { return rec }
            var flags = rec.flags
            flags.remove(.connecting)
            flags.remove(.disconnecting)
            flags.insert(connect ? .connecting : .disconnecting)
            return BluetoothDeviceRecord(
                address: rec.address,
                name: rec.name,
                lastUsedSeconds: rec.lastUsedSeconds,
                classMajor: rec.classMajor,
                classMinor: rec.classMinor,
                flags: flags
            )
        }
    }
}

/// Tracks a monotonic generation per scope visit so async device actions from a prior visit cannot
/// overwrite status or trigger refreshes in a newer visit.
@MainActor
public final class RadioVisitToken {
    public private(set) var current: UInt64 = 0
    public private(set) var isActive = false

    public init() {}

    @discardableResult
    public func beginVisit() -> UInt64 {
        current &+= 1
        isActive = true
        return current
    }

    public func endVisit() {
        current &+= 1
        isActive = false
    }

    public func isCurrent(_ visit: UInt64) -> Bool {
        isActive && current == visit
    }
}

/// Reads paired Bluetooth devices and opens/closes connections.
public protocol BluetoothDevices: Sendable {
    func readDevices() -> BluetoothReadResult
    /// Connects or disconnects `address`; returns `kIOReturnSuccess` (0) on success.
    func setConnection(connect: Bool, address: String) -> Int32
}

/// Live macOS Bluetooth reader/controller backed by CoreBluetooth (authorization) and IOBluetooth.
public struct MacBluetoothDevices: BluetoothDevices {
    public static let maxDevices = 128

    public init() {}

    public func readDevices() -> BluetoothReadResult {
        let auth = CBManager.authorization
        let access: RadioAccess =
            switch auth {
            case .allowedAlways: .allowed
            case .notDetermined: .notDetermined
            case .denied, .restricted: .denied
            @unknown default: .unknown
            }
        if access == .denied {
            return BluetoothReadResult(status: RadioStatus(power: .on, access: .denied), records: [])
        }
        guard let controller = IOBluetoothHostController.default() else {
            return BluetoothReadResult(status: RadioStatus(power: .unavailable, access: access), records: [])
        }
        let power: RadioPower = controller.powerState == kBluetoothHCIPowerStateON ? .on : .off
        if power == .off {
            return BluetoothReadResult(status: RadioStatus(power: .off, access: access), records: [])
        }
        let rawDevices = (IOBluetoothDevice.pairedDevices() as? [IOBluetoothDevice]) ?? []
        var mapped: [BluetoothDeviceRecord] = []
        mapped.reserveCapacity(rawDevices.count)
        for dev in rawDevices {
            guard let addr = dev.addressString, !addr.isEmpty else { continue }
            let name = dev.nameOrAddress ?? addr
            let lastUsed = Int64(dev.recentAccessDate()?.timeIntervalSince1970 ?? 0)
            let flags: BluetoothDeviceFlags = dev.isConnected() ? .connected : []
            mapped.append(
                BluetoothDeviceRecord(
                    address: addr,
                    name: name,
                    lastUsedSeconds: lastUsed,
                    classMajor: UInt32(dev.deviceClassMajor),
                    classMinor: UInt32(dev.deviceClassMinor),
                    flags: flags
                ))
        }
        mapped.sort { lhs, rhs in
            if lhs.lastUsedSeconds != rhs.lastUsedSeconds {
                return lhs.lastUsedSeconds > rhs.lastUsedSeconds
            }
            return lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
        }
        let dropped = max(0, mapped.count - Self.maxDevices)
        let kept = Array(mapped.prefix(Self.maxDevices))
        let postAccess: RadioAccess = CBManager.authorization == .allowedAlways ? .allowed : access
        return BluetoothReadResult(
            status: RadioStatus(power: .on, access: postAccess),
            records: kept,
            dropped: dropped
        )
    }

    public func setConnection(connect: Bool, address: String) -> Int32 {
        guard let dev = IOBluetoothDevice(addressString: address) else {
            return kIOReturnNotFound
        }
        let ret = connect ? dev.openConnection() : dev.closeConnection()
        // Since OS X 10.7, openConnection no longer masks Connection Exists; treat already-connected as success.
        if connect && ret == kIOReturnSuccess || (connect && dev.isConnected()) {
            return kIOReturnSuccess
        }
        return ret
    }
}

/// Deterministic fixture for `--bluetooth-fixture`: never calls CoreBluetooth or IOBluetooth.
public final class FixtureBluetoothDevices: BluetoothDevices, @unchecked Sendable {
    private let lock = NSLock()
    private var records: [BluetoothDeviceRecord]
    private let onRecord: (@Sendable (String) -> Void)?

    public init(onRecord: (@Sendable (String) -> Void)? = nil) {
        self.onRecord = onRecord
        self.records = [
            BluetoothDeviceRecord(
                address: "11-22-33-44-55-66",
                name: "AirPods Pro",
                lastUsedSeconds: 1_700_000_200,
                classMajor: 0x04,
                classMinor: 0x06,
                flags: .connected
            ),
            BluetoothDeviceRecord(
                address: "aa-bb-cc-dd-ee-ff",
                name: "Magic Keyboard",
                lastUsedSeconds: 1_700_000_100,
                classMajor: 0x05,
                classMinor: 0x10,
                flags: []
            ),
        ]
    }

    public func readDevices() -> BluetoothReadResult {
        lock.lock()
        let copy = records
        lock.unlock()
        return BluetoothReadResult(status: RadioStatus(power: .on, access: .allowed), records: copy)
    }

    public func setConnection(connect: Bool, address: String) -> Int32 {
        lock.lock()
        let idx = records.firstIndex { $0.address == address }
        let wasConnected = idx.map { records[$0].flags.contains(.connected) } ?? false
        if let idx {
            let dev = records[idx]
            let newFlags: BluetoothDeviceFlags = connect ? .connected : []
            records[idx] = BluetoothDeviceRecord(
                address: dev.address,
                name: dev.name,
                lastUsedSeconds: dev.lastUsedSeconds,
                classMajor: dev.classMajor,
                classMinor: dev.classMinor,
                flags: newFlags
            )
        }
        lock.unlock()
        let op = connect ? "connect" : "disconnect"
        onRecord?("bluetooth_set \(op) connected_before=\(wasConnected ? 1 : 0)")
        return kIOReturnSuccess
    }
}
