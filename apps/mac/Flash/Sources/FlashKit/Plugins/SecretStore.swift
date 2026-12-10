import Foundation
import Security
import Synchronization

/// Persistent store for external plugin secret preference values.
/// Implementations must be safe to call from any thread and must never log secret values.
public protocol PluginSecretStore: Sendable {
    /// Reads the stored secret value for `(pluginId, key)`, or `nil` if not stored.
    func read(pluginId: String, key: String) -> String?
    /// Returns `true` if a secret is stored for `(pluginId, key)` by checking attributes only
    /// (never reading secret payloads or triggering Keychain payload decryption).
    func contains(pluginId: String, key: String) -> Bool
    /// Stores or updates the secret value for `(pluginId, key)`.
    func write(pluginId: String, key: String, value: String) throws
    /// Removes the secret value for `(pluginId, key)` if present.
    func delete(pluginId: String, key: String) throws
    /// Removes all secret values belonging to `pluginId`.
    func deleteAll(pluginId: String) throws
    /// Returns the set of plugin IDs that currently have at least one stored secret.
    /// Must inspect attributes only and never read secret payloads.
    func allPluginIds() -> Set<String>
}

/// Errors reported by `PluginKeychainSecretStore`. Never includes secret values.
public struct PluginSecretStoreError: Error, Sendable, Equatable {
    public let status: OSStatus
    public let message: String

    public init(status: OSStatus) {
        self.status = status
        self.message =
            (SecCopyErrorMessageString(status, nil) as String?)
            ?? "Keychain error (\(status))"
    }
}

/// File-based macOS login Keychain store for plugin secret preferences, backed by `KeychainSecretStore`.
/// Intentionally omits `kSecUseDataProtectionKeychain` so ad-hoc / Apple Development signed
/// builds without a provisioning profile work identically to notarised releases.
public final class PluginKeychainSecretStore: PluginSecretStore {
    public static let defaultService = "app.flashlauncher.flash.plugin-setting"
    public static let probeService = "app.flashlauncher.flash.probe"
    public static let itemLabel = "Flash Plugin Setting"
    private let store: KeychainSecretStore

    public init(service: String = PluginKeychainSecretStore.defaultService, calls: KeychainCalls = .live) {
        self.store = KeychainSecretStore(service: service, itemLabel: Self.itemLabel, calls: calls)
    }

    private func account(pluginId: String, key: String) -> String {
        "\(pluginId)#\(key)"
    }

    public func read(pluginId: String, key: String) -> String? {
        guard let data = try? store.read(key: account(pluginId: pluginId, key: key)) else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }

    public func contains(pluginId: String, key: String) -> Bool {
        store.contains(key: account(pluginId: pluginId, key: key))
    }

    public func write(pluginId: String, key: String, value: String) throws {
        do {
            try store.write(key: account(pluginId: pluginId, key: key), value: Data(value.utf8))
        } catch {
            throw PluginSecretStoreError(status: error.osStatus)
        }
    }

    public func delete(pluginId: String, key: String) throws {
        do {
            try store.delete(key: account(pluginId: pluginId, key: key))
        } catch {
            throw PluginSecretStoreError(status: error.osStatus)
        }
    }

    public func deleteAll(pluginId: String) throws {
        let prefix = "\(pluginId)#"
        for acct in store.allAccounts() where acct.hasPrefix(prefix) {
            do {
                try store.delete(key: acct)
            } catch {
                throw PluginSecretStoreError(status: error.osStatus)
            }
        }
    }

    public func allPluginIds() -> Set<String> {
        var ids = Set<String>()
        for acct in store.allAccounts() {
            if let hash = acct.firstIndex(of: "#") {
                ids.insert(String(acct[..<hash]))
            }
        }
        return ids
    }

    /// Exercises add, read, update, and delete against `probeService` with a non-secret test value,
    /// returning the four `OSStatus` codes. Used by `--probe-keychain`.
    public static func probeKeychain(calls: KeychainCalls = .live) -> [OSStatus] {
        KeychainSecretStore.probe(
            service: probeService,
            account: "probe#key",
            label: "Flash Keychain Probe",
            calls: calls
        )
    }
}

/// Thread-safe in-memory `PluginSecretStore` used by automated tests and `--secret-store memory`.
public final class PluginMemorySecretStore: PluginSecretStore {
    private let values = Mutex<[String: [String: String]]>([:])
    private let readCountBox = Mutex<Int>(0)
    private let allIdsCountBox = Mutex<Int>(0)

    public init(_ initial: [String: [String: String]] = [:]) {
        values.withLock { $0 = initial }
    }

    public var readCount: Int { readCountBox.withLock { $0 } }
    public var allPluginIdsCount: Int { allIdsCountBox.withLock { $0 } }

    public func read(pluginId: String, key: String) -> String? {
        readCountBox.withLock { $0 += 1 }
        return values.withLock { $0[pluginId]?[key] }
    }

    public func contains(pluginId: String, key: String) -> Bool {
        values.withLock { $0[pluginId]?[key] != nil }
    }

    public func write(pluginId: String, key: String, value: String) throws {
        values.withLock { $0[pluginId, default: [:]][key] = value }
    }

    public func delete(pluginId: String, key: String) throws {
        values.withLock {
            $0[pluginId]?[key] = nil
            if $0[pluginId]?.isEmpty == true {
                $0[pluginId] = nil
            }
        }
    }

    public func deleteAll(pluginId: String) throws {
        values.withLock { $0[pluginId] = nil }
    }

    public func allPluginIds() -> Set<String> {
        allIdsCountBox.withLock { $0 += 1 }
        return values.withLock { Set($0.keys) }
    }
}
