import CoreLocation
import CoreWLAN
import FlashCore
import Foundation

/// Result of reading Wi-Fi radio state and cached or scanned networks.
public struct WifiReadResult: Sendable, Equatable {
    public let status: RadioStatus
    public let records: [WifiNetworkRecord]
    public let dropped: Int
    public let unnamed: Int
    public let overlong: Int

    public init(
        status: RadioStatus,
        records: [WifiNetworkRecord],
        dropped: Int = 0,
        unnamed: Int = 0,
        overlong: Int = 0
    ) {
        self.status = status
        self.records = records
        self.dropped = dropped
        self.unnamed = unnamed
        self.overlong = overlong
    }

    /// Returns a copy of `records` with the matching SSID marked `.joining`.
    public func markingJoining(ssid: String) -> [WifiNetworkRecord] {
        records.map { rec in
            guard rec.ssid == ssid else { return rec }
            var flags = rec.flags
            flags.insert(.joining)
            return WifiNetworkRecord(
                ssid: rec.ssid,
                rssiDbm: rec.rssiDbm,
                bands: rec.bands,
                flags: flags,
                transmitRateMbps: rec.transmitRateMbps
            )
        }
    }
}

/// Reads Wi-Fi state, scans nearby networks, toggles power, and joins known/open networks.
public protocol WifiNetworks: Sendable {
    func readCached(access: RadioAccess) -> WifiReadResult
    func scan(access: RadioAccess) -> WifiReadResult
    func setPower(_ on: Bool) -> Bool
    func togglePower() -> (on: Bool, ok: Bool)
    func join(ssid: String) -> (ok: Bool, code: Int, known: Bool, secured: Bool)
}

/// Live macOS Wi-Fi client backed by `CWWiFiClient.shared()`.
public final class MacWifiNetworks: WifiNetworks, @unchecked Sendable {
    public static let maxRecords = 512
    public static let maxSsidBytes = 96

    private let lock = NSLock()
    private var lastScanBySSID: [String: (network: CWNetwork, known: Bool, secured: Bool)] = [:]

    public init() {}

    public func readCached(access: RadioAccess) -> WifiReadResult {
        guard let iface = CWWiFiClient.shared().interface() else {
            return WifiReadResult(status: RadioStatus(power: .unavailable, access: access), records: [])
        }
        let powerOn = iface.powerOn()
        let status = RadioStatus(power: powerOn ? .on : .off, access: access)
        guard powerOn else {
            return WifiReadResult(status: status, records: [])
        }
        let knownSet = readKnownSSIDs(iface: iface, access: access)
        var records: [WifiNetworkRecord] = []
        if let cur = currentRecord(iface: iface, access: access, knownSet: knownSet) {
            records.append(cur)
        }
        guard access == .allowed else {
            return WifiReadResult(status: status, records: records)
        }
        let cached = Array(iface.cachedScanResults() ?? [])
        let (nearby, dropped, unnamed, overlong) = convertNetworks(cached, knownSet: knownSet)
        records.append(contentsOf: nearby)
        return WifiReadResult(status: status, records: records, dropped: dropped, unnamed: unnamed, overlong: overlong)
    }

    public func scan(access: RadioAccess) -> WifiReadResult {
        guard let iface = CWWiFiClient.shared().interface() else {
            return WifiReadResult(status: RadioStatus(power: .unavailable, access: access), records: [])
        }
        let powerOn = iface.powerOn()
        let status = RadioStatus(power: powerOn ? .on : .off, access: access)
        guard powerOn, access == .allowed else {
            return readCached(access: access)
        }
        let knownSet = readKnownSSIDs(iface: iface, access: access)
        var records: [WifiNetworkRecord] = []
        if let cur = currentRecord(iface: iface, access: access, knownSet: knownSet) {
            records.append(cur)
        }
        let scanned = (try? iface.scanForNetworks(withName: nil)) ?? []
        let (nearby, dropped, unnamed, overlong) = convertNetworks(Array(scanned), knownSet: knownSet)
        records.append(contentsOf: nearby)
        return WifiReadResult(status: status, records: records, dropped: dropped, unnamed: unnamed, overlong: overlong)
    }

    public func setPower(_ on: Bool) -> Bool {
        guard let iface = CWWiFiClient.shared().interface() else { return false }
        do {
            try iface.setPower(on)
            return true
        } catch {
            return false
        }
    }

