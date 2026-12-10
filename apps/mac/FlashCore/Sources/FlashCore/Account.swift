import CFlash
import Foundation

/// Status codes returned by `CoreHostServices` implementations to the Rust core.
public enum HostStatus: UInt32, Sendable, Equatable {
    case ok = 0
    case notFound = 1
    case denied = 2
    case tooLarge = 3
    case failed = 4
}

/// Error thrown by a `CoreHostServices` method, carrying the mapped status and OS error number.
public struct HostError: Error, Sendable, Equatable {
    public let status: HostStatus
    public let osStatus: Int32

    public init(status: HostStatus, osStatus: Int32 = 0) {
        self.status = status
        self.osStatus = osStatus
    }
}

/// App-provided OS keychain and proxy-settings callbacks invoked from the core's cloud thread.
public protocol CoreHostServices: Sendable {
    /// Reads the secret under `key`, returning `nil` when not found.
    func readSecret(key: String) throws(HostError) -> Data?
    /// Replaces or inserts `value` under `key`.
    func writeSecret(key: String, value: Data) throws(HostError)
    /// Deletes `key`; deleting a missing key succeeds.
    func deleteSecret(key: String) throws(HostError)
    /// Reads the OS proxy settings as plain UTF-8 `key=value` lines.
    func readProxySettings() throws(HostError) -> String
}

/// Lifecycle state of the Flash account. Unknown values from a newer core map to `.signedOut`.
public enum AccountState: UInt32, Sendable, Equatable {
    case signedOut = 0
    case starting = 1
    case awaitingApproval = 2
    case signedIn = 3
    case signingOut = 4

    init(native: UInt32) {
        self = AccountState(rawValue: native) ?? .signedOut
    }
}

/// Why the last account operation failed or the user was signed out. Unknown values map to `.server`.
public enum AccountReason: UInt32, Sendable, Equatable {
    case none = 0
    case offline = 1
    case proxy = 2
    case proxyAutoUnsupported = 3
    case tls = 4
    case declined = 5
    case codeExpired = 6
    case sessionEnded = 7
    case secretStore = 8
    case server = 9
    case rateLimited = 10
    case signOutUnreached = 11

    init(native: UInt32) {
        self = AccountReason(rawValue: native) ?? .server
    }
}

/// Bitmask of account flags (`FLASH_ACCOUNT_FLAG_*`).
public struct AccountFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let server = AccountFlags(rawValue: UInt32(FLASH_ACCOUNT_FLAG_SERVER))
    public static let developmentServer = AccountFlags(rawValue: UInt32(FLASH_ACCOUNT_FLAG_DEVELOPMENT_SERVER))
    public static let stale = AccountFlags(rawValue: UInt32(FLASH_ACCOUNT_FLAG_STALE))
    public static let twoFactor = AccountFlags(rawValue: UInt32(FLASH_ACCOUNT_FLAG_TWO_FACTOR))
    public static let deletionPending = AccountFlags(rawValue: UInt32(FLASH_ACCOUNT_FLAG_DELETION_PENDING))
    public static let recoveryWaiting = AccountFlags(rawValue: UInt32(FLASH_ACCOUNT_FLAG_RECOVERY_WAITING))
    public static let recoveryDue = AccountFlags(rawValue: UInt32(FLASH_ACCOUNT_FLAG_RECOVERY_DUE))
    public static let emailChangeOpen = AccountFlags(rawValue: UInt32(FLASH_ACCOUNT_FLAG_EMAIL_CHANGE_OPEN))
}

/// One-shot notice bits delivered on `FlashEvent.accountChanged` (`FLASH_ACCOUNT_NOTICE_*`).
public struct AccountNotices: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let recoveryWaiting = AccountNotices(rawValue: UInt32(FLASH_ACCOUNT_NOTICE_RECOVERY_WAITING))
    public static let recoveryDue = AccountNotices(rawValue: UInt32(FLASH_ACCOUNT_NOTICE_RECOVERY_DUE))
}

/// Snapshot of the Flash account returned by `Core.account()`. Never holds tokens.
public struct AccountRecord: Sendable, Equatable {
    public let state: AccountState
    public let reason: AccountReason
    public let flags: AccountFlags
    public let backupCodesLeft: UInt32
    public let codeExpiresAt: Int64
    public let checkedAt: Int64
    public let deletionPurgeAt: Int64
    public let recoveryRequestedAt: Int64
    public let recoveryCompletesAt: Int64
    public let emailChangedAt: Int64
    public let emailRevertUntil: Int64
    public let hostStatus: Int32
    public let email: String
    public let userCode: String
    public let verificationURI: String
    public let verificationURIComplete: String
    public let manageURL: String
    public let serverOrigin: String

