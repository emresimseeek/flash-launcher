import FlashCore
import Foundation
import Observation

/// Settings state for the Web Panel group (`[web] history`, Clear Web History, Clear Website Data).
@MainActor
@Observable
public final class WebSettingsModel {
    public static let clearHistoryQuestion = "Clear all web panel history? This cannot be undone."
    public static let clearWebsiteDataQuestion =
        "Clear all cookies, caches, and site data stored by Flash's web panel?"

    @ObservationIgnored private var core: any CoreClient
    @ObservationIgnored public var log: LogSink?
    @ObservationIgnored public var freeWebPanel: @MainActor () -> Void
    @ObservationIgnored private let removeWebsiteData: @Sendable () async throws -> Void

    public var keepHistory: Bool = true
    public var isAskingToClearHistory = false
    public var isAskingToClearWebsiteData = false
    public var historyStatusText: String?
    public var websiteDataStatusText: String?
    public var errorText: String?

    public init(
        core: any CoreClient,
        freeWebPanel: @escaping @MainActor () -> Void = {},
        removeWebsiteData: @escaping @Sendable () async throws -> Void = { try await WebKitHost.clearWebsiteData() }
    ) {
        self.core = core
        self.freeWebPanel = freeWebPanel
        self.removeWebsiteData = removeWebsiteData
        reload()
    }

    public func reload() {
        let raw = (try? core.setting("web.history")) ?? "true"
        keepHistory = raw.trimmingCharacters(in: .whitespacesAndNewlines) != "false"
    }

    public func setKeepHistory(_ on: Bool) {
        keepHistory = on
        errorText = nil
        do {
            try core.setSetting("web.history", on ? "true" : "false")
        } catch {
            errorText = error.message
            reload()
        }
    }

    public func confirmClearHistory() {
        errorText = nil
        historyStatusText = nil
        let core = self.core
        Task {
            do {
                let removed = try await Task.detached(priority: .userInitiated) {
                    try core.webHistoryClear()
                }.value
                await MainActor.run {
                    self.historyStatusText =
                        removed == 1 ? "Cleared 1 entry." : "Cleared \(removed) entries."
                }
            } catch let err as FlashError {
                await MainActor.run { self.errorText = err.message }
            } catch {
                await MainActor.run { self.errorText = "Could not clear web history." }
            }
        }
    }

    public func confirmClearWebsiteData() {
        errorText = nil
        websiteDataStatusText = nil
        // Release any active WKWebView using the data store before removing it from disk.
        freeWebPanel()
        let remove = self.removeWebsiteData
        Task {
            do {
                try await remove()
                await MainActor.run {
                    self.websiteDataStatusText = "Website data cleared."
                }
            } catch {
                let nsError = error as NSError
                log?.write(.warn, "website data clear failed: \(nsError.domain) \(nsError.code)")
                await MainActor.run {
                    self.errorText = "Could not clear website data."
                }
            }
        }
    }

    public func detach() {
        core = UnavailableCore()
        freeWebPanel = {}
    }
}
