//! Static unit table for the calculator: dimensions, exact NIST and W3C CSS conversion factors,
//! and allocation-free single- and two-word lookups.

use std::f64::consts::PI;

use crate::rates::{CurrencyId, lookup_currency, lookup_fiat};

/// Physical or typographic dimension of a unit. Adding a new dimension (such as runtime currency
/// rates) only extends this enum and [`UnitId::factor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dimension {
    Length,
    Mass,
    Volume,
    Area,
    Temperature,
    Speed,
    Duration,
    Data,
    DataRate,
    Energy,
    Power,
    Pressure,
    Angle,
    Frequency,
}

/// Every built-in unit, ordered to index directly into [`UNITS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum UnitId {
    Um = 0,
    Mm,
    Cm,
    M,
    Km,
    In,
    Ft,
    Yd,
    Mi,
    Nmi,
    Px,
    Rem,
    Em,
    PtCss,
    Pc,
    Mg,
    G,
    Kg,
    Tonne,
    Oz,
    Lb,
    St,
    Ml,
    Cl,
    Dl,
    L,
    M3,
    Tsp,
    Tbsp,
    FlOz,
    Cup,
    PtUs,
    Qt,
    Gal,
    ImperialGal,
    ImperialPt,
    Mm2,
    Cm2,
    M2,
    Km2,
    Ha,
    Acre,
    SqIn,
    SqFt,
    SqYd,
    SqMi,
    Celsius,
    Fahrenheit,
    Kelvin,
    Mps,
    Kmh,
    Mph,
    Knot,
    Ms,
    Sec,
    Min,
    Hour,
    Day,
    Week,
    Fortnight,
    Bit,
    Byte,
    KB,
    MB,
    GB,
    TB,
    PB,
    KiB,
    MiB,
    GiB,
    TiB,
    PiB,
    Kbit,
    Mbit,
    Gbit,
    Tbit,
    Pbit,
    Kibit,
    Mibit,
    Gibit,
    Tibit,
    Pibit,
    Bps,
    Kbps,
    Mbps,
    Gbps,
    BytePerSec,
    KBytePerSec,
    MBytePerSec,
    GBytePerSec,
    Joule,
    KJoule,
    Cal,
    KCal,
    Wh,
    KWh,
    Watt,
    KWatt,
    Hp,
    Pa,
    KPa,
    Bar,
    Atm,
    Psi,
    MmHg,
    Deg,
    Rad,
    Hz,
    KHz,
    MHz,
    GHz,
}

/// Shorthand decimal multiplier attached directly to a number (`4k`, `1.5m`, `2.5b`, `2t`),
/// which collides with a single-letter physical unit (`K`, `m`, `B`, `t`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShorthandScale {
    /// `k`/`K`: `× 1e3` or [`UnitId::Kelvin`].
    K,
    /// `m`/`M`: `× 1e6` or [`UnitId::M`].
    M,
    /// `b`/`B`: `× 1e9` or [`UnitId::Byte`].
    B,
    /// `t`/`T`: `× 1e12` or [`UnitId::Tonne`].
    T,
}

impl ShorthandScale {
    pub(super) fn from_byte(b: u8) -> Option<Self> {
        match b {
            b'k' | b'K' => Some(Self::K),
            b'm' | b'M' => Some(Self::M),
            b'b' | b'B' => Some(Self::B),
            b't' | b'T' => Some(Self::T),
            _ => None,
        }
    }

    pub(super) const fn factor(self) -> f64 {
        match self {
            Self::K => 1e3,
            Self::M => 1e6,
            Self::B => 1e9,
            Self::T => 1e12,
        }
    }

    pub(super) const fn unit(self) -> UnitId {
        match self {
            Self::K => UnitId::Kelvin,
            Self::M => UnitId::M,
            Self::B => UnitId::Byte,
            Self::T => UnitId::Tonne,
        }
    }
}

/// Result of resolving a unit or currency token. Ambiguous names (`pt`, `cup`, `pound`) and
/// attached shorthand suffixes (`4k`, `4m`, `10B`, `2t`) are resolved from the other operand or
/// the conversion target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UnitMatch {
    One(UnitId),
    Ambiguous(UnitId, UnitId),
    Currency(CurrencyId),
    UnitOrCurrency(UnitId, CurrencyId),
    UnitOrScale(ShorthandScale),
}

