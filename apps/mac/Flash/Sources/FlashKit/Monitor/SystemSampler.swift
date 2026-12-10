import Darwin
import FlashCore
import Foundation
import IOKit.ps

/// Reads raw cumulative system counters for the System Monitor scope.
public protocol SystemSampler: Sendable {
    /// Captures one sample. When `includeSlow` is false, disk and battery reuse their last reading.
    func sample(includeSlow: Bool) -> MonitorSample
}

/// One physical interface byte counter reading used by both the live sampler and the gate test.
public struct InterfaceByteCounters: Sendable, Equatable {
    public let name: String
    public let receivedBytes: UInt64
    public let sentBytes: UInt64

    public init(name: String, receivedBytes: UInt64, sentBytes: UInt64) {
        self.name = name
        self.receivedBytes = receivedBytes
        self.sentBytes = sentBytes
    }
}

/// Live macOS sampler backed by Mach `host_statistics`/`host_statistics64`, Foundation volume
/// resource values, `IOPSCopyPowerSourcesInfo`, and `NET_RT_IFLIST2` (with `getifaddrs` fallback).
public final class MacSystemSampler: SystemSampler, @unchecked Sendable {
    // Only accessed on the serial utility queue owned by MonitorTicker.
    private var lastDisk: (total: UInt64, available: UInt64, name: String)?
    private var lastBattery: (present: Bool, flags: MonitorFlags, percent: UInt32, minutes: Int32)?
    private var fallbackNet32: [String: (lastRx: UInt32, lastTx: UInt32, wideRx: UInt64, wideTx: UInt64)] = [:]

    public init() {}

    public func sample(includeSlow: Bool) -> MonitorSample {
        let now = uptimeNanoseconds()
        let (busy, total) = readCpuTicks()
        let cpuCount = UInt32(max(1, ProcessInfo.processInfo.activeProcessorCount))
        let (memTotal, memUsed) = readMemory()

        if includeSlow || lastDisk == nil {
            lastDisk = readDisk()
        }
        if includeSlow || lastBattery == nil {
            lastBattery = readBattery()
        }

        let (netRx, netTx) = readNetworkBytes()

        var flags: MonitorFlags = []
        let diskTotal = lastDisk?.total ?? 0
        let diskAvail = lastDisk?.available ?? 0
        let diskName = lastDisk?.name ?? ""
        if lastDisk != nil {
            flags.insert(.hasDisk)
        }

        var batteryPercent: UInt32 = 0
        var batteryMinutes: Int32 = -1
        if let bat = lastBattery, bat.present {
            flags.insert(.hasBattery)
            flags.formUnion(bat.flags)
            batteryPercent = bat.percent
            batteryMinutes = bat.minutes
        }

        return MonitorSample(
            flags: flags,
            takenAtNs: now,
            cpuBusyTicks: busy,
            cpuTotalTicks: total,
            memoryTotalBytes: memTotal,
            memoryUsedBytes: memUsed,
            diskTotalBytes: diskTotal,
            diskAvailableBytes: diskAvail,
            netReceivedBytes: netRx,
            netSentBytes: netTx,
            cpuCount: cpuCount,
            batteryPercent: batteryPercent,
            batteryMinutes: batteryMinutes,
            diskName: diskName
        )
    }

    private func readCpuTicks() -> (busy: UInt64, total: UInt64) {
        var info = host_cpu_load_info_data_t()
        var count = mach_msg_type_number_t(
            MemoryLayout<host_cpu_load_info_data_t>.stride / MemoryLayout<integer_t>.stride
        )
        let host = mach_host_self()
        defer { mach_port_deallocate(mach_task_self_, host) }
        let kr = withUnsafeMutablePointer(to: &info) { ptr in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { intPtr in
                host_statistics(host, HOST_CPU_LOAD_INFO, intPtr, &count)
            }
        }
        guard kr == KERN_SUCCESS else { return (0, 0) }
        let user = UInt64(info.cpu_ticks.0)
        let system = UInt64(info.cpu_ticks.1)
        let idle = UInt64(info.cpu_ticks.2)
        let nice = UInt64(info.cpu_ticks.3)
        let busy = user &+ system &+ nice
        return (busy, busy &+ idle)
    }

