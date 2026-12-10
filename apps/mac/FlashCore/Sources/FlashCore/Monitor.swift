import CFlash
import Foundation

/// Flags describing optional fields and power state in `MonitorSample`.
public struct MonitorFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let hasDisk = MonitorFlags(rawValue: UInt32(FLASH_MONITOR_FLAG_HAS_DISK))
    public static let hasBattery = MonitorFlags(rawValue: UInt32(FLASH_MONITOR_FLAG_HAS_BATTERY))
    public static let onPower = MonitorFlags(rawValue: UInt32(FLASH_MONITOR_FLAG_ON_POWER))
    public static let charging = MonitorFlags(rawValue: UInt32(FLASH_MONITOR_FLAG_CHARGING))
    public static let charged = MonitorFlags(rawValue: UInt32(FLASH_MONITOR_FLAG_CHARGED))
}

/// One raw System Monitor sample passed to `Core.setMonitorSample(_:)`.
public struct MonitorSample: Sendable, Equatable {
    public let flags: MonitorFlags
    public let takenAtNs: UInt64
    public let cpuBusyTicks: UInt64
    public let cpuTotalTicks: UInt64
    public let memoryTotalBytes: UInt64
    public let memoryUsedBytes: UInt64
    public let diskTotalBytes: UInt64
    public let diskAvailableBytes: UInt64
    public let netReceivedBytes: UInt64
    public let netSentBytes: UInt64
    public let cpuCount: UInt32
    public let batteryPercent: UInt32
    public let batteryMinutes: Int32
    public let diskName: String

    public init(
        flags: MonitorFlags = [],
        takenAtNs: UInt64,
        cpuBusyTicks: UInt64,
        cpuTotalTicks: UInt64,
        memoryTotalBytes: UInt64,
        memoryUsedBytes: UInt64,
        diskTotalBytes: UInt64 = 0,
        diskAvailableBytes: UInt64 = 0,
        netReceivedBytes: UInt64 = 0,
        netSentBytes: UInt64 = 0,
        cpuCount: UInt32 = 1,
        batteryPercent: UInt32 = 0,
        batteryMinutes: Int32 = -1,
        diskName: String = ""
    ) {
        self.flags = flags
        self.takenAtNs = takenAtNs
        self.cpuBusyTicks = cpuBusyTicks
        self.cpuTotalTicks = cpuTotalTicks
        self.memoryTotalBytes = memoryTotalBytes
        self.memoryUsedBytes = memoryUsedBytes
        self.diskTotalBytes = diskTotalBytes
        self.diskAvailableBytes = diskAvailableBytes
        self.netReceivedBytes = netReceivedBytes
        self.netSentBytes = netSentBytes
        self.cpuCount = cpuCount
        self.batteryPercent = batteryPercent
        self.batteryMinutes = batteryMinutes
        self.diskName = diskName
    }
}

/// Flags on an `IpAddressRecord`.
public struct IpAddressFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let primary = IpAddressFlags(rawValue: UInt32(FLASH_IP_ADDRESS_FLAG_PRIMARY))
    public static let router = IpAddressFlags(rawValue: UInt32(FLASH_IP_ADDRESS_FLAG_ROUTER))
}

/// One IP address or default router record passed to `Core.setIpAddresses(_:)`.
public struct IpAddressRecord: Sendable, Equatable {
    /// Network-byte-order address bytes (4 bytes for IPv4, 16 bytes for IPv6).
    public let address: [UInt8]
    /// Address family: `4` or `6`.
    public let family: UInt32
    public let flags: IpAddressFlags
    public let label: String
    public let interfaceId: String

    public init(
        address: [UInt8],
        family: UInt32,
        flags: IpAddressFlags = [],
        label: String = "",
        interfaceId: String = ""
    ) {
        self.address = address
        self.family = family
        self.flags = flags
        self.label = label
        self.interfaceId = interfaceId
    }
}

/// Radio power state (`FlashRadioPower`).
public enum RadioPower: UInt32, Sendable, Equatable {
    case unknown = 0
    case on = 1
    case off = 2
    case unavailable = 3
}

/// OS permission state (`FlashRadioAccess`).
public enum RadioAccess: UInt32, Sendable, Equatable {
    case unknown = 0
    case allowed = 1
    case notDetermined = 2
    case denied = 3
    case servicesOff = 4
}

/// Combined radio power and OS permission state (`FlashRadioStatus`).
public struct RadioStatus: Sendable, Equatable {
    public let power: RadioPower
    public let access: RadioAccess

    public init(power: RadioPower = .unknown, access: RadioAccess = .unknown) {
        self.power = power
        self.access = access
    }
}

