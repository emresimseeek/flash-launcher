//! Static ISO 4217 currency table, English currency word aliases, and `CoinGecko` target sets.
//!
//! All tables live in static read-only memory (`rodata`) and are searched via binary search with
//! zero heap allocation.

use super::coins::{CoinId, lookup_coin};

/// One active ISO 4217 fiat currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FiatDef {
    /// Uppercase 3-letter ISO 4217 code.
    pub code: &'static str,
    /// ISO 4217 minor unit decimal places (`0`, `2`, `3`, or `4`).
    pub minor_units: u8,
}

/// Index into [`FIAT_CURRENCIES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FiatId(pub u8);

impl FiatId {
    /// Returns the static definition of this currency.
    #[must_use]
    pub const fn def(self) -> &'static FiatDef {
        &FIAT_CURRENCIES[self.0 as usize]
    }

    /// Returns the uppercase 3-letter ISO 4217 code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        self.def().code
    }

    /// Returns the ISO 4217 minor unit decimal places.
    #[must_use]
    pub const fn minor_units(self) -> u8 {
        self.def().minor_units
    }
}

/// Either a fiat ISO 4217 currency or a supported cryptocurrency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CurrencyId {
    /// An ISO 4217 fiat currency.
    Fiat(FiatId),
    /// A cryptocurrency from the static coin table.
    Coin(CoinId),
}

impl CurrencyId {
    /// Returns the uppercase display code or symbol (e.g. `"USD"`, `"TRY"`, `"BTC"`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Fiat(id) => id.code(),
            Self::Coin(id) => id.symbol(),
        }
    }

    /// Whether this currency is a cryptocurrency.
    #[must_use]
    pub const fn is_coin(self) -> bool {
        matches!(self, Self::Coin(_))
    }

    /// Whether `CoinGecko` accepts this currency as a `vs_currencies` target.
    #[must_use]
    pub fn is_coingecko_target(self) -> bool {
        let code = self.code();
        match self {
            Self::Fiat(_) => COINGECKO_FIAT_TARGETS.binary_search(&code).is_ok(),
            Self::Coin(_) => COINGECKO_COIN_TARGETS.binary_search(&code).is_ok(),
        }
    }
}