/// Matches a leading currency symbol (`$`, `€`, `£`, `¥`, `₺`) at the start of `bytes`, returning
/// its UTF-8 byte length and corresponding [`CurrencyId`]. Allocates nothing.
pub(super) fn lookup_currency_symbol(bytes: &[u8]) -> Option<(usize, CurrencyId)> {
    let (len, code) = match *bytes.first()? {
        b'$' => (1, "USD"),
        0xC2 => match *bytes.get(1)? {
            0xA3 => (2, "GBP"), // £
            0xA5 => (2, "JPY"), // ¥
            _ => return None,
        },
        0xE2 if bytes.get(1) == Some(&0x82) => match *bytes.get(2)? {
            0xAC => (3, "EUR"), // €
            0xBA => (3, "TRY"), // ₺
            _ => return None,
        },
        _ => return None,
    };
    lookup_fiat(code).map(|fiat| (len, CurrencyId::Fiat(fiat)))
}

/// Resolves a single-word unit or (when `include_currencies` is true) currency/coin token.
pub(super) fn lookup_unit_or_currency(raw: &str, include_currencies: bool) -> Option<UnitMatch> {
    let unit = lookup_unit(raw);
    if !include_currencies {
        return unit;
    }
    match unit {
        Some(UnitMatch::One(u)) => match lookup_currency(raw) {
            Some(c) => Some(UnitMatch::UnitOrCurrency(u, c)),
            None => Some(UnitMatch::One(u)),
        },
        Some(other) => Some(other),
        None => lookup_currency(raw).map(UnitMatch::Currency),
    }
}

/// One row of the static unit table.
pub(super) struct UnitDef {
    pub(super) id: UnitId,
    pub(super) dimension: Dimension,
    /// Display symbol written after the formatted number.
    pub(super) symbol: &'static str,
    /// Multiplicative factor to the dimension's base unit (`0.0` for affine or runtime-scaled units).
    pub(super) factor: f64,
    /// Single-word case-insensitive names (excluding exact-case overrides and ambiguous names).
    pub(super) names: &'static [&'static str],
}

const fn def(
    id: UnitId,
    dimension: Dimension,
    symbol: &'static str,
    factor: f64,
    names: &'static [&'static str],
) -> UnitDef {
    UnitDef {
        id,
        dimension,
        symbol,
        factor,
        names,
    }
}

// Exact defining constants from NIST SP 811 Appendix B, NIST Handbook 44 Appendix C, and W3C CSS
// Values and Units Level 4.
const INCH_M: f64 = 0.0254;
const FOOT_M: f64 = 0.3048;
const YARD_M: f64 = 0.9144;
const MILE_M: f64 = 1_609.344;
const NAUTICAL_MILE_M: f64 = 1_852.0;
const PX_M: f64 = INCH_M / 96.0;
const POUND_KG: f64 = 0.453_592_37;
const STANDARD_GRAVITY: f64 = 9.806_65;
// US liquid gallon: 231 cubic inches = 231 * 0.0254^3 m^3 = 3.785411784 L (exact, NIST HB 44 App C).
const US_GAL_L: f64 = 3.785_411_784;
// Imperial gallon: 4.54609 L (exact, NIST SP 811).
const IMP_GAL_L: f64 = 4.546_09;
// International acre: 43,560 sq ft (exact, NIST HB 44 App C).
const ACRE_M2: f64 = 43_560.0 * FOOT_M * FOOT_M;
// Mechanical horsepower: 550 ft*lbf/s derived from exact NIST foot, pound and standard gravity.
const HP_W: f64 = 550.0 * FOOT_M * POUND_KG * STANDARD_GRAVITY;
// Pound-force per square inch derived from exact NIST pound, standard gravity and inch.
const PSI_PA: f64 = (POUND_KG * STANDARD_GRAVITY) / (INCH_M * INCH_M);
// Conventional millimeter of mercury: 13595.1 kg/m^3 * 9.80665 m/s^2 * 1e-3 m (NIST SP 811).
const MMHG_PA: f64 = 13_595.1 * STANDARD_GRAVITY * 1e-3;

const KIBI: f64 = 1_024.0;
const MEBI: f64 = 1_048_576.0;
const GIBI: f64 = 1_073_741_824.0;
const TEBI: f64 = 1_099_511_627_776.0;
const PEBI: f64 = 1_125_899_906_842_624.0;

use Dimension as D;
use UnitId as U;

