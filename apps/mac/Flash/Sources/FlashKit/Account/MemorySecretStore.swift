import FlashCore
import Foundation

/// Thread-safe in-memory secret store used in timing mode (`--secret-store memory`) so real-app
/// runs never touch the login keychain unless a step explicitly requests `keychain-test`.
public final class MemorySecretStore: SecretStore, @unchecked Sendable {
    private let lock = NSLock()
    private var items: [String: Data] = [:]

    public init(initial: [String: Data] = [:]) {
        self.items = initial
    }

    public func read(key: String) throws(HostError) -> Data? {
        lock.lock()
        defer { lock.unlock() }
        return items[key]
    }

    public func write(key: String, value: Data) throws(HostError) {
        lock.lock()
        defer { lock.unlock() }
        items[key] = value
    }

    public func delete(key: String) throws(HostError) {
        lock.lock()
        defer { lock.unlock() }
        items.removeValue(forKey: key)
    }
}
