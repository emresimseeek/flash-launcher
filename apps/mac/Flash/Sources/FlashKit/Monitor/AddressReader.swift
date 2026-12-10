import Darwin
import FlashCore
import Foundation
import SystemConfiguration

/// Result of reading this Mac's local IP addresses and default router.
public struct AddressReadResult: Sendable, Equatable {
    public let records: [IpAddressRecord]
    public let dropped: Int
    public let hasPrimary: Bool

    public init(records: [IpAddressRecord], dropped: Int, hasPrimary: Bool) {
        self.records = records
        self.dropped = dropped
        self.hasPrimary = hasPrimary
    }
}

/// Reads local IP addresses and the default router without contacting the network.
public protocol AddressReader: Sendable {
    func read() -> AddressReadResult
}

/// Live macOS IP address reader using `getifaddrs`, `SCNetworkInterfaceCopyAll`, and
/// `SCDynamicStoreCopyValue` (read-only, released immediately after reading).
public struct MacAddressReader: AddressReader {
    public static let maxRecords = 64

    public init() {}

    public func read() -> AddressReadResult {
        let labels = readInterfaceLabels()
        let (primaryInterface, routerV4) = readPrimaryAndRouter()

        var listPtr: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&listPtr) == 0, let first = listPtr else {
            return AddressReadResult(records: [], dropped: 0, hasPrimary: false)
        }
        defer { freeifaddrs(first) }

        var primaryRecords: [IpAddressRecord] = []
        var otherRecords: [IpAddressRecord] = []
        var cur: UnsafeMutablePointer<ifaddrs>? = first
        while let node = cur {
            let entry = node.pointee
            let flags = Int32(bitPattern: entry.ifa_flags)
            let isUp = (flags & IFF_UP) != 0
            let isLoopback = (flags & IFF_LOOPBACK) != 0
            if isUp, !isLoopback, let sa = entry.ifa_addr {
                let ifName = entry.ifa_name.map { String(cString: $0) } ?? ""
                let isPrimary = primaryInterface != nil && ifName == primaryInterface
                let label = labels[ifName] ?? ""
                var recFlags: IpAddressFlags = []
                if isPrimary { recFlags.insert(.primary) }

                if sa.pointee.sa_family == UInt8(AF_INET) {
                    let sin = UnsafeRawPointer(sa).loadUnaligned(as: sockaddr_in.self)
                    let bytes = withUnsafeBytes(of: sin.sin_addr) { Array($0) }
                    let rec = IpAddressRecord(
                        address: bytes, family: 4, flags: recFlags, label: label, interfaceId: ifName
                    )
                    if isPrimary { primaryRecords.append(rec) } else { otherRecords.append(rec) }
                } else if sa.pointee.sa_family == UInt8(AF_INET6) {
                    let sin6 = UnsafeRawPointer(sa).loadUnaligned(as: sockaddr_in6.self)
                    let bytes = withUnsafeBytes(of: sin6.sin6_addr) { Array($0) }
                    let rec = IpAddressRecord(
                        address: bytes, family: 6, flags: recFlags, label: label, interfaceId: ifName
                    )
                    if isPrimary { primaryRecords.append(rec) } else { otherRecords.append(rec) }
                }
            }
            cur = entry.ifa_next
        }

        var combined = primaryRecords + otherRecords
        if let routerV4 {
            combined.append(
                IpAddressRecord(address: routerV4, family: 4, flags: .router, label: "", interfaceId: "")
            )
        }

        let dropped = max(0, combined.count - Self.maxRecords)
        let kept = Array(combined.prefix(Self.maxRecords))
        return AddressReadResult(records: kept, dropped: dropped, hasPrimary: !primaryRecords.isEmpty)
    }

    private func readInterfaceLabels() -> [String: String] {
        guard let list = SCNetworkInterfaceCopyAll() as? [SCNetworkInterface] else {
            return [:]
        }
        var map: [String: String] = [:]
        for iface in list {
            if let bsd = SCNetworkInterfaceGetBSDName(iface) as String?,
                let name = SCNetworkInterfaceGetLocalizedDisplayName(iface) as String?
            {
                map[bsd] = name
            }
        }
        return map
    }

    private func readPrimaryAndRouter() -> (primary: String?, routerV4: [UInt8]?) {
        guard let store = SCDynamicStoreCreate(nil, "Flash" as CFString, nil, nil) else {
            return (nil, nil)
        }
        let key = SCDynamicStoreKeyCreateNetworkGlobalEntity(
            nil, kSCDynamicStoreDomainState, kSCEntNetIPv4
        )
        guard let dict = SCDynamicStoreCopyValue(store, key) as? [String: Any] else {
            return (nil, nil)
        }
        let primary = dict[kSCDynamicStorePropNetPrimaryInterface as String] as? String
        var routerBytes: [UInt8]?
        if let routerStr = dict[kSCPropNetIPv4Router as String] as? String {
            var addr = in_addr()
            if inet_pton(AF_INET, routerStr, &addr) == 1 {
                routerBytes = withUnsafeBytes(of: addr) { Array($0) }
            }
        }
        return (primary, routerBytes)
    }
}
