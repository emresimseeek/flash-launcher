//! Locale information passed from the host app: the local IANA time zone and hour cycle.

use super::zones::{self, Zone};
use crate::rates::{CurrencyId, lookup_fiat};

/// Maximum UTF-8 byte length accepted for an IANA time-zone identifier.
pub const MAX_TIME_ZONE_BYTES: usize = 64;

/// Preferred clock display cycle reported by the host OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum HourCycle {
    /// Not yet reported or unknown; treated as 24-hour.
    #[default]
    Unknown = 0,
    /// 12-hour clock (`2:32 PM`).
    Twelve = 12,
    /// 24-hour clock (`14:32`).
    TwentyFour = 24,
}

impl HourCycle {
    /// Converts a raw ABI integer (`0`, `12`, `24`) into an `HourCycle`.
    #[must_use]
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Unknown),
            12 => Some(Self::Twelve),
            24 => Some(Self::TwentyFour),
            _ => None,
        }
    }

    /// Whether times should be formatted with a 12-hour clock.
    #[must_use]
    pub const fn is_twelve(self) -> bool {
        matches!(self, Self::Twelve)
    }
}

/// Locale update passed into `Core::set_locale`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Locale {
    /// IANA time-zone identifier (e.g. `"Europe/Istanbul"`), or `None` when unknown.
    pub time_zone: Option<String>,
    /// User's preferred clock hour cycle.
    pub hour_cycle: HourCycle,
    /// User's regional ISO 4217 currency code (e.g. `"TRY"`, `"USD"`), or `None` when unknown.
    pub currency: Option<String>,
}

/// Resolved locale held inside the calculator view.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct ResolvedLocale {
    pub(super) zone: Option<Zone>,
    pub(super) hour_cycle: HourCycle,
    pub(super) currency: Option<CurrencyId>,
}

impl ResolvedLocale {
    /// Resolves `locale` against the bundled time-zone database and ISO 4217 table.
    ///
    /// Returns `(resolved, unknown_zone)` where `unknown_zone` is `true` when a non-empty zone id
    /// was provided that is not in the bundled database (so callers can emit one count-only warn
    /// without logging the id).
    pub(super) fn resolve(locale: &Locale) -> (Self, bool) {
        let currency = locale
            .currency
            .as_deref()
            .and_then(lookup_fiat)
            .map(CurrencyId::Fiat);
        let Some(id) = locale.time_zone.as_deref().filter(|s| !s.is_empty()) else {
            return (
                Self {
                    zone: None,
                    hour_cycle: locale.hour_cycle,
                    currency,
                },
                false,
            );
        };
        match zones::zone_by_id(id) {
            Some(zone) => (
                Self {
                    zone: Some(zone),
                    hour_cycle: locale.hour_cycle,
                    currency,
                },
                false,
            ),
            None => (
                Self {
                    zone: None,
                    hour_cycle: locale.hour_cycle,
                    currency,
                },
                true,
            ),
        }
    }
}