#[rustfmt::skip]
pub(super) static UNITS: &[UnitDef] = &[
    // Length (base: m)
    def(U::Um, D::Length, "µm", 1e-6, &["µm", "μm", "um", "micrometer", "micrometers", "micrometre", "micrometres", "micron", "microns"]),
    def(U::Mm, D::Length, "mm", 1e-3, &["mm", "millimeter", "millimeters", "millimetre", "millimetres"]),
    def(U::Cm, D::Length, "cm", 1e-2, &["cm", "centimeter", "centimeters", "centimetre", "centimetres"]),
    def(U::M, D::Length, "m", 1.0, &["m", "meter", "meters", "metre", "metres"]),
    def(U::Km, D::Length, "km", 1e3, &["km", "kilometer", "kilometers", "kilometre", "kilometres"]),
    def(U::In, D::Length, "in", INCH_M, &["in", "inch", "inches"]),
    def(U::Ft, D::Length, "ft", FOOT_M, &["ft", "foot", "feet"]),
    def(U::Yd, D::Length, "yd", YARD_M, &["yd", "yard", "yards"]),
    def(U::Mi, D::Length, "mi", MILE_M, &["mi", "mile", "miles"]),
    def(U::Nmi, D::Length, "nmi", NAUTICAL_MILE_M, &["nmi"]),
    def(U::Px, D::Length, "px", PX_M, &["px", "pixel", "pixels"]),
    def(U::Rem, D::Length, "rem", 0.0, &["rem"]),
    def(U::Em, D::Length, "em", 0.0, &["em"]),
    def(U::PtCss, D::Length, "pt", INCH_M / 72.0, &["point", "points"]),
    def(U::Pc, D::Length, "pc", INCH_M / 6.0, &["pc", "pica", "picas"]),
    // Mass (base: kg)
    def(U::Mg, D::Mass, "mg", 1e-6, &["mg", "milligram", "milligrams"]),
    def(U::G, D::Mass, "g", 1e-3, &["g", "gram", "grams"]),
    def(U::Kg, D::Mass, "kg", 1.0, &["kg", "kilogram", "kilograms", "kilo", "kilos"]),
    def(U::Tonne, D::Mass, "t", 1e3, &["t", "tonne", "tonnes"]),
    def(U::Oz, D::Mass, "oz", POUND_KG / 16.0, &["oz", "ounce", "ounces"]),
    def(U::Lb, D::Mass, "lb", POUND_KG, &["lb", "lbs", "pound", "pounds"]),
    def(U::St, D::Mass, "st", POUND_KG * 14.0, &["st", "stone", "stones"]),
    // Volume (base: l)
    def(U::Ml, D::Volume, "ml", 1e-3, &["ml", "milliliter", "milliliters", "millilitre", "millilitres"]),
    def(U::Cl, D::Volume, "cl", 1e-2, &["cl", "centiliter", "centiliters", "centilitre", "centilitres"]),
    def(U::Dl, D::Volume, "dl", 1e-1, &["dl", "deciliter", "deciliters", "decilitre", "decilitres"]),
    def(U::L, D::Volume, "l", 1.0, &["l", "liter", "liters", "litre", "litres"]),
    def(U::M3, D::Volume, "m³", 1e3, &["m³", "m3"]),
    def(U::Tsp, D::Volume, "tsp", US_GAL_L / 768.0, &["tsp", "teaspoon", "teaspoons"]),
    def(U::Tbsp, D::Volume, "tbsp", US_GAL_L / 256.0, &["tbsp", "tablespoon", "tablespoons"]),
    def(U::FlOz, D::Volume, "fl oz", US_GAL_L / 128.0, &["floz"]),
    def(U::Cup, D::Volume, "cup", US_GAL_L / 16.0, &["cup", "cups"]),
    def(U::PtUs, D::Volume, "pt", US_GAL_L / 8.0, &["pint", "pints"]),
    def(U::Qt, D::Volume, "qt", US_GAL_L / 4.0, &["qt", "quart", "quarts"]),
    def(U::Gal, D::Volume, "gal", US_GAL_L, &["gal", "gallon", "gallons"]),
    def(U::ImperialGal, D::Volume, "imperial gal", IMP_GAL_L, &[]),
    def(U::ImperialPt, D::Volume, "imperial pt", IMP_GAL_L / 8.0, &[]),
    // Area (base: m²)
    def(U::Mm2, D::Area, "mm²", 1e-6, &["mm²", "mm2"]),
    def(U::Cm2, D::Area, "cm²", 1e-4, &["cm²", "cm2"]),
    def(U::M2, D::Area, "m²", 1.0, &["m²", "m2"]),
    def(U::Km2, D::Area, "km²", 1e6, &["km²", "km2"]),
    def(U::Ha, D::Area, "ha", 1e4, &["ha", "hectare", "hectares"]),
    def(U::Acre, D::Area, "acre", ACRE_M2, &["acre", "acres"]),
    def(U::SqIn, D::Area, "sq in", INCH_M * INCH_M, &["in²", "in2"]),
    def(U::SqFt, D::Area, "sq ft", FOOT_M * FOOT_M, &["sqft", "ft²", "ft2"]),
    def(U::SqYd, D::Area, "sq yd", YARD_M * YARD_M, &["yd²", "yd2"]),
    def(U::SqMi, D::Area, "sq mi", MILE_M * MILE_M, &["mi²", "mi2"]),
    // Temperature (affine)
    def(U::Celsius, D::Temperature, "°C", 0.0, &["°C", "c", "celsius"]),
    def(U::Fahrenheit, D::Temperature, "°F", 0.0, &["°F", "f", "fahrenheit"]),
    def(U::Kelvin, D::Temperature, "K", 0.0, &["K", "kelvin"]),
    // Speed (base: m/s)
    def(U::Mps, D::Speed, "m/s", 1.0, &["m/s", "mps"]),
    def(U::Kmh, D::Speed, "km/h", 1_000.0 / 3_600.0, &["km/h", "kph", "kmh"]),
    def(U::Mph, D::Speed, "mph", MILE_M / 3_600.0, &["mph", "mi/h"]),
    def(U::Knot, D::Speed, "kn", NAUTICAL_MILE_M / 3_600.0, &["kn", "kt", "knot", "knots"]),
    // Duration (base: s)
    def(U::Ms, D::Duration, "ms", 1e-3, &["ms", "millisecond", "milliseconds"]),
    def(U::Sec, D::Duration, "s", 1.0, &["s", "sec", "secs", "second", "seconds"]),
    def(U::Min, D::Duration, "min", 60.0, &["min", "mins", "minute", "minutes"]),
    def(U::Hour, D::Duration, "h", 3_600.0, &["h", "hr", "hrs", "hour", "hours"]),
    def(U::Day, D::Duration, "d", 86_400.0, &["d", "day", "days"]),
    def(U::Week, D::Duration, "wk", 604_800.0, &["wk", "wks", "week", "weeks"]),
    def(U::Fortnight, D::Duration, "fortnight", 1_209_600.0, &["fortnight", "fortnights"]),
    // Data (SI decimal powers of 1000, IEC binary powers of 1024; base = bit, exact up to PiB)
    def(U::Bit, D::Data, "bit", 1.0, &["bit", "bits"]),
    def(U::Byte, D::Data, "B", 8.0, &["B", "byte", "bytes"]),
    def(U::KB, D::Data, "kB", 8e3, &["kB", "kilobyte", "kilobytes"]),
    def(U::MB, D::Data, "MB", 8e6, &["MB", "megabyte", "megabytes"]),
    def(U::GB, D::Data, "GB", 8e9, &["GB", "gigabyte", "gigabytes"]),
    def(U::TB, D::Data, "TB", 8e12, &["TB", "terabyte", "terabytes"]),
    def(U::PB, D::Data, "PB", 8e15, &["PB", "petabyte", "petabytes"]),
    def(U::KiB, D::Data, "KiB", 8.0 * KIBI, &["KiB", "kibibyte", "kibibytes"]),
    def(U::MiB, D::Data, "MiB", 8.0 * MEBI, &["MiB", "mebibyte", "mebibytes"]),
    def(U::GiB, D::Data, "GiB", 8.0 * GIBI, &["GiB", "gibibyte", "gibibytes"]),
    def(U::TiB, D::Data, "TiB", 8.0 * TEBI, &["TiB", "tebibyte", "tebibytes"]),
    def(U::PiB, D::Data, "PiB", 8.0 * PEBI, &["PiB", "pebibyte", "pebibytes"]),
    def(U::Kbit, D::Data, "kbit", 1e3, &["kbit", "kbits", "kilobit", "kilobits"]),
    def(U::Mbit, D::Data, "Mbit", 1e6, &["Mbit", "Mbits", "megabit", "megabits"]),
    def(U::Gbit, D::Data, "Gbit", 1e9, &["Gbit", "Gbits", "gigabit", "gigabits"]),
    def(U::Tbit, D::Data, "Tbit", 1e12, &["Tbit", "Tbits", "terabit", "terabits"]),
    def(U::Pbit, D::Data, "Pbit", 1e15, &["Pbit", "Pbits", "petabit", "petabits"]),
    def(U::Kibit, D::Data, "Kibit", KIBI, &["Kibit", "Kibits", "kibibit", "kibibits"]),
    def(U::Mibit, D::Data, "Mibit", MEBI, &["Mibit", "Mibits", "mebibit", "mebibits"]),
    def(U::Gibit, D::Data, "Gibit", GIBI, &["Gibit", "Gibits", "gibibit", "gibibits"]),
    def(U::Tibit, D::Data, "Tibit", TEBI, &["Tibit", "Tibits", "tebibit", "tebibits"]),
    def(U::Pibit, D::Data, "Pibit", PEBI, &["Pibit", "Pibits", "pebibit", "pebibits"]),
    // Data rate (base: bit/s)
    def(U::Bps, D::DataRate, "bit/s", 1.0, &["bit/s", "bps"]),
    def(U::Kbps, D::DataRate, "kbps", 1e3, &["kbps", "kbit/s"]),
    def(U::Mbps, D::DataRate, "Mbps", 1e6, &["Mbps", "Mbit/s"]),
    def(U::Gbps, D::DataRate, "Gbps", 1e9, &["Gbps", "Gbit/s"]),
    def(U::BytePerSec, D::DataRate, "B/s", 8.0, &["B/s"]),
    def(U::KBytePerSec, D::DataRate, "kB/s", 8e3, &["kB/s"]),
    def(U::MBytePerSec, D::DataRate, "MB/s", 8e6, &["MB/s"]),
    def(U::GBytePerSec, D::DataRate, "GB/s", 8e9, &["GB/s"]),
    // Energy (base: J)
    def(U::Joule, D::Energy, "J", 1.0, &["J", "joule", "joules"]),
    def(U::KJoule, D::Energy, "kJ", 1e3, &["kJ", "kilojoule", "kilojoules"]),
    def(U::Cal, D::Energy, "cal", 4.184, &["cal", "calorie", "calories"]),
    def(U::KCal, D::Energy, "kcal", 4_184.0, &["kcal", "kilocalorie", "kilocalories"]),
    def(U::Wh, D::Energy, "Wh", 3_600.0, &["Wh"]),
    def(U::KWh, D::Energy, "kWh", 3_600_000.0, &["kWh"]),
    // Power (base: W)
    def(U::Watt, D::Power, "W", 1.0, &["W", "watt", "watts"]),
    def(U::KWatt, D::Power, "kW", 1e3, &["kW", "kilowatt", "kilowatts"]),
    def(U::Hp, D::Power, "hp", HP_W, &["hp", "horsepower"]),
    // Pressure (base: Pa)
    def(U::Pa, D::Pressure, "Pa", 1.0, &["Pa", "pascal", "pascals"]),
    def(U::KPa, D::Pressure, "kPa", 1e3, &["kPa", "kilopascal", "kilopascals"]),
    def(U::Bar, D::Pressure, "bar", 1e5, &["bar", "bars"]),
    def(U::Atm, D::Pressure, "atm", 101_325.0, &["atm", "atmosphere", "atmospheres"]),
    def(U::Psi, D::Pressure, "psi", PSI_PA, &["psi"]),
    def(U::MmHg, D::Pressure, "mmHg", MMHG_PA, &["mmHg"]),
    // Angle (base: rad)
    def(U::Deg, D::Angle, "deg", PI / 180.0, &["deg", "°", "degree", "degrees"]),
    def(U::Rad, D::Angle, "rad", 1.0, &["rad", "radian", "radians"]),
    // Frequency (base: Hz)
    def(U::Hz, D::Frequency, "Hz", 1.0, &["Hz", "hertz"]),
    def(U::KHz, D::Frequency, "kHz", 1e3, &["kHz", "kilohertz"]),
    def(U::MHz, D::Frequency, "MHz", 1e6, &["MHz", "megahertz"]),
    def(U::GHz, D::Frequency, "GHz", 1e9, &["GHz", "gigahertz"]),
];