    public init(
        state: AccountState = .signedOut,
        reason: AccountReason = .none,
        flags: AccountFlags = [],
        backupCodesLeft: UInt32 = 0,
        codeExpiresAt: Int64 = 0,
        checkedAt: Int64 = 0,
        deletionPurgeAt: Int64 = 0,
        recoveryRequestedAt: Int64 = 0,
        recoveryCompletesAt: Int64 = 0,
        emailChangedAt: Int64 = 0,
        emailRevertUntil: Int64 = 0,
        hostStatus: Int32 = 0,
        email: String = "",
        userCode: String = "",
        verificationURI: String = "",
        verificationURIComplete: String = "",
        manageURL: String = "",
        serverOrigin: String = ""
    ) {
        self.state = state
        self.reason = reason
        self.flags = flags
        self.backupCodesLeft = backupCodesLeft
        self.codeExpiresAt = codeExpiresAt
        self.checkedAt = checkedAt
        self.deletionPurgeAt = deletionPurgeAt
        self.recoveryRequestedAt = recoveryRequestedAt
        self.recoveryCompletesAt = recoveryCompletesAt
        self.emailChangedAt = emailChangedAt
        self.emailRevertUntil = emailRevertUntil
        self.hostStatus = hostStatus
        self.email = email
        self.userCode = userCode
        self.verificationURI = verificationURI
        self.verificationURIComplete = verificationURIComplete
        self.manageURL = manageURL
        self.serverOrigin = serverOrigin
    }
}

final class HostServicesBox: Sendable {
    let services: CoreHostServices

    init(_ services: CoreHostServices) {
        self.services = services
    }

    func makeNativeTable(pointer: UnsafeMutableRawPointer) -> FlashHostServices {
        FlashHostServices(
            struct_size: UInt32(MemoryLayout<FlashHostServices>.size),
            ctx: pointer,
            secret_read: hostSecretReadTrampoline,
            secret_write: hostSecretWriteTrampoline,
            secret_delete: hostSecretDeleteTrampoline,
            proxy_read: hostProxyReadTrampoline
        )
    }
}

private let hostSecretReadTrampoline:
    @convention(c) (
        UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int, UnsafeMutablePointer<UInt8>?, Int,
        UnsafeMutablePointer<Int>?, UnsafeMutablePointer<Int32>?
    ) -> UInt32 = { ctx, keyPtr, keyLen, buf, bufCap, outLen, outOsStatus in
        outLen?.pointee = 0
        outOsStatus?.pointee = 0
        guard let ctx, let keyPtr, let buf, let outLen else { return UInt32(FLASH_HOST_FAILED) }
        let services = Unmanaged<HostServicesBox>.fromOpaque(ctx).takeUnretainedValue().services
        let key = String(decoding: UnsafeBufferPointer(start: keyPtr, count: keyLen), as: UTF8.self)
        do {
            guard let data = try services.readSecret(key: key) else {
                return UInt32(FLASH_HOST_NOT_FOUND)
            }
            guard data.count <= bufCap else {
                return UInt32(FLASH_HOST_TOO_LARGE)
            }
            data.copyBytes(to: buf, count: data.count)
            outLen.pointee = data.count
            return UInt32(FLASH_HOST_OK)
        } catch let error as HostError {
            outOsStatus?.pointee = error.osStatus
            return error.status.rawValue
        } catch {
            outOsStatus?.pointee = 0
            return UInt32(FLASH_HOST_FAILED)
        }
    }

private let hostSecretWriteTrampoline:
    @convention(c) (
        UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int,
        UnsafeMutablePointer<Int32>?
    ) -> UInt32 = { ctx, keyPtr, keyLen, valPtr, valLen, outOsStatus in
        outOsStatus?.pointee = 0
        guard let ctx, let keyPtr, let valPtr else { return UInt32(FLASH_HOST_FAILED) }
        let services = Unmanaged<HostServicesBox>.fromOpaque(ctx).takeUnretainedValue().services
        let key = String(decoding: UnsafeBufferPointer(start: keyPtr, count: keyLen), as: UTF8.self)
        let data = Data(bytes: valPtr, count: valLen)
        do {
            try services.writeSecret(key: key, value: data)
            return UInt32(FLASH_HOST_OK)
        } catch let error as HostError {
            outOsStatus?.pointee = error.osStatus
            return error.status.rawValue
        } catch {
            outOsStatus?.pointee = 0
            return UInt32(FLASH_HOST_FAILED)
        }
    }