    public func togglePower() -> (on: Bool, ok: Bool) {
        guard let iface = CWWiFiClient.shared().interface() else { return (false, false) }
        let target = !iface.powerOn()
        return (target, setPower(target))
    }

    public func join(ssid: String) -> (ok: Bool, code: Int, known: Bool, secured: Bool) {
        guard let iface = CWWiFiClient.shared().interface() else {
            return (false, -1, false, false)
        }
        lock.lock()
        let cached = lastScanBySSID[ssid]
        lock.unlock()
        guard let entry = cached else {
            return (false, -2, false, false)
        }
        do {
            try iface.associate(to: entry.network, password: nil)
            return (true, 0, entry.known, entry.secured)
        } catch let err as NSError {
            return (false, err.code, entry.known, entry.secured)
        }
    }

    private func readKnownSSIDs(iface: CWInterface, access: RadioAccess) -> Set<String> {
        guard access == .allowed, let profiles = iface.configuration()?.networkProfiles else {
            return []
        }
        var set = Set<String>()
        for obj in profiles {
            if let profile = obj as? CWNetworkProfile, let ssid = profile.ssid, !ssid.isEmpty {
                set.insert(ssid)
            }
        }
        return set
    }

    private func currentRecord(iface: CWInterface, access: RadioAccess, knownSet: Set<String>) -> WifiNetworkRecord? {
        let rssi = iface.rssiValue()
        let rate = iface.transmitRate()
        let channel = iface.wlanChannel()
        let ssid = access == .allowed ? (iface.ssid() ?? "") : ""
        guard !ssid.isEmpty || rssi != 0 || rate > 0 || channel != nil else { return nil }
        var flags: WifiNetworkFlags = [.current]
        if knownSet.contains(ssid) { flags.insert(.known) }
        if iface.security() != .none { flags.insert(.secured) }
        return WifiNetworkRecord(
            ssid: ssid,
            rssiDbm: Int32(rssi),
            bands: bandFlag(channel?.channelBand),
            flags: flags,
            transmitRateMbps: UInt32(max(0, Int(rate.rounded())))
        )
    }

    private func convertNetworks(
        _ networks: [CWNetwork], knownSet: Set<String>
    ) -> (records: [WifiNetworkRecord], dropped: Int, unnamed: Int, overlong: Int) {
        let sorted = networks.sorted { $0.rssiValue > $1.rssiValue }
        var out: [WifiNetworkRecord] = []
        var unnamed = 0
        var overlong = 0
        var scanCache: [String: (network: CWNetwork, known: Bool, secured: Bool)] = [:]
        for net in sorted {
            guard let ssid = net.ssid, !ssid.isEmpty else {
                unnamed += 1
                continue
            }
            if ssid.utf8.count > Self.maxSsidBytes {
                overlong += 1
                continue
            }
            let known = knownSet.contains(ssid)
            let secured = !net.supportsSecurity(.none)
            if scanCache[ssid] == nil {
                scanCache[ssid] = (net, known, secured)
            }
            var flags: WifiNetworkFlags = []
            if known { flags.insert(.known) }
            if secured { flags.insert(.secured) }
            out.append(
                WifiNetworkRecord(
                    ssid: ssid,
                    rssiDbm: Int32(net.rssiValue),
                    bands: bandFlag(net.wlanChannel?.channelBand),
                    flags: flags,
                    transmitRateMbps: 0
                ))
        }
        lock.lock()
        lastScanBySSID = scanCache
        lock.unlock()
        let limit = max(0, Self.maxRecords - 1)
        let dropped = max(0, out.count - limit)
        return (Array(out.prefix(limit)), dropped, unnamed, overlong)
    }

    private func bandFlag(_ band: CWChannelBand?) -> WifiBands {
        switch band {
        case .band2GHz: .band2GHz
        case .band5GHz: .band5GHz
        case .band6GHz: .band6GHz
        default: []
        }
    }
}

/// Manages `CLLocationManager` on the main thread for Wi-Fi SSID authorization.
///
/// Reads initial authorization in `locationManagerDidChangeAuthorization(_:)` per Core Location
/// documentation, and releases the manager at scope leave unless a request is pending.
@MainActor
public final class WifiLocationAccess: NSObject, CLLocationManagerDelegate {
    private var manager: CLLocationManager?
    private var pendingRequest = false
    private var onChange: (@MainActor (RadioAccess) -> Void)?