/// Active ISO 4217 currencies with numeric minor units, sorted ascending by uppercase code.
///
/// Excludes metals (`XAU`, `XAG`, `XPD`, `XPT`), funds/special units (`XDR`, `XBA`-`XBD`, `XSU`,
/// `XUA`), and test/no-currency codes (`XTS`, `XXX`). Regional currencies (`XAF`, `XCD`, `XCG`,
/// `XOF`, `XPF`) are kept.
pub const FIAT_CURRENCIES: &[FiatDef] = &[
    FiatDef {
        code: "AED",
        minor_units: 2,
    },
    FiatDef {
        code: "AFN",
        minor_units: 2,
    },
    FiatDef {
        code: "ALL",
        minor_units: 2,
    },
    FiatDef {
        code: "AMD",
        minor_units: 2,
    },
    FiatDef {
        code: "AOA",
        minor_units: 2,
    },
    FiatDef {
        code: "ARS",
        minor_units: 2,
    },
    FiatDef {
        code: "AUD",
        minor_units: 2,
    },
    FiatDef {
        code: "AWG",
        minor_units: 2,
    },
    FiatDef {
        code: "AZN",
        minor_units: 2,
    },
    FiatDef {
        code: "BAM",
        minor_units: 2,
    },
    FiatDef {
        code: "BBD",
        minor_units: 2,
    },
    FiatDef {
        code: "BDT",
        minor_units: 2,
    },
    FiatDef {
        code: "BGN",
        minor_units: 2,
    },
    FiatDef {
        code: "BHD",
        minor_units: 3,
    },
    FiatDef {
        code: "BIF",
        minor_units: 0,
    },
    FiatDef {
        code: "BMD",
        minor_units: 2,
    },
    FiatDef {
        code: "BND",
        minor_units: 2,
    },
    FiatDef {
        code: "BOB",
        minor_units: 2,
    },
    FiatDef {
        code: "BRL",
        minor_units: 2,
    },
    FiatDef {
        code: "BSD",
        minor_units: 2,
    },
    FiatDef {
        code: "BTN",
        minor_units: 2,
    },
    FiatDef {
        code: "BWP",
        minor_units: 2,
    },
    FiatDef {
        code: "BYN",
        minor_units: 2,
    },
    FiatDef {
        code: "BZD",
        minor_units: 2,
    },
    FiatDef {
        code: "CAD",
        minor_units: 2,
    },
    FiatDef {
        code: "CDF",
        minor_units: 2,
    },
    FiatDef {
        code: "CHF",
        minor_units: 2,
    },
    FiatDef {
        code: "CLP",
        minor_units: 0,
    },
    FiatDef {
        code: "CNY",
        minor_units: 2,
    },
    FiatDef {
        code: "COP",
        minor_units: 2,
    },
    FiatDef {
        code: "CRC",
        minor_units: 2,
    },
    FiatDef {
        code: "CUP",
        minor_units: 2,
    },
    FiatDef {
        code: "CVE",
        minor_units: 2,
    },
    FiatDef {
        code: "CZK",
        minor_units: 2,
    },
    FiatDef {
        code: "DJF",
        minor_units: 0,
    },
    FiatDef {
        code: "DKK",
        minor_units: 2,
    },
    FiatDef {
        code: "DOP",
        minor_units: 2,
    },
    FiatDef {
        code: "DZD",
        minor_units: 2,
    },
    FiatDef {
        code: "EGP",
        minor_units: 2,
    },
    FiatDef {
        code: "ERN",
        minor_units: 2,
    },
    FiatDef {
        code: "ETB",
        minor_units: 2,
    },
    FiatDef {
        code: "EUR",
        minor_units: 2,
    },
    FiatDef {
        code: "FJD",
        minor_units: 2,
    },
    FiatDef {
        code: "FKP",
        minor_units: 2,
    },
    FiatDef {
        code: "GBP",
        minor_units: 2,
    },
    FiatDef {
        code: "GEL",
        minor_units: 2,
    },
    FiatDef {
        code: "GHS",
        minor_units: 2,
    },
    FiatDef {
        code: "GIP",
        minor_units: 2,
    },
    FiatDef {
        code: "GMD",
        minor_units: 2,
    },
    FiatDef {
        code: "GNF",
        minor_units: 0,
    },
    FiatDef {
        code: "GTQ",
        minor_units: 2,
    },
    FiatDef {
        code: "GYD",
        minor_units: 2,
    },
    FiatDef {
        code: "HKD",
        minor_units: 2,
    },
    FiatDef {
        code: "HNL",
        minor_units: 2,
    },
    FiatDef {
        code: "HTG",
        minor_units: 2,
    },
    FiatDef {
        code: "HUF",
        minor_units: 2,
    },
    FiatDef {
        code: "IDR",
        minor_units: 2,
    },
    FiatDef {
        code: "ILS",
        minor_units: 2,
    },
    FiatDef {
        code: "INR",
        minor_units: 2,
    },
    FiatDef {
        code: "IQD",
        minor_units: 3,
    },
    FiatDef {
        code: "IRR",
        minor_units: 2,
    },
    FiatDef {
        code: "ISK",
        minor_units: 0,
    },
    FiatDef {
        code: "JMD",
        minor_units: 2,
    },
    FiatDef {
        code: "JOD",
        minor_units: 3,
    },
    FiatDef {
        code: "JPY",
        minor_units: 0,
    },
    FiatDef {
        code: "KES",
        minor_units: 2,
    },
    FiatDef {
        code: "KGS",
        minor_units: 2,
    },
    FiatDef {
        code: "KHR",
        minor_units: 2,
    },
    FiatDef {
        code: "KMF",
        minor_units: 0,
    },
    FiatDef {
        code: "KPW",
        minor_units: 2,
    },
    FiatDef {
        code: "KRW",
        minor_units: 0,
    },
    FiatDef {
        code: "KWD",
        minor_units: 3,
    },
    FiatDef {
        code: "KYD",
        minor_units: 2,
    },
    FiatDef {
        code: "KZT",
        minor_units: 2,
    },
    FiatDef {
        code: "LAK",
        minor_units: 2,
    },
    FiatDef {
        code: "LBP",
        minor_units: 2,
    },
    FiatDef {
        code: "LKR",
        minor_units: 2,
    },
    FiatDef {
        code: "LRD",
        minor_units: 2,
    },
    FiatDef {
        code: "LSL",
        minor_units: 2,
    },
    FiatDef {
        code: "LYD",
        minor_units: 3,
    },
    FiatDef {
        code: "MAD",
        minor_units: 2,
    },
    FiatDef {
        code: "MDL",
        minor_units: 2,
    },
    FiatDef {
        code: "MGA",
        minor_units: 2,
    },
    FiatDef {
        code: "MKD",
        minor_units: 2,
    },
    FiatDef {
        code: "MMK",
        minor_units: 2,
    },
    FiatDef {
        code: "MNT",
        minor_units: 2,
    },
    FiatDef {
        code: "MOP",
        minor_units: 2,
    },
    FiatDef {
        code: "MRU",
        minor_units: 2,
    },
    FiatDef {
        code: "MUR",
        minor_units: 2,
    },
    FiatDef {
        code: "MVR",
        minor_units: 2,
    },
    FiatDef {
        code: "MWK",
        minor_units: 2,
    },
    FiatDef {
        code: "MXN",
        minor_units: 2,
    },
    FiatDef {
        code: "MYR",
        minor_units: 2,
    },
    FiatDef {
        code: "MZN",
        minor_units: 2,
    },
    FiatDef {
        code: "NAD",
        minor_units: 2,
    },
    FiatDef {
        code: "NGN",
        minor_units: 2,
    },
    FiatDef {
        code: "NIO",
        minor_units: 2,
    },
    FiatDef {
        code: "NOK",
        minor_units: 2,
    },
    FiatDef {
        code: "NPR",
        minor_units: 2,
    },
    FiatDef {
        code: "NZD",
        minor_units: 2,
    },
    FiatDef {
        code: "OMR",
        minor_units: 3,
    },
    FiatDef {
        code: "PAB",
        minor_units: 2,
    },
    FiatDef {
        code: "PEN",
        minor_units: 2,
    },
    FiatDef {
        code: "PGK",
        minor_units: 2,
    },
    FiatDef {
        code: "PHP",
        minor_units: 2,
    },
    FiatDef {
        code: "PKR",
        minor_units: 2,
    },
    FiatDef {
        code: "PLN",
        minor_units: 2,
    },
    FiatDef {
        code: "PYG",
        minor_units: 0,
    },
    FiatDef {
        code: "QAR",
        minor_units: 2,
    },
    FiatDef {
        code: "RON",
        minor_units: 2,
    },
    FiatDef {
        code: "RSD",
        minor_units: 2,
    },
    FiatDef {
        code: "RUB",
        minor_units: 2,
    },
    FiatDef {
        code: "RWF",
        minor_units: 0,
    },
    FiatDef {
        code: "SAR",
        minor_units: 2,
    },
    FiatDef {
        code: "SBD",
        minor_units: 2,
    },
    FiatDef {
        code: "SCR",
        minor_units: 2,
    },
    FiatDef {
        code: "SDG",
        minor_units: 2,
    },
    FiatDef {
        code: "SEK",
        minor_units: 2,
    },
    FiatDef {
        code: "SGD",
        minor_units: 2,
    },
    FiatDef {
        code: "SHP",
        minor_units: 2,
    },
    FiatDef {
        code: "SLE",
        minor_units: 2,
    },
    FiatDef {
        code: "SOS",
        minor_units: 2,
    },
    FiatDef {
        code: "SRD",
        minor_units: 2,
    },
    FiatDef {
        code: "SSP",
        minor_units: 2,
    },
    FiatDef {
        code: "STN",
        minor_units: 2,
    },
    FiatDef {
        code: "SVC",
        minor_units: 2,
    },
    FiatDef {
        code: "SYP",
        minor_units: 2,
    },
    FiatDef {
        code: "SZL",
        minor_units: 2,
    },
    FiatDef {
        code: "THB",
        minor_units: 2,
    },
    FiatDef {
        code: "TJS",
        minor_units: 2,
    },
    FiatDef {
        code: "TMT",
        minor_units: 2,
    },
    FiatDef {
        code: "TND",
        minor_units: 3,
    },
    FiatDef {
        code: "TOP",
        minor_units: 2,
    },
    FiatDef {
        code: "TRY",
        minor_units: 2,
    },
    FiatDef {
        code: "TTD",
        minor_units: 2,
    },
    FiatDef {
        code: "TWD",
        minor_units: 2,
    },
    FiatDef {
        code: "TZS",
        minor_units: 2,
    },
    FiatDef {
        code: "UAH",
        minor_units: 2,
    },
    FiatDef {
        code: "UGX",
        minor_units: 0,
    },
    FiatDef {
        code: "USD",
        minor_units: 2,
    },
    FiatDef {
        code: "UYU",
        minor_units: 2,
    },
    FiatDef {
        code: "UZS",
        minor_units: 2,
    },
    FiatDef {
        code: "VED",
        minor_units: 2,
    },
    FiatDef {
        code: "VES",
        minor_units: 2,
    },
    FiatDef {
        code: "VND",
        minor_units: 0,
    },
    FiatDef {
        code: "VUV",
        minor_units: 0,
    },
    FiatDef {
        code: "WST",
        minor_units: 2,
    },
    FiatDef {
        code: "XAF",
        minor_units: 0,
    },
    FiatDef {
        code: "XCD",
        minor_units: 2,
    },
    FiatDef {
        code: "XCG",
        minor_units: 2,
    },
    FiatDef {
        code: "XOF",
        minor_units: 0,
    },
    FiatDef {
        code: "XPF",
        minor_units: 0,
    },
    FiatDef {
        code: "YER",
        minor_units: 2,
    },
    FiatDef {
        code: "ZAR",
        minor_units: 2,
    },
    FiatDef {
        code: "ZMW",
        minor_units: 2,
    },
    FiatDef {
        code: "ZWG",
        minor_units: 2,
    },
];