private let hostSecretDeleteTrampoline:
    @convention(c) (
        UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int, UnsafeMutablePointer<Int32>?
    ) -> UInt32 = { ctx, keyPtr, keyLen, outOsStatus in
        outOsStatus?.pointee = 0
        guard let ctx, let keyPtr else { return UInt32(FLASH_HOST_FAILED) }
        let services = Unmanaged<HostServicesBox>.fromOpaque(ctx).takeUnretainedValue().services
        let key = String(decoding: UnsafeBufferPointer(start: keyPtr, count: keyLen), as: UTF8.self)
        do {
            try services.deleteSecret(key: key)
            return UInt32(FLASH_HOST_OK)
        } catch let error as HostError {
            outOsStatus?.pointee = error.osStatus
            return error.status.rawValue
        } catch {
            outOsStatus?.pointee = 0
            return UInt32(FLASH_HOST_FAILED)
        }
    }

private let hostProxyReadTrampoline:
    @convention(c) (
        UnsafeMutableRawPointer?, UnsafeMutablePointer<UInt8>?, Int, UnsafeMutablePointer<Int>?,
        UnsafeMutablePointer<Int32>?
    ) -> UInt32 = { ctx, buf, bufCap, outLen, outOsStatus in
        outLen?.pointee = 0
        outOsStatus?.pointee = 0
        guard let ctx, let buf, let outLen else { return UInt32(FLASH_HOST_FAILED) }
        let services = Unmanaged<HostServicesBox>.fromOpaque(ctx).takeUnretainedValue().services
        do {
            let text = try services.readProxySettings()
            let bytes = Array(text.utf8)
            guard bytes.count <= bufCap else {
                return UInt32(FLASH_HOST_TOO_LARGE)
            }
            bytes.withUnsafeBufferPointer { src in
                if let base = src.baseAddress {
                    buf.update(from: base, count: bytes.count)
                }
            }
            outLen.pointee = bytes.count
            return UInt32(FLASH_HOST_OK)
        } catch let error as HostError {
            outOsStatus?.pointee = error.osStatus
            return error.status.rawValue
        } catch {
            outOsStatus?.pointee = 0
            return UInt32(FLASH_HOST_FAILED)
        }
    }

extension Core {
    /// Lock-free read of the current Flash account state and record.
    public func account() throws(FlashError) -> AccountRecord {
        var raw: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_account_get(handle, &raw, $0) }
        return try ListBlock.read(
            raw, kind: FLASH_LIST_KIND_ACCOUNT.rawValue,
            minimumRecordSize: MemoryLayout<FlashAccountRecord>.size
        ) { block throws(FlashError) in
            guard block.count == 1 else {
                throw FlashError(kind: .internal, message: "account list block did not contain 1 record")
            }
            let rec = block.record(0, as: FlashAccountRecord.self)
            return AccountRecord(
                state: AccountState(native: rec.state),
                reason: AccountReason(native: rec.reason),
                flags: AccountFlags(rawValue: rec.flags),
                backupCodesLeft: rec.backup_codes_left,
                codeExpiresAt: rec.code_expires_at,
                checkedAt: rec.checked_at,
                deletionPurgeAt: rec.deletion_purge_at,
                recoveryRequestedAt: rec.recovery_requested_at,
                recoveryCompletesAt: rec.recovery_completes_at,
                emailChangedAt: rec.email_changed_at,
                emailRevertUntil: rec.email_revert_until,
                hostStatus: rec.host_status,
                email: try block.text(rec.email),
                userCode: try block.text(rec.user_code),
                verificationURI: try block.text(rec.verification_uri),
                verificationURIComplete: try block.text(rec.verification_uri_complete),
                manageURL: try block.text(rec.manage_url),
                serverOrigin: try block.text(rec.server_origin)
            )
        }
    }

    /// Starts a device-code sign-in. Non-blocking; progress arrives via `.accountChanged`.
    public func signIn() throws(FlashError) {
        try check { flash_account_sign_in(handle, $0) }
    }

    /// Cancels a sign-in in progress or signs out. Non-blocking.
    public func signOut() throws(FlashError) {
        try check { flash_account_sign_out(handle, $0) }
    }

    /// Requests an account read now (rate-limited inside the core). Non-blocking.
    public func refreshAccount() throws(FlashError) {
        try check { flash_account_refresh(handle, $0) }
    }

    /// Test hook: runs a secret write/read/delete and proxy read roundtrip on the calling thread.
    /// Never call on the UI thread.
    public func testHostServicesRoundtrip() throws(FlashError) {
        try check { flash_test_host_services_roundtrip(handle, $0) }
    }
}