/// Connection flags for a `BluetoothDeviceRecord`.
public struct BluetoothDeviceFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let connected = BluetoothDeviceFlags(rawValue: UInt32(FLASH_BLUETOOTH_DEVICE_FLAG_CONNECTED))
    public static let connecting = BluetoothDeviceFlags(rawValue: UInt32(FLASH_BLUETOOTH_DEVICE_FLAG_CONNECTING))
    public static let disconnecting = BluetoothDeviceFlags(rawValue: UInt32(FLASH_BLUETOOTH_DEVICE_FLAG_DISCONNECTING))
}

/// One paired Bluetooth device passed to `Core.setBluetoothDevices(_:_:)`.
public struct BluetoothDeviceRecord: Sendable, Equatable {
    public let address: String
    public let name: String
    public let lastUsedSeconds: Int64
    public let classMajor: UInt32
    public let classMinor: UInt32
    public let flags: BluetoothDeviceFlags

    public init(
        address: String,
        name: String = "",
        lastUsedSeconds: Int64 = 0,
        classMajor: UInt32 = 0,
        classMinor: UInt32 = 0,
        flags: BluetoothDeviceFlags = []
    ) {
        self.address = address
        self.name = name
        self.lastUsedSeconds = lastUsedSeconds
        self.classMajor = classMajor
        self.classMinor = classMinor
        self.flags = flags
    }
}

/// Wi-Fi frequency band bits (`FLASH_WIFI_BAND_*`).
public struct WifiBands: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let band2GHz = WifiBands(rawValue: UInt32(FLASH_WIFI_BAND_2GHZ))
    public static let band5GHz = WifiBands(rawValue: UInt32(FLASH_WIFI_BAND_5GHZ))
    public static let band6GHz = WifiBands(rawValue: UInt32(FLASH_WIFI_BAND_6GHZ))
}

/// Flags for a `WifiNetworkRecord`.
public struct WifiNetworkFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let current = WifiNetworkFlags(rawValue: UInt32(FLASH_WIFI_NETWORK_FLAG_CURRENT))
    public static let known = WifiNetworkFlags(rawValue: UInt32(FLASH_WIFI_NETWORK_FLAG_KNOWN))
    public static let secured = WifiNetworkFlags(rawValue: UInt32(FLASH_WIFI_NETWORK_FLAG_SECURED))
    public static let joining = WifiNetworkFlags(rawValue: UInt32(FLASH_WIFI_NETWORK_FLAG_JOINING))
}

/// One Wi-Fi network record passed to `Core.setWifiNetworks(_:_:)`.
public struct WifiNetworkRecord: Sendable, Equatable {
    public let ssid: String
    public let rssiDbm: Int32
    public let bands: WifiBands
    public let flags: WifiNetworkFlags
    public let transmitRateMbps: UInt32

    public init(
        ssid: String,
        rssiDbm: Int32 = 0,
        bands: WifiBands = [],
        flags: WifiNetworkFlags = [],
        transmitRateMbps: UInt32 = 0
    ) {
        self.ssid = ssid
        self.rssiDbm = rssiDbm
        self.bands = bands
        self.flags = flags
        self.transmitRateMbps = transmitRateMbps
    }
}

extension Core {
    /// Feeds one raw System Monitor sample.
    public func setMonitorSample(_ sample: MonitorSample) throws(FlashError) {
        let nameBytes = Array(sample.diskName.utf8)
        try nameBytes.withUnsafeBufferPointer { rawBuf throws(FlashError) in
            var raw = FlashMonitorSample(
                struct_size: UInt32(MemoryLayout<FlashMonitorSample>.size),
                flags: sample.flags.rawValue,
                taken_at_ns: sample.takenAtNs,
                cpu_busy_ticks: sample.cpuBusyTicks,
                cpu_total_ticks: sample.cpuTotalTicks,
                memory_total_bytes: sample.memoryTotalBytes,
                memory_used_bytes: sample.memoryUsedBytes,
                disk_total_bytes: sample.diskTotalBytes,
                disk_available_bytes: sample.diskAvailableBytes,
                net_received_bytes: sample.netReceivedBytes,
                net_sent_bytes: sample.netSentBytes,
                cpu_count: sample.cpuCount,
                battery_percent: sample.batteryPercent,
                battery_minutes: sample.batteryMinutes,
                reserved_zero: 0,
                disk_name: FlashStr(ptr: rawBuf.baseAddress, len: rawBuf.count)
            )
            try check {
                flash_monitor_sample_set(handle, &raw, $0)
            }
        }
    }

    /// Drops kept System Monitor samples without posting any event.
    public func clearMonitor() throws(FlashError) {
        try check {
            flash_monitor_clear(handle, $0)
        }
    }