/// Well-known index of `EUR` in [`FIAT_CURRENCIES`].
pub const EUR_FIAT_ID: FiatId = {
    let mut i = 0;
    while i < FIAT_CURRENCIES.len() {
        let b = FIAT_CURRENCIES[i].code.as_bytes();
        if b.len() == 3 && b[0] == b'E' && b[1] == b'U' && b[2] == b'R' {
            break;
        }
        i += 1;
    }
    assert!(
        i < FIAT_CURRENCIES.len(),
        "EUR missing from FIAT_CURRENCIES"
    );
    #[expect(
        clippy::cast_possible_truncation,
        reason = "table has fewer than 256 entries"
    )]
    FiatId(i as u8)
};

/// Fiat ISO 4217 codes supported as `vs_currencies` by `CoinGecko`, sorted ascending.
pub const COINGECKO_FIAT_TARGETS: &[&str] = &[
    "AED", "ARS", "AUD", "BDT", "BHD", "BMD", "BRL", "CAD", "CHF", "CLP", "CNY", "CZK", "DKK",
    "EUR", "GBP", "GEL", "HKD", "HUF", "IDR", "ILS", "INR", "JPY", "KRW", "KWD", "LKR", "MMK",
    "MXN", "MYR", "NGN", "NOK", "NZD", "PHP", "PKR", "PLN", "RUB", "SAR", "SEK", "SGD", "THB",
    "TRY", "TWD", "UAH", "USD", "VND", "ZAR",
];

