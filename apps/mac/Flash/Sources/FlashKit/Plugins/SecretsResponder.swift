import Dispatch
import FlashCore
import Foundation
import Synchronization

/// Answers `pluginSecretsWanted` events off the main thread and sweeps orphan keychain entries
/// whenever the installed plugin set shrinks (never at launch and never while any plugin is unsettled).
public final class SecretsResponder: Sendable {
    public let store: PluginSecretStore
    private let queue = DispatchQueue(label: "app.flashlauncher.flash.plugin-secrets", qos: .userInitiated)
    private let lastKnownIds = Mutex<Set<String>?>(nil)

    public init(store: PluginSecretStore) {
        self.store = store
    }

    /// Reads all secret keys declared by `pluginId` from `store` off the main thread and hands
    /// each value (or `""` if absent) to `core.providePluginSecret`. Never logs values or keys.
    public func handleSecretsWanted(pluginId: String, core: CoreClient, completion: (@Sendable () -> Void)? = nil) {
        let store = self.store
        queue.async {
            defer { completion?() }
            guard let settings = try? core.pluginSettings(pluginId) else { return }
            for setting in settings where setting.kind == .secret {
                let value = store.read(pluginId: pluginId, key: setting.key) ?? ""
                try? core.providePluginSecret(pluginId, key: setting.key, value: value)
            }
        }
    }

    /// Saves a secret value to `store` and delivers it to `core` off the main thread.
    public func saveSecret(
        pluginId: String, key: String, value: String, core: CoreClient,
        completion: (@MainActor @Sendable (Error?) -> Void)? = nil
    ) {
        let store = self.store
        queue.async {
            do {
                if value.isEmpty {
                    try store.delete(pluginId: pluginId, key: key)
                } else {
                    try store.write(pluginId: pluginId, key: key, value: value)
                }
                try core.providePluginSecret(pluginId, key: key, value: value)
                if let completion {
                    Task { @MainActor in completion(nil) }
                }
            } catch {
                if let completion {
                    Task { @MainActor in completion(error) }
                }
            }
        }
    }

    /// Deletes all secrets for a removed plugin off the main thread.
    public func removeSecrets(pluginId: String, completion: (@Sendable () -> Void)? = nil) {
        let store = self.store
        queue.async {
            defer { completion?() }
            try? store.deleteAll(pluginId: pluginId)
        }
    }

    /// Observes the latest installed plugin list. Makes zero store calls at launch; sweeps orphan
    /// secrets only when every entry is settled and the installed ID set has changed after the
    /// initial settled list.
    public func observePlugins(_ plugins: [InstalledPlugin], completion: (@Sendable () -> Void)? = nil) {
        if plugins.contains(where: Self.isUnsettled) {
            completion?()
            return
        }
        let currentIds = Set(plugins.map(\.id).filter { !$0.isEmpty })
        let shouldSweep: Bool = lastKnownIds.withLock { previous in
            guard let prev = previous else {
                previous = currentIds
                return false
            }
            if prev == currentIds {
                return false
            }
            previous = currentIds
            return true
        }
        guard shouldSweep else {
            completion?()
            return
        }
        let store = self.store
        queue.async {
            defer { completion?() }
            let storedIds = store.allPluginIds()
            for orphan in storedIds where !currentIds.contains(orphan) {
                try? store.deleteAll(pluginId: orphan)
            }
        }
    }

    /// A plugin whose manifest cannot be read right now (broken, too new, still arriving, edited
    /// or failing to start) may be listed without its id, so its secrets would look orphaned
    /// although the plugin is still installed.
    private static func isUnsettled(_ plugin: InstalledPlugin) -> Bool {
        if plugin.id.isEmpty {
            return true
        }
        switch plugin.state {
        case .loading, .invalid, .needsNewerFlash, .downloading, .changed, .startFailed:
            return true
        default:
            return false
        }
    }
}
