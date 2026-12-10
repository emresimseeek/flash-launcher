import FlashCore
import Foundation
import Testing

@testable import FlashKit

@Suite("Rates settings")
@MainActor
struct RatesSettingsTests {
    @Test("toggle writes calculator.online_rates and reverts on error")
    func onlineToggleAndError() {
        let core = FakeCore()
        core.state.withLock { $0.settings["calculator.online_rates"] = "true" }
        let model = RatesSettingsModel(core: core, openURL: { _ in })
        #expect(model.onlineRates == true)

        model.setOnlineRates(false)
        #expect(model.onlineRates == false)
        #expect(core.state.withLock { $0.settings["calculator.online_rates"] } == "false")
        #expect(model.onlineError == nil)

        core.state.withLock {
            $0.failNextWrite = FlashError(kind: .invalidArgument, message: "rejected")
        }
        model.setOnlineRates(true)
        #expect(model.onlineRates == false)
        #expect(model.onlineError == "rejected")
    }

    @Test("submit and clear API key run off the main thread and update status text")
    func submitAndClearKeyOffMainThread() async {
        let core = FakeCore()
        var opened: [URL] = []
        let model = RatesSettingsModel(core: core, openURL: { opened.append($0) })

        model.refreshStatus()
        try? await Task.sleep(for: .milliseconds(50))
        #expect(model.canStoreKey == true)
        #expect(model.statusText == "Only needed when CoinGecko limits your network.")

        model.keyInput = "CG-demo-test"
        model.submitKey()
        try? await Task.sleep(for: .milliseconds(50))
        #expect(model.hasStoredKey == true)
        #expect(model.keyInput.isEmpty)
        #expect(model.statusText == "Stored in the keychain")
        #expect(core.savedRatesKeys.count == 1)
        #expect(core.savedRatesKeys[0].key == "CG-demo-test")
        #expect(core.savedRatesKeys[0].offMainThread == true)
        #expect(core.ratesStatusCallsOffMain >= 2)

        model.status = RatesStatus(
            flags: [.online, .hostServices, .keyStored, .keyRejected], fiatDate: 0)
        #expect(model.statusText == "CoinGecko refused this key.")

        model.clearKey()
        try? await Task.sleep(for: .milliseconds(50))
        #expect(model.hasStoredKey == false)
        #expect(core.savedRatesKeys.last?.key == nil)
        #expect(core.savedRatesKeys.last?.offMainThread == true)

        model.openCoinGeckoDashboard()
        #expect(opened == [RatesSettingsModel.coinGeckoDashboardURL])
    }
}
