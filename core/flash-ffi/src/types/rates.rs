//! C-compatible types for locale (`FlashLocale`) and currency rate status (`FlashRatesStatus`).

use super::status::FlashStr;

/// Clock hour cycle not reported or unknown; treated as 24-hour.
pub const FLASH_HOUR_CYCLE_UNKNOWN: u32 = 0;
/// 12-hour clock display (`2:32 PM`).
pub const FLASH_HOUR_CYCLE_12: u32 = 12;
/// 24-hour clock display (`14:32`).
pub const FLASH_HOUR_CYCLE_24: u32 = 24;
/// Size of the first `FlashLocale` (24 bytes); smaller `struct_size` values are rejected.
pub const FLASH_LOCALE_V1_SIZE: u32 = 24;
/// Size of `FlashLocale` with the appended `currency` field (40 bytes).
pub const FLASH_LOCALE_V2_SIZE: u32 = 40;

/// Local time zone, clock hour cycle, and regional currency passed to `flash_locale_set`, 40 bytes.
///
/// Fields are only ever appended after `struct_size`, and the core reads only the prefix it knows.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashLocale {
    /// Bytes the app filled (`sizeof(FlashLocale)`); must be at least `FLASH_LOCALE_V1_SIZE`.
    pub struct_size: u32,
    /// `FLASH_HOUR_CYCLE_*`; any other value is `FLASH_STATUS_INVALID_ARGUMENT`.
    pub hour_cycle: u32,
    /// System zone's IANA id, UTF-8, at most 64 bytes; empty means unknown.
    pub time_zone: FlashStr,
    /// Regional ISO 4217 3-letter currency code (e.g. `"TRY"`, `"USD"`), UTF-8; empty means unknown.
    /// Read only when `struct_size >= FLASH_LOCALE_V2_SIZE`.
    pub currency: FlashStr,
}

const _: () = assert!(std::mem::size_of::<FlashLocale>() == FLASH_LOCALE_V2_SIZE as usize);
const _: () = assert!(std::mem::align_of::<FlashLocale>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashLocale, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashLocale, hour_cycle) == 4);
const _: () = assert!(std::mem::offset_of!(FlashLocale, time_zone) == 8);
const _: () = assert!(std::mem::offset_of!(FlashLocale, currency) == 24);

/// `FlashRatesStatus.flags` bit: `FLASH_CONFIG_FLAG_RATES` is set and `calculator.online_rates` is on.
pub const FLASH_RATES_FLAG_ONLINE: u32 = 1;
/// `FlashRatesStatus.flags` bit: the app handed host services, so a `CoinGecko` key can be stored.
pub const FLASH_RATES_FLAG_HOST_SERVICES: u32 = 2;
/// `FlashRatesStatus.flags` bit: a `CoinGecko` Demo API key is stored in the OS keychain.
pub const FLASH_RATES_FLAG_KEY_STORED: u32 = 4;
/// `FlashRatesStatus.flags` bit: `CoinGecko` refused the stored key (HTTP 401).
pub const FLASH_RATES_FLAG_KEY_REJECTED: u32 = 8;
/// `FlashRatesStatus.flags` bit: the last keyless `CoinGecko` request was limited or blocked.
pub const FLASH_RATES_FLAG_KEYLESS_LIMITED: u32 = 16;
/// Size of the first `FlashRatesStatus` (16 bytes); smaller `struct_size` values are rejected.
pub const FLASH_RATES_STATUS_V1_SIZE: u32 = 16;

/// Summary of the currency rates subsystem returned by `flash_rates_status`, 16 bytes.
///
/// Fields are only ever appended after `struct_size`, and the core writes only the prefix it knows.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashRatesStatus {
    /// In: bytes the app allocated (`sizeof(FlashRatesStatus)`), at least `FLASH_RATES_STATUS_V1_SIZE`.
    pub struct_size: u32,
    /// `FLASH_RATES_FLAG_*` bitmask.
    pub flags: u32,
    /// Newest cached fiat table's date as Unix seconds at 00:00 UTC; 0 when none.
    pub fiat_date: i64,
}

const _: () =
    assert!(std::mem::size_of::<FlashRatesStatus>() == FLASH_RATES_STATUS_V1_SIZE as usize);
const _: () = assert!(std::mem::align_of::<FlashRatesStatus>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashRatesStatus, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashRatesStatus, flags) == 4);
const _: () = assert!(std::mem::offset_of!(FlashRatesStatus, fiat_date) == 8);
const _: () = assert!(FLASH_RATES_FLAG_ONLINE == flash_core::rates::RATES_FLAG_ONLINE);
const _: () =
    assert!(FLASH_RATES_FLAG_HOST_SERVICES == flash_core::rates::RATES_FLAG_HOST_SERVICES);
const _: () = assert!(FLASH_RATES_FLAG_KEY_STORED == flash_core::rates::RATES_FLAG_KEY_STORED);
const _: () = assert!(FLASH_RATES_FLAG_KEY_REJECTED == flash_core::rates::RATES_FLAG_KEY_REJECTED);
const _: () =
    assert!(FLASH_RATES_FLAG_KEYLESS_LIMITED == flash_core::rates::RATES_FLAG_KEYLESS_LIMITED);
const _: () = assert!(FLASH_HOUR_CYCLE_UNKNOWN == flash_core::HourCycle::Unknown as u32);
const _: () = assert!(FLASH_HOUR_CYCLE_12 == flash_core::HourCycle::Twelve as u32);
const _: () = assert!(FLASH_HOUR_CYCLE_24 == flash_core::HourCycle::TwentyFour as u32);