    public override init() {
        super.init()
    }

    public var currentAccess: RadioAccess {
        guard CLLocationManager.locationServicesEnabled() else { return .servicesOff }
        guard let manager else { return .unknown }
        return Self.mapStatus(manager.authorizationStatus)
    }

    public func beginObserving(_ onChange: @escaping @MainActor (RadioAccess) -> Void) {
        self.onChange = onChange
        if !CLLocationManager.locationServicesEnabled() {
            onChange(.servicesOff)
            return
        }
        if let manager {
            onChange(Self.mapStatus(manager.authorizationStatus))
            return
        }
        let mgr = CLLocationManager()
        mgr.delegate = self
        manager = mgr
    }

    public func requestAccessIfNotDetermined() -> Bool {
        guard CLLocationManager.locationServicesEnabled() else { return false }
        let mgr =
            manager
            ?? {
                let created = CLLocationManager()
                created.delegate = self
                manager = created
                return created
            }()
        guard mgr.authorizationStatus == .notDetermined else { return false }
        pendingRequest = true
        mgr.requestWhenInUseAuthorization()
        return true
    }

    public func endObserving() {
        onChange = nil
        if !pendingRequest {
            manager?.delegate = nil
            manager = nil
        }
    }

    public nonisolated func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        let status = manager.authorizationStatus
        MainActor.assumeIsolated {
            let access = Self.mapStatus(status)
            if access != .notDetermined {
                self.pendingRequest = false
            }
            if let onChange = self.onChange {
                onChange(access)
            } else if !self.pendingRequest {
                self.manager?.delegate = nil
                self.manager = nil
            }
        }
    }

    private static func mapStatus(_ status: CLAuthorizationStatus) -> RadioAccess {
        switch status {
        case .authorizedAlways, .authorizedWhenInUse: .allowed
        case .notDetermined: .notDetermined
        case .denied, .restricted: .denied
        @unknown default: .unknown
        }
    }
}

/// Deterministic fixture for `--wifi-fixture`: never calls CoreWLAN or CoreLocation.
public final class FixtureWifiNetworks: WifiNetworks, @unchecked Sendable {
    private let lock = NSLock()
    private var powerOn = true
    private let onRecord: (@Sendable (String) -> Void)?

    public init(onRecord: (@Sendable (String) -> Void)? = nil) {
        self.onRecord = onRecord
    }

    public func readCached(access: RadioAccess) -> WifiReadResult {
        lock.lock()
        let on = powerOn
        lock.unlock()
        let status = RadioStatus(power: on ? .on : .off, access: .allowed)
        guard on else { return WifiReadResult(status: status, records: []) }
        let recs: [WifiNetworkRecord] = [
            WifiNetworkRecord(
                ssid: "Home", rssiDbm: -52, bands: .band5GHz, flags: [.current, .known, .secured],
                transmitRateMbps: 866
            ),
            WifiNetworkRecord(
                ssid: "Office", rssiDbm: -61, bands: [.band2GHz, .band5GHz], flags: [.known, .secured]
            ),
            WifiNetworkRecord(ssid: "Cafe", rssiDbm: -68, bands: .band2GHz, flags: []),
            WifiNetworkRecord(ssid: "Neighbor", rssiDbm: -75, bands: .band5GHz, flags: [.secured]),
        ]
        return WifiReadResult(status: status, records: recs)
    }

    public func scan(access: RadioAccess) -> WifiReadResult {
        readCached(access: access)
    }

    public func setPower(_ on: Bool) -> Bool {
        lock.lock()
        powerOn = on
        lock.unlock()
        return true
    }

    public func togglePower() -> (on: Bool, ok: Bool) {
        lock.lock()
        powerOn.toggle()
        let target = powerOn
        lock.unlock()
        return (target, true)
    }

    public func join(ssid: String) -> (ok: Bool, code: Int, known: Bool, secured: Bool) {
        let known = ssid == "Office" || ssid == "Home"
        let secured = ssid != "Cafe"
        onRecord?("wifi_join known=\(known ? 1 : 0) secured=\(secured ? 1 : 0)")
        return (true, 0, known, secured)
    }
}
