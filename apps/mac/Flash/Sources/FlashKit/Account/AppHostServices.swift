import FlashCore
import Foundation

/// Snapshot of host-services call counts for timing-mode verification.
public struct HostServiceCounts: Sendable, Equatable {
    public let secretReads: Int
    public let secretWrites: Int
    public let proxyReads: Int
}

/// Joins a `SecretStore` and `SystemProxyReader` into `CoreHostServices` with thread-safe call
/// counters (no network counter needed in the shipped core).
public final class AppHostServices: CoreHostServices, @unchecked Sendable {
    private let secrets: SecretStore
    private let proxy: SystemProxyReader
    private let lock = NSLock()
    private var secretReadCount = 0
    private var secretWriteCount = 0
    private var proxyReadCount = 0

    public init(secrets: SecretStore, proxy: SystemProxyReader = SystemProxyReader()) {
        self.secrets = secrets
        self.proxy = proxy
    }

    public var counts: HostServiceCounts {
        lock.lock()
        defer { lock.unlock() }
        return HostServiceCounts(
            secretReads: secretReadCount,
            secretWrites: secretWriteCount,
            proxyReads: proxyReadCount
        )
    }

    public func readSecret(key: String) throws(HostError) -> Data? {
        lock.lock()
        secretReadCount += 1
        lock.unlock()
        return try secrets.read(key: key)
    }

    public func writeSecret(key: String, value: Data) throws(HostError) {
        lock.lock()
        secretWriteCount += 1
        lock.unlock()
        try secrets.write(key: key, value: value)
    }

    public func deleteSecret(key: String) throws(HostError) {
        try secrets.delete(key: key)
    }

    public func readProxySettings() throws(HostError) -> String {
        lock.lock()
        proxyReadCount += 1
        lock.unlock()
        return proxy.readText()
    }
}
