import CFlash

/// Clock display hour cycle reported by the host OS.
public enum HourCycle: UInt32, Sendable, Equatable {
    /// Not yet reported or unknown; treated as 24-hour.
    case unknown = 0
    /// 12-hour clock (`2:32 PM`).
    case twelve = 12
    /// 24-hour clock (`14:32`).
    case twentyFour = 24
}

extension Core {
    /// Updates the local IANA time zone, clock hour cycle, and optional ISO 4217 regional currency.
    public func setLocale(
        timeZone: String?, hourCycle: HourCycle, currency: String? = nil
    ) throws(FlashError) {
        var tz = timeZone ?? ""
        var ccy = currency ?? ""
        try tz.withTypedUTF8 { (tzBytes) throws(FlashError) in
            try ccy.withTypedUTF8 { (ccyBytes) throws(FlashError) in
                var raw = CFlash.FlashLocale(
                    struct_size: UInt32(MemoryLayout<CFlash.FlashLocale>.size),
                    hour_cycle: hourCycle.rawValue,
                    time_zone: FlashStr(ptr: tzBytes.baseAddress, len: tzBytes.count),
                    currency: FlashStr(ptr: ccyBytes.baseAddress, len: ccyBytes.count)
                )
                try check { flash_locale_set(handle, &raw, $0) }
            }
        }
    }
}