    private func readMemory() -> (total: UInt64, used: UInt64) {
        let total = ProcessInfo.processInfo.physicalMemory
        var vm = vm_statistics64_data_t()
        var count = mach_msg_type_number_t(
            MemoryLayout<vm_statistics64_data_t>.stride / MemoryLayout<integer_t>.stride
        )
        let host = mach_host_self()
        defer { mach_port_deallocate(mach_task_self_, host) }
        let kr = withUnsafeMutablePointer(to: &vm) { ptr in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { intPtr in
                host_statistics64(host, HOST_VM_INFO64, intPtr, &count)
            }
        }
        guard kr == KERN_SUCCESS else { return (total, 0) }
        var rawPageSize: vm_size_t = 0
        guard host_page_size(host, &rawPageSize) == KERN_SUCCESS else { return (total, 0) }
        let pageSize = UInt64(rawPageSize)
        let appPages = UInt64(vm.internal_page_count) - min(UInt64(vm.internal_page_count), UInt64(vm.purgeable_count))
        let usedPages = appPages &+ UInt64(vm.wire_count) &+ UInt64(vm.compressor_page_count)
        let used = min(total, usedPages.multipliedReportingOverflow(by: pageSize).partialValue)
        return (total, used)
    }

    private func readDisk() -> (total: UInt64, available: UInt64, name: String)? {
        let root = URL(fileURLWithPath: "/")
        guard
            let values = try? root.resourceValues(forKeys: [
                .volumeAvailableCapacityForImportantUsageKey,
                .volumeTotalCapacityKey,
                .volumeLocalizedNameKey,
            ]),
            let totalInt = values.volumeTotalCapacity,
            totalInt > 0
        else {
            return nil
        }
        let total = UInt64(totalInt)
        let availRaw = values.volumeAvailableCapacityForImportantUsage ?? 0
        let available = min(total, UInt64(max(0, availRaw)))
        let name = values.volumeLocalizedName ?? ""
        return (total, available, name)
    }

    private func readBattery() -> (present: Bool, flags: MonitorFlags, percent: UInt32, minutes: Int32) {
        guard let blob = IOPSCopyPowerSourcesInfo()?.takeRetainedValue() else {
            return (false, [], 0, -1)
        }
        guard let list = IOPSCopyPowerSourcesList(blob)?.takeRetainedValue() as? [CFTypeRef] else {
            return (false, [], 0, -1)
        }
        for source in list {
            guard let desc = IOPSGetPowerSourceDescription(blob, source)?.takeUnretainedValue() as? [String: Any] else {
                continue
            }
            guard let kind = desc[kIOPSTypeKey] as? String, kind == kIOPSInternalBatteryType else {
                continue
            }
            let cur = (desc[kIOPSCurrentCapacityKey] as? Int) ?? 0
            let fullCapacity = (desc[kIOPSMaxCapacityKey] as? Int) ?? 100
            let scale = 100
            let pct =
                fullCapacity > 0
                ? UInt32(min(scale, max(0, (cur * scale + fullCapacity / 2) / fullCapacity))) : 0

            var flags: MonitorFlags = []
            let state = desc[kIOPSPowerSourceStateKey] as? String
            if state == kIOPSACPowerValue {
                flags.insert(.onPower)
            }
            let isCharging = (desc[kIOPSIsChargingKey] as? Bool) ?? false
            if isCharging {
                flags.insert(.charging)
            }
            let isCharged = (desc[kIOPSIsChargedKey] as? Bool) ?? false
            if isCharged {
                flags.insert(.charged)
            }

            let rawMinutes: Int
            if isCharging {
                rawMinutes = (desc[kIOPSTimeToFullChargeKey] as? Int) ?? -1
            } else if !flags.contains(.onPower) {
                rawMinutes = (desc[kIOPSTimeToEmptyKey] as? Int) ?? -1
            } else {
                rawMinutes = -1
            }
            let minutes = rawMinutes >= 0 ? Int32(min(Int(Int32.max), rawMinutes)) : -1
            return (true, flags, pct, minutes)
        }
        return (false, [], 0, -1)
    }

