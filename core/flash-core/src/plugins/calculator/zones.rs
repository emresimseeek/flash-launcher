//! Bundled IANA time-zone lookup, the calculator's single touch point with the zone engine.
//!
//! Every rule comes from the bundled database so answers never touch disk on the search thread
//! and match across operating systems. Calendar math stays in `crate::clock`; this module converts
//! civil fields at the engine boundary only.

use std::sync::{Mutex, OnceLock};

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{Disambiguation, TimeZone, TimeZoneDatabase};

use super::locale::MAX_TIME_ZONE_BYTES;
use crate::sync::lock;

/// Expected IANA tzdb release bundled by `jiff-tzdb`; a crate bump updates this and the vendored
/// tab files together on purpose.
pub const PINNED_TZDB_VERSION: &str = "2026f";

/// Number of recently resolved IANA zone handles kept in a fixed-size cache so repeated queries
/// avoid reparsing `TZif` bytes or allocating when `jiff` runs without `std`'s internal cache.
pub const ZONE_HANDLE_SLOTS: usize = 8;

/// A resolved time zone: either an IANA rule set from the bundled database or a fixed UTC offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Zone {
    Iana(TimeZone),
    Fixed(i32),
}

struct CachedZone {
    id: [u8; MAX_TIME_ZONE_BYTES],
    id_len: u8,
    tz: TimeZone,
}

struct ZoneCache {
    slots: [Option<CachedZone>; ZONE_HANDLE_SLOTS],
    next_evict: usize,
}

impl ZoneCache {
    const fn new() -> Self {
        Self {
            slots: [const { None }; ZONE_HANDLE_SLOTS],
            next_evict: 0,
        }
    }

    fn get(&self, id: &str) -> Option<TimeZone> {
        let bytes = id.as_bytes();
        for slot in self.slots.iter().flatten() {
            if slot.id[..usize::from(slot.id_len)].eq_ignore_ascii_case(bytes) {
                return Some(slot.tz.clone());
            }
        }
        None
    }

    fn insert(&mut self, id: &str, tz: TimeZone) {
        let bytes = id.as_bytes();
        let Ok(len) = u8::try_from(bytes.len()) else {
            return;
        };
        if usize::from(len) > MAX_TIME_ZONE_BYTES {
            return;
        }
        if let Some(existing) = self
            .slots
            .iter_mut()
            .flatten()
            .find(|s| s.id[..usize::from(s.id_len)].eq_ignore_ascii_case(bytes))
        {
            existing.tz = tz;
            return;
        }
        let mut buf = [0_u8; MAX_TIME_ZONE_BYTES];
        buf[..bytes.len()].copy_from_slice(bytes);
        let idx = self.next_evict;
        self.next_evict = (self.next_evict + 1) % ZONE_HANDLE_SLOTS;
        self.slots[idx] = Some(CachedZone {
            id: buf,
            id_len: len,
            tz,
        });
    }
}

static BUNDLED_DB: OnceLock<TimeZoneDatabase> = OnceLock::new();
static ZONE_CACHE: Mutex<ZoneCache> = Mutex::new(ZoneCache::new());

fn db() -> &'static TimeZoneDatabase {
    BUNDLED_DB.get_or_init(TimeZoneDatabase::bundled)
}

/// Resolves an IANA zone identifier (case-insensitive) against the bundled database.
#[must_use]
pub(crate) fn zone_by_id(id: &str) -> Option<Zone> {
    if id.len() <= MAX_TIME_ZONE_BYTES
        && let Some(tz) = lock(&ZONE_CACHE).get(id)
    {
        return Some(Zone::Iana(tz));
    }
    let tz = db().get(id).ok()?;
    if id.len() <= MAX_TIME_ZONE_BYTES {
        lock(&ZONE_CACHE).insert(id, tz.clone());
    }
    Some(Zone::Iana(tz))
}

/// Resolves one zone in a fresh bundled database handle and computes its offset at `unix_seconds`.
///
/// Exposed for the `calc/first_zone` benchmark so the one-time `TZif` parse is measured without
/// leaking the zone engine outside this module.
#[doc(hidden)]
#[must_use]
pub fn first_zone_offset(id: &str, unix_seconds: i64) -> Option<i32> {
    let fresh = TimeZoneDatabase::bundled();
    let tz = fresh.get(id).ok()?;
    let ts = Timestamp::from_second(unix_seconds).ok()?;
    Some(tz.to_offset(ts).seconds())
}

/// Returns the UTC offset in seconds for `zone` at the given Unix instant in seconds.
#[must_use]
pub(crate) fn offset_at(zone: &Zone, unix_seconds: i64) -> Option<i32> {
    match zone {
        Zone::Fixed(offset_s) => Some(*offset_s),
        Zone::Iana(tz) => {
            let ts = Timestamp::from_second(unix_seconds).ok()?;
            Some(tz.to_offset(ts).seconds())
        }
    }
}