/// Exact-case overrides where casing selects bits instead of bytes.
pub(super) static EXACT_CASE_UNITS: &[(&str, UnitId)] = &[
    ("Kb", UnitId::Kbit),
    ("Mb", UnitId::Mbit),
    ("Gb", UnitId::Gbit),
    ("Tb", UnitId::Tbit),
    ("Pb", UnitId::Pbit),
];

/// Two-word unit names matched ASCII case-insensitively without allocating a joined string.
pub(super) static TWO_WORD_UNITS: &[(&str, &str, UnitId)] = &[
    ("fl", "oz", UnitId::FlOz),
    ("fluid", "ounce", UnitId::FlOz),
    ("fluid", "ounces", UnitId::FlOz),
    ("imperial", "gal", UnitId::ImperialGal),
    ("imperial", "gallon", UnitId::ImperialGal),
    ("imperial", "gallons", UnitId::ImperialGal),
    ("imp", "gal", UnitId::ImperialGal),
    ("imperial", "pt", UnitId::ImperialPt),
    ("imperial", "pint", UnitId::ImperialPt),
    ("imperial", "pints", UnitId::ImperialPt),
    ("imp", "pt", UnitId::ImperialPt),
    ("sq", "mm", UnitId::Mm2),
    ("sq", "cm", UnitId::Cm2),
    ("sq", "m", UnitId::M2),
    ("sq", "km", UnitId::Km2),
    ("sq", "in", UnitId::SqIn),
    ("sq", "ft", UnitId::SqFt),
    ("sq", "yd", UnitId::SqYd),
    ("sq", "mi", UnitId::SqMi),
    ("nautical", "mile", UnitId::Nmi),
    ("nautical", "miles", UnitId::Nmi),
    ("metric", "ton", UnitId::Tonne),
    ("metric", "tons", UnitId::Tonne),
    ("cubic", "meter", UnitId::M3),
    ("cubic", "meters", UnitId::M3),
    ("cubic", "metre", UnitId::M3),
    ("cubic", "metres", UnitId::M3),
    ("watt", "hour", UnitId::Wh),
    ("watt", "hours", UnitId::Wh),
    ("kilowatt", "hour", UnitId::KWh),
    ("kilowatt", "hours", UnitId::KWh),
];