    private func readNetworkBytes() -> (rx: UInt64, tx: UInt64) {
        if let counters = Self.readIflist2Counters() {
            var rx: UInt64 = 0
            var tx: UInt64 = 0
            for item in counters {
                rx &+= item.receivedBytes
                tx &+= item.sentBytes
            }
            return (rx, tx)
        }
        // Named fallback: getifaddrs 32-bit counters widened per interface with wrapping subtraction.
        let fallback = Self.readGetIfAddrsCounters()
        var rx: UInt64 = 0
        var tx: UInt64 = 0
        for item in fallback {
            let curRx = UInt32(truncatingIfNeeded: item.receivedBytes)
            let curTx = UInt32(truncatingIfNeeded: item.sentBytes)
            if var prev = fallbackNet32[item.name] {
                prev.wideRx &+= UInt64(curRx &- prev.lastRx)
                prev.wideTx &+= UInt64(curTx &- prev.lastTx)
                prev.lastRx = curRx
                prev.lastTx = curTx
                fallbackNet32[item.name] = prev
                rx &+= prev.wideRx
                tx &+= prev.wideTx
            } else {
                fallbackNet32[item.name] = (curRx, curTx, UInt64(curRx), UInt64(curTx))
                rx &+= UInt64(curRx)
                tx &+= UInt64(curTx)
            }
        }
        return (rx, tx)
    }

    /// Physical interface filter: up interfaces whose `ifi_type` is `IFT_ETHER` or `IFT_CELLULAR`.
    public static func shouldCountInterface(flags: Int32, ifiType: UInt8) -> Bool {
        let isUp = (flags & IFF_UP) != 0
        let isPhysical = ifiType == UInt8(IFT_ETHER) || ifiType == UInt8(IFT_CELLULAR)
        return isUp && isPhysical
    }

    /// Reads 64-bit interface byte counters via `NET_RT_IFLIST2` (`sysctl`).
    public static func readIflist2Counters() -> [InterfaceByteCounters]? {
        var mib: [Int32] = [CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST2, 0]
        var len: Int = 0
        guard sysctl(&mib, UInt32(mib.count), nil, &len, nil, 0) == 0, len > 0 else {
            return nil
        }
        var buf = [UInt8](repeating: 0, count: len)
        guard sysctl(&mib, UInt32(mib.count), &buf, &len, nil, 0) == 0 else {
            return nil
        }
        var out: [InterfaceByteCounters] = []
        buf.withUnsafeBytes { raw in
            var offset = 0
            while offset + MemoryLayout<if_msghdr>.size <= len {
                let hdr = raw.loadUnaligned(fromByteOffset: offset, as: if_msghdr.self)
                let msgLen = Int(hdr.ifm_msglen)
                guard msgLen > 0, offset + msgLen <= len else { break }
                if hdr.ifm_type == UInt8(RTM_IFINFO2), offset + MemoryLayout<if_msghdr2>.size <= len {
                    let msg = raw.loadUnaligned(fromByteOffset: offset, as: if_msghdr2.self)
                    if shouldCountInterface(flags: msg.ifm_flags, ifiType: msg.ifm_data.ifi_type) {
                        var nameBuf = [CChar](repeating: 0, count: Int(IF_NAMESIZE))
                        let name: String
                        if if_indextoname(UInt32(msg.ifm_index), &nameBuf) != nil {
                            let bytes = nameBuf.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }
                            name = String(decoding: bytes, as: UTF8.self)
                        } else {
                            name = "if\(msg.ifm_index)"
                        }
                        out.append(
                            InterfaceByteCounters(
                                name: name,
                                receivedBytes: msg.ifm_data.ifi_ibytes,
                                sentBytes: msg.ifm_data.ifi_obytes
                            ))
                    }
                }
                offset += msgLen
            }
        }
        return out
    }

    /// Reads 32-bit interface byte counters via `getifaddrs` (`AF_LINK` `if_data`) with the same filter.
    public static func readGetIfAddrsCounters() -> [InterfaceByteCounters] {
        var listPtr: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&listPtr) == 0, let first = listPtr else { return [] }
        defer { freeifaddrs(first) }
        var out: [InterfaceByteCounters] = []
        var cur: UnsafeMutablePointer<ifaddrs>? = first
        while let node = cur {
            let entry = node.pointee
            if let addr = entry.ifa_addr,
                addr.pointee.sa_family == UInt8(AF_LINK),
                let dataPtr = entry.ifa_data
            {
                let ifData = dataPtr.assumingMemoryBound(to: if_data.self).pointee
                if shouldCountInterface(flags: Int32(bitPattern: entry.ifa_flags), ifiType: ifData.ifi_type) {
                    let name = entry.ifa_name.map { String(cString: $0) } ?? ""
                    out.append(
                        InterfaceByteCounters(
                            name: name,
                            receivedBytes: UInt64(ifData.ifi_ibytes),
                            sentBytes: UInt64(ifData.ifi_obytes)
                        ))
                }
            }
            cur = entry.ifa_next
        }
        return out
    }
}