/// Converts a wall-clock date/time in `zone` into a Unix instant in seconds.
///
/// Gaps (spring-forward skipped wall times) resolve to the later instant and folds (fall-back
/// repeated wall times) resolve to the earlier instant (`Disambiguation::Compatible`, RFC 5545).
#[must_use]
pub(crate) fn instant_of(
    zone: &Zone,
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
) -> Option<i64> {
    match zone {
        Zone::Fixed(offset_s) => {
            let days = crate::clock::days_from_civil(year, month, day);
            let wall_secs = days.checked_mul(86_400)?.checked_add(
                i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second),
            )?;
            wall_secs.checked_sub(i64::from(*offset_s))
        }
        Zone::Iana(tz) => {
            let y = i16::try_from(year).ok()?;
            let mo = i8::try_from(month).ok()?;
            let d = i8::try_from(day).ok()?;
            let h = i8::try_from(hour).ok()?;
            let mi = i8::try_from(minute).ok()?;
            let s = i8::try_from(second).ok()?;
            let dt = DateTime::new(y, mo, d, h, mi, s, 0).ok()?;
            let ts = tz
                .to_ambiguous_timestamp(dt)
                .disambiguate(Disambiguation::Compatible)
                .ok()?;
            Some(ts.as_second())
        }
    }
}

/// One UTC offset transition in a time zone (used to emit RFC 5545 `VTIMEZONE` observances).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ZoneTransition {
    /// Exact Unix instant in seconds when `offset_to_s` takes effect.
    pub timestamp_s: i64,
    /// UTC offset in seconds immediately before the transition.
    pub offset_from_s: i32,
    /// UTC offset in seconds at and after the transition.
    pub offset_to_s: i32,
    /// True when the observance starting at `timestamp_s` is daylight saving time.
    pub is_dst: bool,
}

