import CFlash
import Foundation

/// Flags describing the state of the currency rates subsystem (`FLASH_RATES_FLAG_*`).
public struct RatesFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    /// `Features.rates` is enabled and `calculator.online_rates` is on.
    public static let online = RatesFlags(rawValue: UInt32(FLASH_RATES_FLAG_ONLINE))
    /// The app supplied host services so a CoinGecko key can be stored.
    public static let hostServices = RatesFlags(rawValue: UInt32(FLASH_RATES_FLAG_HOST_SERVICES))
    /// A CoinGecko Demo API key is stored in the OS keychain.
    public static let keyStored = RatesFlags(rawValue: UInt32(FLASH_RATES_FLAG_KEY_STORED))
    /// CoinGecko refused the stored key (HTTP 401).
    public static let keyRejected = RatesFlags(rawValue: UInt32(FLASH_RATES_FLAG_KEY_REJECTED))
    /// The last keyless CoinGecko request was limited or blocked.
    public static let keylessLimited = RatesFlags(rawValue: UInt32(FLASH_RATES_FLAG_KEYLESS_LIMITED))
}

/// Snapshot of the currency rates subsystem returned by `Core.ratesStatus()`.
public struct RatesStatus: Sendable, Equatable {
    public let flags: RatesFlags
    /// Newest cached fiat table date as Unix seconds at 00:00 UTC, or 0 when none.
    public let fiatDate: Int64

    public init(flags: RatesFlags, fiatDate: Int64) {
        self.flags = flags
        self.fiatDate = fiatDate
    }
}

extension Core {
    /// Reads the current currency rates status (loading the disk cache once if not yet loaded).
    /// Blocking; never call on the main thread.
    public func ratesStatus() throws(FlashError) -> RatesStatus {
        var raw = FlashRatesStatus(
            struct_size: UInt32(MemoryLayout<FlashRatesStatus>.size),
            flags: 0,
            fiat_date: 0
        )
        try check { flash_rates_status(handle, &raw, $0) }
        return RatesStatus(flags: RatesFlags(rawValue: raw.flags), fiatDate: raw.fiat_date)
    }

    /// Stores or deletes (`nil` or empty) the optional CoinGecko Demo API key in the OS keychain.
    /// Blocking; never call on the main thread.
    public func setRatesKey(_ key: String?) throws(FlashError) {
        var osStatus: Int32 = 0
        if let key, !key.isEmpty {
            var copy = key
            try copy.withTypedUTF8 { (bytes) throws(FlashError) in
                try check {
                    flash_rates_key_set(handle, bytes.baseAddress, bytes.count, &osStatus, $0)
                }
            }
        } else {
            try check { flash_rates_key_set(handle, nil, 0, &osStatus, $0) }
        }
    }

    /// Test hook: seeds ECB XML bytes stamped as the latest expected publication for the core clock.
    /// Blocking; never call on the main thread.
    public func seedRatesForTesting(_ ecbXml: Data) throws(FlashError) {
        try ecbXml.withTypedUnsafeBytes { (buf) throws(FlashError) in
            let ptr = buf.bindMemory(to: UInt8.self).baseAddress
            try check { flash_test_rates_seed(handle, ptr, buf.count, $0) }
        }
    }
}
