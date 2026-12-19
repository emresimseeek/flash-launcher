import CFlash
import Foundation

/// The error kinds of the bridge, with the same numbers as `FlashStatus`.
public enum FlashErrorKind: UInt32, Sendable {
    case invalidArgument = 1
    case notFound = 2
    case permissionDenied = 3
    case databaseBusy = 4
    case databaseCorrupt = 5
    case io = 6
    case configInvalid = 7
    case cancelled = 8
    case timeout = 9
    case `internal` = 10
    case databaseTooNew = 11
}

/// An error from the core. The native error object is copied and freed at once.
public struct FlashError: Error, Sendable {
    public let kind: FlashErrorKind
    public let message: String
    public let details: String

    public init(kind: FlashErrorKind, message: String, details: String = "") {
        self.kind = kind
        self.message = message
        self.details = details
    }

    /// Copies a borrowed native error object (an `ERROR` event payload) without freeing it.
    init(copying native: UnsafePointer<CFlash.FlashError>) {
        let error = native.pointee
        self.init(
            kind: FlashErrorKind(rawValue: error.kind) ?? .internal,
            message: string(error.message),
            details: string(error.details)
        )
    }

    /// Takes ownership of a native error object and frees it.
    init(taking native: UnsafeMutablePointer<CFlash.FlashError>?, status: UInt32) {
        defer { flash_error_free(native) }
        guard let native else {
            self.init(kind: FlashErrorKind(rawValue: status) ?? .internal, message: "error \(status)")
            return
        }
        self.init(copying: native)
    }
}

/// Copies a core string slice into a Swift string.
func string(_ slice: FlashStr) -> String {
    String(decoding: UnsafeBufferPointer(start: slice.ptr, count: Int(slice.len)), as: UTF8.self)
}

/// Runs one fallible export and turns a non-zero status into a thrown `FlashError`.
// Generic over the status type: Clang imports both `enum FlashStatus` and its `uint32_t` typedef, so the name is ambiguous in Swift.
func check<Status: BinaryInteger>(
    _ call: (UnsafeMutablePointer<UnsafeMutablePointer<CFlash.FlashError>?>) -> Status
) throws(FlashError) {
    var error: UnsafeMutablePointer<CFlash.FlashError>?
    let status = UInt32(call(&error))
    if status != 0 {
        throw FlashError(taking: error, status: status)
    }
}

extension String {
    /// Runs `body` with `self`'s contiguous UTF-8 bytes while preserving typed `E` on Swift 6.2/6.3
    /// toolchains where stdlib `String.withUTF8` is still untyped `rethrows`.
    mutating func withTypedUTF8<R, E: Error>(
        _ body: (UnsafeBufferPointer<UInt8>) throws(E) -> R
    ) throws(E) -> R {
        let outcome: Result<R, E> = withUTF8 { bytes in
            do throws(E) {
                return .success(try body(bytes))
            } catch {
                return .failure(error)
            }
        }
        switch outcome {
        case .success(let value): return value
        case .failure(let error): throw error
        }
    }
}

extension Data {
    /// Runs `body` with `self`'s raw byte buffer while preserving typed `E` on Swift 6.2/6.3
    /// toolchains where Foundation `Data.withUnsafeBytes` is still untyped `rethrows`.
    func withTypedUnsafeBytes<R, E: Error>(
        _ body: (UnsafeRawBufferPointer) throws(E) -> R
    ) throws(E) -> R {
        let outcome: Result<R, E> = withUnsafeBytes { bytes in
            do throws(E) {
                return .success(try body(bytes))
            } catch {
                return .failure(error)
            }
        }
        switch outcome {
        case .success(let value): return value
        case .failure(let error): throw error
        }
    }
}

/// Library-wide calls.
public enum Flash {
    /// The bridge ABI version: 1 for bridge v1. The app was built against
    /// `FLASH_ABI_VERSION`; another value means a library it cannot use.
    public static func abiVersion() throws(FlashError) -> UInt32 {
        var out: UInt32 = 0
        try check { flash_version(&out, $0) }
        return out
    }

    /// The library build version, such as "0.1.0", for logs and the about box only.
    public static func buildVersion() throws(FlashError) -> String {
        var out = FlashStr(ptr: nil, len: 0)
        try check { flash_build_version(&out, $0) }
        return string(out)
    }

    /// Database schema bounds compiled into this build.
    public struct StoreSchemaVersion: Equatable, Sendable {
        public let known: UInt32
        public let minCompatible: UInt32

        public init(known: UInt32, minCompatible: UInt32) {
            self.known = known
            self.minCompatible = minCompatible
        }
    }

    /// Reads this build's known and minimum compatible `flash.db` schema versions.
    public static func schemaVersion() throws(FlashError) -> StoreSchemaVersion {
        var known: UInt32 = 0
        var minCompat: UInt32 = 0
        try check { flash_store_schema_version(&known, &minCompat, $0) }
        return StoreSchemaVersion(known: known, minCompatible: minCompat)
    }

    /// Backs up and prepares `flash.db` under `dataFolder` for an older build targeting `targetVersion`.
    /// Call only after closing every `Core` handle on `dataFolder`.
    @discardableResult
    public static func prepareDowngrade(dataFolder: URL, targetVersion: UInt32) throws(FlashError) -> Bool {
        var path = dataFolder.path(percentEncoded: false)
        var changed: UInt8 = 0
        try path.withTypedUTF8 { bytes throws(FlashError) in
            try check {
                flash_store_prepare_downgrade(
                    FlashStr(ptr: bytes.baseAddress, len: bytes.count),
                    targetVersion,
                    &changed,
                    $0)
            }
        }
        return changed != 0
    }

    static func testForceError(kind: UInt32) throws(FlashError) {
        try check { flash_test_force_error(kind, $0) }
    }

    static func testForcePanic() throws(FlashError) {
        try check { flash_test_force_panic($0) }
    }
}