/// Returns all time-zone transitions for `zone` occurring within `[from_s, to_s]`.
#[must_use]
pub(crate) fn transitions(zone: &Zone, from_s: i64, to_s: i64) -> Vec<ZoneTransition> {
    if from_s > to_s {
        return Vec::new();
    }
    let Zone::Iana(tz) = zone else {
        return Vec::new();
    };
    let Ok(start_ts) = Timestamp::from_second(from_s.saturating_sub(1)) else {
        return Vec::new();
    };
    let mut prev_offset_s = tz.to_offset(start_ts).seconds();
    let mut out = Vec::new();
    for tr in tz.following(start_ts) {
        let at_s = tr.timestamp().as_second();
        if at_s > to_s {
            break;
        }
        let next_offset_s = tr.offset().seconds();
        if at_s >= from_s {
            out.push(ZoneTransition {
                timestamp_s: at_s,
                offset_from_s: prev_offset_s,
                offset_to_s: next_offset_s,
                is_dst: tr.dst().is_dst(),
            });
        }
        prev_offset_s = next_offset_s;
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::clock::days_from_civil;

    use super::{PINNED_TZDB_VERSION, Zone, db, instant_of, offset_at, zone_by_id};

    fn utc_sec(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> i64 {
        days_from_civil(year, month, day) * 86_400
            + i64::from(hour) * 3_600
            + i64::from(minute) * 60
            + i64::from(second)
    }

    #[test]
    fn the_bundled_tzdb_is_the_pinned_one() {
        assert!(!db().is_definitively_empty());
        assert_eq!(jiff_tzdb::VERSION, PINNED_TZDB_VERSION);
    }

    // Expected offsets independently verified via `zdump -v` against macOS `/usr/share/zoneinfo`
    // (tzdata 2026f).
    #[test]
    fn bundled_zones_give_known_offsets() {
        let ny = zone_by_id("America/New_York").expect("America/New_York");
        // 2026 spring transition: Sun Mar 8 06:59:59 UT = -18000, 07:00:00 UT = -14400
        assert_eq!(
            offset_at(&ny, utc_sec(2026, 3, 8, 6, 59, 59)),
            Some(-18_000)
        );
        assert_eq!(offset_at(&ny, utc_sec(2026, 3, 8, 7, 0, 0)), Some(-14_400));
        // 2026 fall transition: Sun Nov 1 05:59:59 UT = -14400, 06:00:00 UT = -18000
        assert_eq!(
            offset_at(&ny, utc_sec(2026, 11, 1, 5, 59, 59)),
            Some(-14_400)
        );
        assert_eq!(offset_at(&ny, utc_sec(2026, 11, 1, 6, 0, 0)), Some(-18_000));
        // 2040 transition (TZif POSIX footer): Sun Mar 11 06:59:59 UT = -18000, 07:00:00 UT = -14400
        assert_eq!(
            offset_at(&ny, utc_sec(2040, 3, 11, 6, 59, 59)),
            Some(-18_000)
        );
        assert_eq!(offset_at(&ny, utc_sec(2040, 3, 11, 7, 0, 0)), Some(-14_400));

        // Europe/Istanbul: permanent UTC+3 since 2016-09-07; 2016-03-27 00:59:59 UT was +7200
        let ist = zone_by_id("Europe/Istanbul").expect("Europe/Istanbul");
        assert_eq!(
            offset_at(&ist, utc_sec(2016, 3, 27, 0, 59, 59)),
            Some(7_200)
        );
        assert_eq!(offset_at(&ist, utc_sec(2016, 3, 27, 1, 0, 0)), Some(10_800));
        assert_eq!(
            offset_at(&ist, utc_sec(2026, 1, 15, 12, 0, 0)),
            Some(10_800)
        );
        assert_eq!(
            offset_at(&ist, utc_sec(2026, 7, 15, 12, 0, 0)),
            Some(10_800)
        );

        // Asia/Kathmandu: UTC+5:45 (+20700)
        let ktm = zone_by_id("Asia/Kathmandu").expect("Asia/Kathmandu");
        assert_eq!(offset_at(&ktm, utc_sec(2026, 6, 1, 0, 0, 0)), Some(20_700));

        // Australia/Lord_Howe: 30-minute DST (+39600 summer, +37800 winter)
        let lh = zone_by_id("Australia/Lord_Howe").expect("Australia/Lord_Howe");
        assert_eq!(
            offset_at(&lh, utc_sec(2026, 4, 4, 14, 59, 59)),
            Some(39_600)
        );
        assert_eq!(offset_at(&lh, utc_sec(2026, 4, 4, 15, 0, 0)), Some(37_800));
        assert_eq!(
            offset_at(&lh, utc_sec(2026, 10, 3, 15, 29, 59)),
            Some(37_800)
        );
        assert_eq!(
            offset_at(&lh, utc_sec(2026, 10, 3, 15, 30, 0)),
            Some(39_600)
        );

        // Pacific/Chatham: +13:45 (+49500) summer, +12:45 (+45900) winter
        let ch = zone_by_id("Pacific/Chatham").expect("Pacific/Chatham");
        assert_eq!(
            offset_at(&ch, utc_sec(2026, 4, 4, 13, 59, 59)),
            Some(49_500)
        );
        assert_eq!(offset_at(&ch, utc_sec(2026, 4, 4, 14, 0, 0)), Some(45_900));

        // America/Sao_Paulo: permanent UTC-3 (-10800) since 2019-02-17
        let sp = zone_by_id("America/Sao_Paulo").expect("America/Sao_Paulo");
        assert_eq!(
            offset_at(&sp, utc_sec(2026, 1, 15, 12, 0, 0)),
            Some(-10_800)
        );
        assert_eq!(
            offset_at(&sp, utc_sec(2026, 7, 15, 12, 0, 0)),
            Some(-10_800)
        );
    }

    #[test]
    fn wall_clock_gaps_and_folds_follow_compatible_disambiguation() {
        let ny = zone_by_id("America/New_York").expect("America/New_York");
        // Spring-forward gap: 2026-03-08 02:30 does not exist in NY (clocks jump 02:00 -> 03:00).
        // Compatible shifts forward by the 1h gap -> 03:30 EDT = 07:30 UTC.
        assert_eq!(
            instant_of(&ny, 2026, 3, 8, 2, 30, 0),
            Some(utc_sec(2026, 3, 8, 7, 30, 0))
        );
        // Fall-back fold: 2026-11-01 01:30 occurs twice (EDT -4, then EST -5).
        // Compatible picks the earlier instant -> 01:30 EDT = 05:30 UTC.
        assert_eq!(
            instant_of(&ny, 2026, 11, 1, 1, 30, 0),
            Some(utc_sec(2026, 11, 1, 5, 30, 0))
        );
        // Europe/Istanbul historical spring-forward gap: 2016-03-27 03:30 -> 04:30 EEST = 01:30 UTC.
        let ist = zone_by_id("Europe/Istanbul").expect("Europe/Istanbul");
        assert_eq!(
            instant_of(&ist, 2016, 3, 27, 3, 30, 0),
            Some(utc_sec(2016, 3, 27, 1, 30, 0))
        );
        // Fixed offset round-trip.
        let fixed = Zone::Fixed(5 * 3_600 + 45 * 60);
        assert_eq!(
            instant_of(&fixed, 2026, 12, 1, 11, 17, 0),
            Some(utc_sec(2026, 12, 1, 5, 32, 0))
        );
    }
}
