import FlashCore
import Foundation
import Security

/// Injected `SecItem` function references so logic tests can pin every query dictionary without
/// touching the macOS login keychain.
public struct KeychainCalls: Sendable {
    public var copyMatching: @Sendable (CFDictionary, UnsafeMutablePointer<CFTypeRef?>?) -> OSStatus
    public var add: @Sendable (CFDictionary, UnsafeMutablePointer<CFTypeRef?>?) -> OSStatus
    public var update: @Sendable (CFDictionary, CFDictionary) -> OSStatus
    public var delete: @Sendable (CFDictionary) -> OSStatus

    public init(
        copyMatching: @escaping @Sendable (CFDictionary, UnsafeMutablePointer<CFTypeRef?>?) -> OSStatus,
        add: @escaping @Sendable (CFDictionary, UnsafeMutablePointer<CFTypeRef?>?) -> OSStatus,
        update: @escaping @Sendable (CFDictionary, CFDictionary) -> OSStatus,
        delete: @escaping @Sendable (CFDictionary) -> OSStatus
    ) {
        self.copyMatching = copyMatching
        self.add = add
        self.update = update
        self.delete = delete
    }

    public static let live = KeychainCalls(
        copyMatching: { query, result in SecItemCopyMatching(query, result) },
        add: { attrs, result in SecItemAdd(attrs, result) },
        update: { query, attrs in SecItemUpdate(query, attrs) },
        delete: { query in SecItemDelete(query) }
    )
}

/// Secret store abstraction shared by `KeychainSecretStore` and `MemorySecretStore`.
public protocol SecretStore: Sendable {
    func read(key: String) throws(HostError) -> Data?
    func write(key: String, value: Data) throws(HostError)
    func delete(key: String) throws(HostError)
}

/// macOS file-based login keychain adapter over `SecItem*` (`kSecClassGenericPassword`).
///
/// Targets the file-based login keychain (no `kSecUseDataProtectionKeychain`, no `kSecAttrAccessible`)
/// so the signed app and Swift tests share one code path without a provisioning profile.
/// Must only be called off the main thread (`SecItem*` blocks the calling thread).
public final class KeychainSecretStore: SecretStore, Sendable {
    public static let defaultService = "app.flashlauncher.flash"
    public static let testService = "app.flashlauncher.flash.test"
    public static let itemLabel = "Flash account"

    public let service: String
    public let itemLabel: String
    private let calls: KeychainCalls

    public init(
        service: String = KeychainSecretStore.defaultService,
        itemLabel: String = KeychainSecretStore.itemLabel,
        calls: KeychainCalls = .live
    ) {
        self.service = service
        self.itemLabel = itemLabel
        self.calls = calls
    }

    public func read(key: String) throws(HostError) -> Data? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var result: CFTypeRef?
        let status = calls.copyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound {
            return nil
        }
        guard status == errSecSuccess else {
            throw Self.mapError(status)
        }
        guard let data = result as? Data else {
            throw HostError(status: .failed, osStatus: status)
        }
        return data
    }

    public func write(key: String, value: Data) throws(HostError) {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
        ]
        let updateAttrs: [String: Any] = [
            kSecValueData as String: value
        ]
        let updateStatus = calls.update(query as CFDictionary, updateAttrs as CFDictionary)
        if updateStatus == errSecSuccess {
            return
        }
        if updateStatus != errSecItemNotFound {
            throw Self.mapError(updateStatus)
        }
        let addQuery: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
            kSecAttrLabel as String: itemLabel,
            kSecValueData as String: value,
        ]
        let addStatus = calls.add(addQuery as CFDictionary, nil)
        guard addStatus == errSecSuccess else {
            throw Self.mapError(addStatus)
        }
    }

    public func delete(key: String) throws(HostError) {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
        ]
        let status = calls.delete(query as CFDictionary)
        if status == errSecSuccess || status == errSecItemNotFound {
            return
        }
        throw Self.mapError(status)
    }

    /// Returns `true` when an entry exists for `key` using attributes only (never `kSecReturnData`),
    /// so existence checks never decrypt secret payloads or trigger ACL prompts.
    public func contains(key: String) -> Bool {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
            kSecMatchLimit as String: kSecMatchLimitOne,
            kSecReturnAttributes as String: true,
        ]
        var result: CFTypeRef?
        return calls.copyMatching(query as CFDictionary, &result) == errSecSuccess
    }

    /// Lists all account keys under `service` using attributes only (never `kSecReturnData`),
    /// so sweeping never decrypts secret payloads or triggers ACL prompts.
    public func allAccounts() -> [String] {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecMatchLimit as String: kSecMatchLimitAll,
            kSecReturnAttributes as String: true,
        ]
        var result: CFTypeRef?
        let status = calls.copyMatching(query as CFDictionary, &result)
        guard status == errSecSuccess, let rows = result as? [[String: Any]] else {
            return []
        }
        return rows.compactMap { $0[kSecAttrAccount as String] as? String }
    }

    /// Exercises add, read, update, and delete against `service` with non-secret probe payloads,
    /// returning the four `OSStatus` codes.
    public static func probe(
        service: String,
        account: String,
        label: String,
        calls: KeychainCalls = .live
    ) -> [OSStatus] {
        let baseMatch: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        // Clean any leftover probe item first.
        _ = calls.delete(baseMatch as CFDictionary)

        let addQuery: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecAttrLabel as String: label,
            kSecValueData as String: Data("flash-probe-v1".utf8),
        ]
        let sAdd = calls.add(addQuery as CFDictionary, nil)

        var readResult: CFTypeRef?
        let readQuery: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecMatchLimit as String: kSecMatchLimitOne,
            kSecReturnData as String: true,
        ]
        let sRead = calls.copyMatching(readQuery as CFDictionary, &readResult)

        let sUpdate = calls.update(
            baseMatch as CFDictionary,
            [kSecValueData as String: Data("flash-probe-v2".utf8)] as CFDictionary
        )
        let sDelete = calls.delete(baseMatch as CFDictionary)
        return [sAdd, sRead, sUpdate, sDelete]
    }

    /// Removes every generic password stored under this store's `service` (used by `.test` teardown).
    public func deleteAllForService() {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
        ]
        _ = calls.delete(query as CFDictionary)
    }

    static func mapError(_ status: OSStatus) -> HostError {
        switch status {
        case errSecInteractionNotAllowed, errSecAuthFailed, errSecUserCanceled:
            return HostError(status: .denied, osStatus: status)
        default:
            return HostError(status: .failed, osStatus: status)
        }
    }
}