    /// Replaces the held IP Address snapshot.
    public func setIpAddresses(_ records: [IpAddressRecord]) throws(FlashError) {
        if records.isEmpty {
            try check {
                flash_ip_addresses_set(handle, nil, 0, MemoryLayout<FlashIpAddressRecord>.size, $0)
            }
            return
        }
        var packer = TextPacker()
        let spans = records.map { rec in
            (packer.append(rec.label), packer.append(rec.interfaceId))
        }
        try packer.withBytes { textBase throws(FlashError) in
            var raw: [FlashIpAddressRecord] = []
            raw.reserveCapacity(records.count)
            for (rec, (labelSpan, idSpan)) in zip(records, spans) {
                var addr:
                    (
                        UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8,
                        UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8
                    ) = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
                withUnsafeMutableBytes(of: &addr) { dst in
                    let n = min(dst.count, rec.address.count)
                    for i in 0..<n { dst[i] = rec.address[i] }
                }
                raw.append(
                    FlashIpAddressRecord(
                        address: addr,
                        family: rec.family,
                        flags: rec.flags.rawValue,
                        label: TextPacker.slice(labelSpan, in: textBase),
                        interface_id: TextPacker.slice(idSpan, in: textBase)
                    ))
            }
            try raw.withUnsafeBufferPointer { buf throws(FlashError) in
                try check {
                    flash_ip_addresses_set(
                        handle, buf.baseAddress, buf.count, MemoryLayout<FlashIpAddressRecord>.size, $0
                    )
                }
            }
        }
    }

    /// Replaces the held Bluetooth Devices snapshot and radio status.
    public func setBluetoothDevices(_ status: RadioStatus, _ records: [BluetoothDeviceRecord]) throws(FlashError) {
        var rawStatus = FlashRadioStatus(
            struct_size: UInt32(MemoryLayout<FlashRadioStatus>.size),
            power: status.power.rawValue,
            access: status.access.rawValue
        )
        if records.isEmpty {
            try check {
                flash_bluetooth_devices_set(
                    handle, &rawStatus, nil, 0, MemoryLayout<FlashBluetoothDeviceRecord>.size, $0
                )
            }
            return
        }
        var packer = TextPacker()
        let spans = records.map { rec in
            (packer.append(rec.address), packer.append(rec.name))
        }
        try packer.withBytes { textBase throws(FlashError) in
            var raw: [FlashBluetoothDeviceRecord] = []
            raw.reserveCapacity(records.count)
            for (rec, (addrSpan, nameSpan)) in zip(records, spans) {
                raw.append(
                    FlashBluetoothDeviceRecord(
                        address: TextPacker.slice(addrSpan, in: textBase),
                        name: TextPacker.slice(nameSpan, in: textBase),
                        last_used_s: rec.lastUsedSeconds,
                        class_major: rec.classMajor,
                        class_minor: rec.classMinor,
                        flags: rec.flags.rawValue,
                        reserved_zero: 0
                    ))
            }
            try raw.withUnsafeBufferPointer { buf throws(FlashError) in
                try check {
                    flash_bluetooth_devices_set(
                        handle, &rawStatus, buf.baseAddress, buf.count,
                        MemoryLayout<FlashBluetoothDeviceRecord>.size, $0
                    )
                }
            }
        }
    }

    /// Replaces the held Wi-Fi networks snapshot and radio status.
    public func setWifiNetworks(_ status: RadioStatus, _ records: [WifiNetworkRecord]) throws(FlashError) {
        var rawStatus = FlashRadioStatus(
            struct_size: UInt32(MemoryLayout<FlashRadioStatus>.size),
            power: status.power.rawValue,
            access: status.access.rawValue
        )
        if records.isEmpty {
            try check {
                flash_wifi_networks_set(
                    handle, &rawStatus, nil, 0, MemoryLayout<FlashWifiNetworkRecord>.size, $0
                )
            }
            return
        }
        var packer = TextPacker()
        let spans = records.map { packer.append($0.ssid) }
        try packer.withBytes { textBase throws(FlashError) in
            var raw: [FlashWifiNetworkRecord] = []
            raw.reserveCapacity(records.count)
            for (rec, ssidSpan) in zip(records, spans) {
                raw.append(
                    FlashWifiNetworkRecord(
                        ssid: TextPacker.slice(ssidSpan, in: textBase),
                        rssi_dbm: rec.rssiDbm,
                        bands: rec.bands.rawValue,
                        flags: rec.flags.rawValue,
                        transmit_rate_mbps: rec.transmitRateMbps
                    ))
            }
            try raw.withUnsafeBufferPointer { buf throws(FlashError) in
                try check {
                    flash_wifi_networks_set(
                        handle, &rawStatus, buf.baseAddress, buf.count,
                        MemoryLayout<FlashWifiNetworkRecord>.size, $0
                    )
                }
            }
        }
    }

    /// Test hook: replaces the speed test runner with canned stdout bytes and exit code.
    public func testSetSpeedTestFake(_ output: Data, exitCode: Int32 = 0) throws(FlashError) {
        let bytes = Array(output)
        try bytes.withUnsafeBufferPointer { raw throws(FlashError) in
            try check {
                flash_test_set_speed_test_fake(handle, raw.baseAddress, raw.count, exitCode, $0)
            }
        }
    }
}
