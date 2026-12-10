import Foundation
import Security

/// Required byte length of the per-core random key passed in `FlashConfig.random_key`.
public let randomKeyLength = 32

/// Testable seam over `SecRandomCopyBytes`.
public typealias RandomBytesProvider = (_ count: Int, _ buffer: UnsafeMutableRawPointer) -> OSStatus

/// Outcome of reading a 32-byte key from `SecRandomCopyBytes`.
public enum RandomKeyResult: Equatable, Sendable {
    case success([UInt8])
    case failure(OSStatus)
}

/// Reads `randomKeyLength` cryptographically secure bytes from the OS generator.
public func generateRandomKey(
    provider: RandomBytesProvider = { count, buffer in
        SecRandomCopyBytes(kSecRandomDefault, count, buffer)
    }
) -> RandomKeyResult {
    var bytes = [UInt8](repeating: 0, count: randomKeyLength)
    let status = bytes.withUnsafeMutableBytes { raw -> OSStatus in
        guard let base = raw.baseAddress else { return errSecParam }
        return provider(randomKeyLength, base)
    }
    guard status == errSecSuccess else {
        zeroBuffer(&bytes)
        return .failure(status)
    }
    return .success(bytes)
}

/// Overwrites `bytes` with zeros so key material does not linger in the app's buffer after core start.
public func zeroBuffer(_ bytes: inout [UInt8]) {
    _ = bytes.withUnsafeMutableBytes { raw in
        raw.initializeMemory(as: UInt8.self, repeating: 0)
    }
}