/// Coin symbols supported as `vs_currencies` by `CoinGecko`, sorted ascending.
pub const COINGECKO_COIN_TARGETS: &[&str] = &[
    "BCH", "BNB", "BTC", "DOT", "ETH", "LINK", "LTC", "SOL", "XLM", "XRP", "YFI",
];

/// Short word aliases accepted where a currency unit may stand, sorted ascending by lowercase word.
pub const CURRENCY_WORDS: &[(&str, &str)] = &[
    ("bitcoin", "BTC"),
    ("bitcoins", "BTC"),
    ("dollar", "USD"),
    ("dollars", "USD"),
    ("ether", "ETH"),
    ("euro", "EUR"),
    ("euros", "EUR"),
    ("lira", "TRY"),
    ("pound", "GBP"),
    ("pounds", "GBP"),
    ("rmb", "CNY"),
    ("rouble", "RUB"),
    ("roubles", "RUB"),
    ("ruble", "RUB"),
    ("rubles", "RUB"),
    ("rupee", "INR"),
    ("rupees", "INR"),
    ("sterling", "GBP"),
    ("tl", "TRY"),
    ("won", "KRW"),
    ("yen", "JPY"),
    ("yuan", "CNY"),
];

/// Looks up an ISO 4217 fiat currency by ASCII case-insensitive 3-letter code.
#[must_use]
pub fn lookup_fiat(code: &str) -> Option<FiatId> {
    let bytes = code.as_bytes();
    if bytes.len() != 3 || !bytes.iter().all(u8::is_ascii_alphabetic) {
        return None;
    }
    let upper = [
        bytes[0].to_ascii_uppercase(),
        bytes[1].to_ascii_uppercase(),
        bytes[2].to_ascii_uppercase(),
    ];
    let key = std::str::from_utf8(&upper).ok()?;
    let idx = FIAT_CURRENCIES
        .binary_search_by_key(&key, |def| def.code)
        .ok()?;
    u8::try_from(idx).ok().map(FiatId)
}

/// Looks up any currency (ISO 4217 code, coin symbol, or word alias), ASCII case-insensitive.
#[must_use]
pub fn lookup_currency(word: &str) -> Option<CurrencyId> {
    if let Some(fiat) = lookup_fiat(word) {
        return Some(CurrencyId::Fiat(fiat));
    }
    if let Some(coin) = lookup_coin(word) {
        return Some(CurrencyId::Coin(coin));
    }
    let bytes = word.as_bytes();
    if !(2..=8).contains(&bytes.len()) || !bytes.iter().all(u8::is_ascii_alphabetic) {
        return None;
    }
    let mut lower = [0_u8; 8];
    for (dst, &src) in lower.iter_mut().zip(bytes) {
        *dst = src.to_ascii_lowercase();
    }
    let key = std::str::from_utf8(&lower[..bytes.len()]).ok()?;
    let idx = CURRENCY_WORDS
        .binary_search_by_key(&key, |&(w, _)| w)
        .ok()?;
    let target = CURRENCY_WORDS[idx].1;
    if let Some(fiat) = lookup_fiat(target) {
        return Some(CurrencyId::Fiat(fiat));
    }
    lookup_coin(target).map(CurrencyId::Coin)
}
