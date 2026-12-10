import Darwin
import FlashCore
import FlashKit
import Foundation
import Testing

@Suite("Monitor, IP, Bluetooth & Wi-Fi")
struct MonitorTests {
    @Test("NET_RT_IFLIST2 physical interface counters match getifaddrs 32-bit readings")
    func netIfList2MatchesGetIfAddrs() throws {
        let first = MacSystemSampler.readGetIfAddrsCounters()
        let mid = try #require(MacSystemSampler.readIflist2Counters())
        let second = MacSystemSampler.readGetIfAddrsCounters()

        let firstMap = Dictionary(uniqueKeysWithValues: first.map { ($0.name, $0) })
        let midMap = Dictionary(uniqueKeysWithValues: mid.map { ($0.name, $0) })
        let secondMap = Dictionary(uniqueKeysWithValues: second.map { ($0.name, $0) })

        let stableNames = Set(firstMap.keys).intersection(secondMap.keys)
        for name in stableNames {
            let m = try #require(midMap[name], "NET_RT_IFLIST2 missed interface \(name)")
            let a = firstMap[name]!
            let b = secondMap[name]!

            let lowRx = UInt32(truncatingIfNeeded: m.receivedBytes)
            let aRx = UInt32(truncatingIfNeeded: a.receivedBytes)
            let bRx = UInt32(truncatingIfNeeded: b.receivedBytes)
            #expect(lowRx &- aRx <= bRx &- aRx)

            let lowTx = UInt32(truncatingIfNeeded: m.sentBytes)
            let aTx = UInt32(truncatingIfNeeded: a.sentBytes)
            let bTx = UInt32(truncatingIfNeeded: b.sentBytes)
            #expect(lowTx &- aTx <= bTx &- aTx)
        }
    }

    @Test("Physical interface filter accepts only up IFT_ETHER and IFT_CELLULAR")
    func samplerCountsPhysicalInterfacesOnly() {
        #expect(MacSystemSampler.shouldCountInterface(flags: IFF_UP, ifiType: UInt8(IFT_ETHER)))
        #expect(MacSystemSampler.shouldCountInterface(flags: IFF_UP, ifiType: UInt8(IFT_CELLULAR)))
        #expect(!MacSystemSampler.shouldCountInterface(flags: 0, ifiType: UInt8(IFT_ETHER)))
        #expect(!MacSystemSampler.shouldCountInterface(flags: IFF_UP, ifiType: UInt8(IFT_LOOP)))
        #expect(!MacSystemSampler.shouldCountInterface(flags: IFF_UP, ifiType: UInt8(IFT_BRIDGE)))
        #expect(!MacSystemSampler.shouldCountInterface(flags: IFF_UP, ifiType: UInt8(IFT_OTHER)))
    }

    @Test("Known list names include all monitor and network scopes")
    @MainActor
    func knownListNamesIncludesMonitorAndNetworkScopes() {
        for name in ["monitor", "ip_addresses", "bluetooth", "wifi"] {
            #expect(ActionExecutor.knownListNames.contains(name))
        }
    }

    @Test("MonitorBentoView updates and clears without error")
    @MainActor
    func bentoViewUpdatesAndClears() {
        let view = MonitorBentoView(frame: NSRect(x: 0, y: 0, width: 700, height: 120))
        view.layoutSubtreeIfNeeded()
        view.update(
            MonitorBentoSnapshot(
                cpuPercent: 24.5,
                cpuCores: 10,
                memoryUsedBytes: 11_000_000_000,
                memoryTotalBytes: 16_000_000_000,
                netRxBytesPerSec: 1_200_000,
                netTxBytesPerSec: 85_000,
                hasBattery: true,
                batteryPercent: 84,
                batteryOnPower: true,
                batteryCharging: true,
                hasDisk: true,
                diskAvailableBytes: 212_000_000_000,
                diskTotalBytes: 494_000_000_000,
                diskName: "Macintosh HD"
            ))
        view.clear()
    }

    @Test("FixtureBluetoothDevices lists two devices and records connect/disconnect")
    func fixtureBluetoothDevicesRecords() {
        let recorded = LockedLines()
        let fixture = FixtureBluetoothDevices { line in recorded.append(line) }
        let res = fixture.readDevices()
        #expect(res.status.power == .on)
        #expect(res.status.access == .allowed)
        #expect(res.records.count == 2)
        #expect(fixture.setConnection(connect: false, address: "11-22-33-44-55-66") == 0)
        #expect(recorded.snapshot().contains("bluetooth_set disconnect connected_before=1"))
    }

