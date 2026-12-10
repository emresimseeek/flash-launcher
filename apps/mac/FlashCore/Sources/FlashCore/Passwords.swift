import CFlash
import Darwin
import Foundation

/// Owns a secret byte array wiped with `memset_s` on `wipe()` and `deinit`.
///
/// `@unchecked Sendable` is safe because the buffer is created on one thread, transferred across
/// the event hop, and wiped on the consumer's thread with no concurrent mutation.
public final class SecretBuffer: @unchecked Sendable, CustomStringConvertible, CustomDebugStringConvertible {
    private var bytes: [UInt8]

    public init(_ bytes: [UInt8] = []) {
        self.bytes = bytes
    }

    public convenience init(utf8 string: String) {
        self.init(Array(string.utf8))
    }

    init(copying raw: FlashStr) {
        if let ptr = raw.ptr, raw.len > 0 {
            self.bytes = Array(UnsafeBufferPointer(start: ptr, count: raw.len))
        } else {
            self.bytes = []
        }
    }

    deinit {
        wipe()
    }

    public var isEmpty: Bool { bytes.isEmpty }
    public var count: Int { bytes.count }
    public var description: String { "***" }
    public var debugDescription: String { "***" }

    /// Scoped read-only access to the underlying bytes without copying them out.
    public func withBytes<R>(_ body: (UnsafeBufferPointer<UInt8>) throws -> R) rethrows -> R {
        try bytes.withUnsafeBufferPointer(body)
    }

    /// Overwrites every byte with zero via C11 `memset_s` (guaranteed not elided by the compiler)
    /// and empties the buffer.
    public func wipe() {
        let len = bytes.count
        if len > 0 {
            bytes.withUnsafeMutableBytes { raw in
                if let base = raw.baseAddress {
                    _ = memset_s(base, raw.count, 0, raw.count)
                }
            }
        }
        bytes.removeAll(keepingCapacity: false)
    }

    /// Internal test accessor to verify bytes are zeroed in place before deallocation.
    func wipeInPlaceForTesting() -> [UInt8] {
        let len = bytes.count
        if len > 0 {
            bytes.withUnsafeMutableBytes { raw in
                if let base = raw.baseAddress {
                    _ = memset_s(base, raw.count, 0, raw.count)
                }
            }
        }
        return bytes
    }
}

/// Outcome of a password-manager secret fetch; same numbers as `FlashSecretOutcome`.
public enum SecretOutcome: UInt32, Sendable, Equatable {
    case copied = 0
    case failed = 1
}

/// Kind of secret fetched from a password manager; same numbers as `FlashSecretKind`.
public enum SecretKind: UInt32, Sendable, Equatable {
    case password = 0
    case oneTimeCode = 1
}

/// Payload for `.secretReady`. The secret is held in a `SecretBuffer` that the consumer wipes
/// immediately after writing to the pasteboard.
public struct SecretReady: Sendable {
    public let outcome: SecretOutcome
    public let runID: UInt64
    public let secret: SecretBuffer
    public let message: String
    public let kind: SecretKind
    public let clearAfterMs: UInt32

    public init(
        outcome: SecretOutcome, runID: UInt64, secret: SecretBuffer, message: String, kind: SecretKind,
        clearAfterMs: UInt32
    ) {
        self.outcome = outcome
        self.runID = runID
        self.secret = secret
        self.message = message
        self.kind = kind
        self.clearAfterMs = clearAfterMs
    }

    init(copying raw: FlashSecretReady) {
        self.outcome = SecretOutcome(rawValue: raw.outcome) ?? .failed
        self.runID = raw.run_id
        self.secret = SecretBuffer(copying: raw.secret)
        self.message = string(raw.message)
        self.kind = SecretKind(rawValue: raw.kind) ?? .password
        self.clearAfterMs = raw.clear_after_ms
    }
}

/// Lock status of the Bitwarden vault; same numbers as `FlashVaultStatus`.
public enum VaultStatus: UInt32, Sendable, Equatable {
    case locked = 0
    case unlocked = 1
}

/// Payload for `.vaultState`.
public struct VaultState: Sendable, Equatable {
    public let status: VaultStatus
    public let runID: UInt64
    public let message: String
    public let lockAfterMs: UInt64

    public init(status: VaultStatus, runID: UInt64, message: String, lockAfterMs: UInt64) {
        self.status = status
        self.runID = runID
        self.message = message
        self.lockAfterMs = lockAfterMs
    }

    init(copying raw: FlashVaultState) {
        self.status = VaultStatus(rawValue: raw.status) ?? .locked
        self.runID = raw.run_id
        self.message = string(raw.message)
        self.lockAfterMs = raw.lock_after_ms
    }
}

extension Core {
    /// Queues a secret fetch for the request id `arg` (`FlashAction.copySecret`) and returns its run id.
    public func fetchSecret(arg: String) throws(FlashError) -> UInt64 {
        var runID: UInt64 = 0
        try check { err in
            withFlashStr(arg) { rawArg in
                flash_secret_fetch(handle, rawArg, &runID, err)
            }
        }
        return runID
    }

    /// Starts unlocking Bitwarden with `masterPassword` and returns its run id. The core copies the
    /// password before returning so the caller should call `masterPassword.wipe()` immediately.
    public func unlockPasswords(_ masterPassword: SecretBuffer) throws(FlashError) -> UInt64 {
        var runID: UInt64 = 0
        try check { err in
            masterPassword.withBytes { buf in
                let raw = FlashStr(ptr: buf.baseAddress, len: buf.count)
                return flash_passwords_unlock(handle, raw, &runID, err)
            }
        }
        return runID
    }

    /// Locks Bitwarden immediately in RAM and queues `bw lock`.
    public func lockPasswords() throws(FlashError) {
        try check { err in
            flash_passwords_lock(handle, err)
        }
    }

    /// Checks Bitwarden's idle lock deadline; locks if expired or reposts the remaining time.
    public func expirePasswords() throws(FlashError) {
        try check { err in
            flash_passwords_expire(handle, err)
        }
    }

    /// Unstable test hook: overrides the executable path for `"onepassword"` or `"bitwarden"`.
    public func testSetProgram(purpose: String, path: String) throws(FlashError) {
        try check { err in
            withFlashStr(purpose) { rawPurpose in
                withFlashStr(path) { rawPath in
                    flash_test_set_program(handle, rawPurpose, rawPath, err)
                }
            }
        }
    }
}
