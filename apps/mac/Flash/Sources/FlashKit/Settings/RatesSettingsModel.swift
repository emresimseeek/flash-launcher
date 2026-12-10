import AppKit
import FlashCore
import Foundation
import Observation

/// Settings model for online currency rates, public IP, and the optional CoinGecko Demo API key.
@MainActor
@Observable
public final class RatesSettingsModel {
    public static let coinGeckoDashboardURL = URL(string: "https://www.coingecko.com/en/developers/dashboard")!

    private var core: any CoreClient
    private let openURL: @MainActor (URL) -> Void

    public var onlineRates = true
    public var keyInput = ""
    public var status = RatesStatus(flags: [], fiatDate: 0)
    public var isSavingKey = false
    public var onlineError: String?
    public var keyError: String?

    public init(
        core: any CoreClient,
        openURL: @escaping @MainActor (URL) -> Void = { url in
            NSWorkspace.shared.open(url)
        }
    ) {
        self.core = core
        self.openURL = openURL
        reload()
    }

    public var canStoreKey: Bool {
        status.flags.contains(.hostServices)
    }

    public var hasStoredKey: Bool {
        status.flags.contains(.keyStored)
    }

    public var statusText: String {
        if status.flags.contains(.keyRejected) {
            return "CoinGecko refused this key."
        }
        if status.flags.contains(.keyStored) {
            return "Stored in the keychain"
        }
        return "Only needed when CoinGecko limits your network."
    }

    public func reload() {
        onlineRates = core.boolSetting("calculator.online_rates") ?? true
    }

    public func setOnlineRates(_ on: Bool) {
        let previous = onlineRates
        onlineRates = on
        onlineError = nil
        do {
            try core.setSetting("calculator.online_rates", on ? "true" : "false")
        } catch {
            onlineRates = previous
            onlineError = error.message
        }
    }

    /// Reads `ratesStatus()` off the main thread and publishes the result on `@MainActor`.
    public func refreshStatus() {
        let client = core
        Task.detached(priority: .userInitiated) {
            let loaded = try? client.ratesStatus()
            await MainActor.run { [weak self] in
                guard let self, let loaded else { return }
                self.status = loaded
            }
        }
    }

    /// Saves `keyInput` in the OS keychain off the main thread, then refreshes `ratesStatus()`.
    public func submitKey() {
        let trimmed = keyInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !isSavingKey else { return }
        isSavingKey = true
        keyError = nil
        let client = core
        Task.detached(priority: .userInitiated) {
            do {
                try client.setRatesKey(trimmed)
                let updated = try client.ratesStatus()
                await MainActor.run { [weak self] in
                    guard let self else { return }
                    self.status = updated
                    self.keyInput = ""
                    self.isSavingKey = false
                }
            } catch {
                let message = (error as? FlashError)?.message ?? error.localizedDescription
                await MainActor.run { [weak self] in
                    guard let self else { return }
                    self.keyError = message
                    self.isSavingKey = false
                }
            }
        }
    }

    /// Deletes the stored CoinGecko API key off the main thread and refreshes `ratesStatus()`.
    public func clearKey() {
        guard !isSavingKey else { return }
        isSavingKey = true
        keyError = nil
        let client = core
        Task.detached(priority: .userInitiated) {
            do {
                try client.setRatesKey(nil)
                let updated = try client.ratesStatus()
                await MainActor.run { [weak self] in
                    guard let self else { return }
                    self.status = updated
                    self.isSavingKey = false
                }
            } catch {
                let message = (error as? FlashError)?.message ?? error.localizedDescription
                await MainActor.run { [weak self] in
                    guard let self else { return }
                    self.keyError = message
                    self.isSavingKey = false
                }
            }
        }
    }

    public func openCoinGeckoDashboard() {
        openURL(Self.coinGeckoDashboardURL)
    }

    /// Drops the core reference when the Settings window closes.
    public func detach() {
        core = UnavailableCore()
    }
}