    @Test("FixtureWifiNetworks lists fixture networks and records join")
    func fixtureWifiNetworksRecords() {
        let recorded = LockedLines()
        let fixture = FixtureWifiNetworks { line in recorded.append(line) }
        let res = fixture.readCached(access: .allowed)
        #expect(res.status.power == .on)
        #expect(res.records.count == 4)
        let joined = fixture.join(ssid: "Office")
        #expect(joined.ok)
        #expect(joined.known)
        #expect(joined.secured)
        #expect(recorded.snapshot().contains("wifi_join known=1 secured=1"))
    }

    @Test("MonitorTicker re-entry during an in-flight sample starts sampling for the new visit")
    @MainActor
    func monitorTickerReentryDuringInFlightSampleStartsNewVisit() async throws {
        let scratch = Scratch("monitor-reentry")
        let core = try Core(dataDirectory: scratch.url, features: [.monitor]) { _ in }
        let sampler = BlockingFirstSampler()
        let scheduler = ManualScheduler()
        let ticker = MonitorTicker(
            sampler: sampler,
            core: core,
            scheduler: scheduler,
            log: RecordingLogSink()
        )
        var delivered = 0
        ticker.onSnapshot = { _ in delivered += 1 }

        ticker.start()
        let firstDeadline = Date().addingTimeInterval(2)
        while !sampler.didEnterFirst, Date() < firstDeadline {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(sampler.didEnterFirst)

        // Leave and re-enter while the first visit's read is still blocked on the utility queue.
        ticker.stop()
        ticker.start()
        sampler.releaseFirst.signal()

        let deadline = Date().addingTimeInterval(2)
        while delivered == 0, Date() < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(delivered >= 1)
        ticker.stop()
    }

    @Test("Bluetooth/Wi-Fi pending flag helpers and RadioVisitToken guard stale completions")
    @MainActor
    func radioPendingFlagsAndVisitTokenGuardStaleCompletions() {
        let bt = FixtureBluetoothDevices().readDevices()
        let btPending = bt.markingPending(address: "11-22-33-44-55-66", connect: false)
        #expect(btPending.first { $0.address == "11-22-33-44-55-66" }?.flags.contains(.disconnecting) == true)
        #expect(btPending.first { $0.address != "11-22-33-44-55-66" }?.flags.contains(.disconnecting) == false)

        let wifi = FixtureWifiNetworks().readCached(access: .allowed)
        let wifiPending = wifi.markingJoining(ssid: "Office")
        #expect(wifiPending.first { $0.ssid == "Office" }?.flags.contains(.joining) == true)
        #expect(wifiPending.first { $0.ssid == "Home" }?.flags.contains(.joining) == false)

        let token = RadioVisitToken()
        let v1 = token.beginVisit()
        #expect(token.isCurrent(v1))
        token.endVisit()
        #expect(!token.isCurrent(v1))
        let v2 = token.beginVisit()
        #expect(!token.isCurrent(v1))
        #expect(token.isCurrent(v2))
    }
}

private final class BlockingFirstSampler: SystemSampler, @unchecked Sendable {
    let releaseFirst = DispatchSemaphore(value: 0)
    private let lock = NSLock()
    private var calls = 0
    private var entered = false

    var didEnterFirst: Bool {
        lock.lock()
        defer { lock.unlock() }
        return entered
    }

    func sample(includeSlow: Bool) -> MonitorSample {
        lock.lock()
        calls += 1
        let call = calls
        if call == 1 { entered = true }
        lock.unlock()
        if call == 1 {
            _ = releaseFirst.wait(timeout: .now() + 2)
        }
        return MonitorSample(
            takenAtNs: UInt64(call) * 1_000_000_000,
            cpuBusyTicks: UInt64(call) * 100,
            cpuTotalTicks: UInt64(call) * 1000,
            memoryTotalBytes: 16 * 1024 * 1024 * 1024,
            memoryUsedBytes: 8 * 1024 * 1024 * 1024,
            cpuCount: 8
        )
    }
}

private final class LockedLines: @unchecked Sendable {
    private let lock = NSLock()
    private var lines: [String] = []

    func append(_ line: String) {
        lock.lock()
        lines.append(line)
        lock.unlock()
    }

    func snapshot() -> [String] {
        lock.lock()
        defer { lock.unlock() }
        return lines
    }
}