impl UnitId {
    pub(super) fn def(self) -> &'static UnitDef {
        &UNITS[usize::from(self as u8)]
    }

    pub(super) fn dimension(self) -> Dimension {
        self.def().dimension
    }

    pub(super) fn symbol(self) -> &'static str {
        self.def().symbol
    }

    /// Multiplicative factor to the dimension's base unit. Runtime-scaled units (`rem`, `em`)
    /// read `rem_px` here.
    pub(super) fn factor(self, rem_px: u32) -> f64 {
        match self {
            UnitId::Rem | UnitId::Em => f64::from(rem_px) * PX_M,
            _ => self.def().factor,
        }
    }
}

/// Looks up a single-word unit name, applying exact-case overrides and ambiguous names first.
pub(super) fn lookup_unit(word: &str) -> Option<UnitMatch> {
    for &(exact, id) in EXACT_CASE_UNITS {
        if word == exact {
            return Some(UnitMatch::One(id));
        }
    }
    if word.eq_ignore_ascii_case("pt") {
        return Some(UnitMatch::Ambiguous(UnitId::PtCss, UnitId::PtUs));
    }
    let len = word.len();
    for def in UNITS {
        for &name in def.names {
            if name.len() == len && name.eq_ignore_ascii_case(word) {
                return Some(UnitMatch::One(def.id));
            }
        }
    }
    None
}

/// Looks up a two-word unit name (such as `fl oz` or `sq ft`) without allocating.
pub(super) fn lookup_two_word_unit(first: &str, second: &str) -> Option<UnitId> {
    let f_len = first.len();
    let s_len = second.len();
    for &(w1, w2, id) in TWO_WORD_UNITS {
        if w1.len() == f_len
            && w2.len() == s_len
            && w1.eq_ignore_ascii_case(first)
            && w2.eq_ignore_ascii_case(second)
        {
            return Some(id);
        }
    }
    None
}

/// Converts a temperature value between `from` and `to` using exact NIST SP 811 affine formulas.
pub(super) fn convert_temperature(value: f64, from: UnitId, to: UnitId) -> Option<f64> {
    let celsius = match from {
        UnitId::Celsius => value,
        UnitId::Fahrenheit => (value - 32.0) / 1.8,
        UnitId::Kelvin => value - 273.15,
        _ => return None,
    };
    let out = match to {
        UnitId::Celsius => celsius,
        UnitId::Fahrenheit => celsius * 1.8 + 32.0,
        UnitId::Kelvin => celsius + 273.15,
        _ => return None,
    };
    out.is_finite().then_some(out)
}
