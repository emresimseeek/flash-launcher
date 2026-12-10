import Foundation
import Testing

@testable import FlashCore
@testable import FlashTestSupport

private final class FakeHostServices: CoreHostServices, @unchecked Sendable {
    private let lock = NSLock()
    var secrets: [String: Data] = [:]
    var proxyText = ""
    var failWith: HostError?
    var calls = 0

    func readSecret(key: String) throws(HostError) -> Data? {
        lock.lock()
        defer { lock.unlock() }
        calls += 1
        if let err = failWith { throw err }
        return secrets[key]
    }

    func writeSecret(key: String, value: Data) throws(HostError) {
        lock.lock()
        defer { lock.unlock() }
        calls += 1
        if let err = failWith { throw err }
        secrets[key] = value
    }

    func deleteSecret(key: String) throws(HostError) {
        lock.lock()
        defer { lock.unlock() }
        calls += 1
        if let err = failWith { throw err }
        secrets.removeValue(forKey: key)
    }

    func readProxySettings() throws(HostError) -> String {
        lock.lock()
        defer { lock.unlock() }
        calls += 1
        if let err = failWith { throw err }
        return proxyText
    }
}

@Suite("Account bridge")
struct AccountTests {
    @Test("fresh core with host services reads signed out and passes roundtrip")
    func freshCoreRoundtrip() throws {
        let scratch = Scratch("account-roundtrip")
        let host = FakeHostServices()
        host.proxyText = "https=proxy.local:8080\n"
        let core = try Core(dataDirectory: scratch.url, hostServices: host) { _ in }

        let rec = try core.account()
        #expect(rec.state == .signedOut)
        #expect(rec.reason == .none)
        #expect(rec.flags.isEmpty)

        try core.testHostServicesRoundtrip()
        #expect(host.secrets.isEmpty)
        #expect(host.calls == 5)
    }

    @Test("throwing host services maps to FLASH_HOST_FAILED with OS status")
    func throwingHostMapsError() throws {
        let scratch = Scratch("account-throw")
        let host = FakeHostServices()
        host.failWith = HostError(status: .failed, osStatus: -25299)
        let core = try Core(dataDirectory: scratch.url, hostServices: host) { _ in }

        #expect(throws: FlashError.self) {
            try core.testHostServicesRoundtrip()
        }
    }

    @Test("closed core never calls host services")
    func closedCoreNeverCallsHost() throws {
        let scratch = Scratch("account-closed")
        let host = FakeHostServices()
        do {
            let core = try Core(dataDirectory: scratch.url, hostServices: host) { _ in }
            _ = try core.account()
        }
        let callsAfterClose = host.calls
        #expect(callsAfterClose == 0)
    }

    @Test("core with sync flag and random key reads initial off sync record and empty conflicts")
    func syncBridgeRoundtrip() throws {
        let scratch = Scratch("sync-bridge")
        let host = FakeHostServices()
        let key = [UInt8](repeating: 0x42, count: 32)
        let core = try Core(
            dataDirectory: scratch.url,
            features: [.sync],
            randomKey: key,
            hostServices: host
        ) { _ in }

        let rec = try core.sync()
        #expect(rec.state == .off)
        #expect(rec.reason == .none)
        #expect(!rec.flags.contains(.enabled))
        #expect(rec.flags.contains(.settings))
        #expect(rec.itemsLimit == 5_000)

        let conflicts = try core.syncConflicts()
        #expect(conflicts.isEmpty)

        try core.requestSync(.shown)
        try core.requestSync(.now)
    }
}
