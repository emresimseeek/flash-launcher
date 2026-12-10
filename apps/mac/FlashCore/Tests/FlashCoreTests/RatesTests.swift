import Foundation
import Testing

@testable import FlashCore
@testable import FlashTestSupport

private final class RatesFakeHost: CoreHostServices, @unchecked Sendable {
    private let lock = NSLock()
    var secrets: [String: Data] = [:]

    func readSecret(key: String) throws(HostError) -> Data? {
        lock.lock()
        defer { lock.unlock() }
        return secrets[key]
    }

    func writeSecret(key: String, value: Data) throws(HostError) {
        lock.lock()
        defer { lock.unlock() }
        secrets[key] = value
    }

    func deleteSecret(key: String) throws(HostError) {
        lock.lock()
        defer { lock.unlock() }
        secrets.removeValue(forKey: key)
    }

    func readProxySettings() throws(HostError) -> String { "" }
}

@Suite("Rates bridge")
struct RatesTests {
    @Test("core without rates feature reads empty flags")
    func statusWithoutFeature() throws {
        let scratch = Scratch("rates-off")
        let core = try Core(dataDirectory: scratch.url) { _ in }
        let status = try core.ratesStatus()
        #expect(status.flags.isEmpty)
        #expect(status.fiatDate == 0)
    }

    @Test("core with rates feature and host services roundtrips API key and locale currency")
    func keyRoundtripAndLocaleCurrency() throws {
        let scratch = Scratch("rates-on")
        let host = RatesFakeHost()
        let core = try Core(dataDirectory: scratch.url, features: [.rates], hostServices: host) { _ in }

        let initial = try core.ratesStatus()
        #expect(initial.flags == [.online, .hostServices])

        try core.setRatesKey("CG-demo-swift-test")
        let afterStore = try core.ratesStatus()
        #expect(afterStore.flags == [.online, .hostServices, .keyStored])

        try core.setRatesKey(nil)
        let afterClear = try core.ratesStatus()
        #expect(afterClear.flags == [.online, .hostServices])

        try core.setLocale(timeZone: "Europe/Istanbul", hourCycle: .twentyFour, currency: "TRY")
    }
}
