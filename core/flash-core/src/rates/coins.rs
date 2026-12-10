//! Static table of supported cryptocurrencies mapped to `CoinGecko` IDs.
//!
//! Excludes wrapped, staked, bridged, institutional, and fund tokens, and any symbol under two
//! letters or colliding with a built-in unit, base name, keyword, place, or ISO 4217 code.

/// Maximum entries in the static coin table.
pub const COIN_TABLE_SIZE: usize = 40;

/// One supported cryptocurrency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoinDef {
    /// Uppercase ASCII ticker symbol (2..=6 bytes).
    pub symbol: &'static str,
    /// `CoinGecko` API coin identifier (`ids` query parameter).
    pub coingecko_id: &'static str,
    /// Display name.
    pub name: &'static str,
}

/// Index into [`COINS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CoinId(pub u8);

impl CoinId {
    /// Returns the static definition of this coin.
    #[must_use]
    pub const fn def(self) -> &'static CoinDef {
        &COINS[self.0 as usize]
    }

    /// Returns the uppercase ticker symbol.
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        self.def().symbol
    }

    /// Returns the `CoinGecko` API id.
    #[must_use]
    pub const fn coingecko_id(self) -> &'static str {
        self.def().coingecko_id
    }
}

/// Top coins by market cap, sorted strictly ascending by uppercase `symbol`.
pub const COINS: &[CoinDef] = &[
    CoinDef {
        symbol: "AAVE",
        coingecko_id: "aave",
        name: "Aave",
    },
    CoinDef {
        symbol: "ADA",
        coingecko_id: "cardano",
        name: "Cardano",
    },
    CoinDef {
        symbol: "ALGO",
        coingecko_id: "algorand",
        name: "Algorand",
    },
    CoinDef {
        symbol: "APT",
        coingecko_id: "aptos",
        name: "Aptos",
    },
    CoinDef {
        symbol: "ARB",
        coingecko_id: "arbitrum",
        name: "Arbitrum",
    },
    CoinDef {
        symbol: "ATOM",
        coingecko_id: "cosmos",
        name: "Cosmos",
    },
    CoinDef {
        symbol: "AVAX",
        coingecko_id: "avalanche-2",
        name: "Avalanche",
    },
    CoinDef {
        symbol: "BCH",
        coingecko_id: "bitcoin-cash",
        name: "Bitcoin Cash",
    },
    CoinDef {
        symbol: "BNB",
        coingecko_id: "binancecoin",
        name: "BNB",
    },
    CoinDef {
        symbol: "BTC",
        coingecko_id: "bitcoin",
        name: "Bitcoin",
    },
    CoinDef {
        symbol: "CRO",
        coingecko_id: "crypto-com-chain",
        name: "Cronos",
    },
    CoinDef {
        symbol: "DAI",
        coingecko_id: "dai",
        name: "Dai",
    },
    CoinDef {
        symbol: "DOGE",
        coingecko_id: "dogecoin",
        name: "Dogecoin",
    },
    CoinDef {
        symbol: "DOT",
        coingecko_id: "polkadot",
        name: "Polkadot",
    },
    CoinDef {
        symbol: "ETC",
        coingecko_id: "ethereum-classic",
        name: "Ethereum Classic",
    },
    CoinDef {
        symbol: "ETH",
        coingecko_id: "ethereum",
        name: "Ethereum",
    },
    CoinDef {
        symbol: "FIL",
        coingecko_id: "filecoin",
        name: "Filecoin",
    },
    CoinDef {
        symbol: "HBAR",
        coingecko_id: "hedera-hashgraph",
        name: "Hedera",
    },
    CoinDef {
        symbol: "ICP",
        coingecko_id: "internet-computer",
        name: "Internet Computer",
    },
    CoinDef {
        symbol: "INJ",
        coingecko_id: "injective-protocol",
        name: "Injective",
    },
    CoinDef {
        symbol: "KAS",
        coingecko_id: "kaspa",
        name: "Kaspa",
    },
    CoinDef {
        symbol: "LINK",
        coingecko_id: "chainlink",
        name: "Chainlink",
    },
    CoinDef {
        symbol: "LTC",
        coingecko_id: "litecoin",
        name: "Litecoin",
    },
    CoinDef {
        symbol: "NEAR",
        coingecko_id: "near",
        name: "NEAR Protocol",
    },
    CoinDef {
        symbol: "OP",
        coingecko_id: "optimism",
        name: "Optimism",
    },
    CoinDef {
        symbol: "PEPE",
        coingecko_id: "pepe",
        name: "Pepe",
    },
    CoinDef {
        symbol: "RENDER",
        coingecko_id: "render-token",
        name: "Render",
    },
    CoinDef {
        symbol: "SHIB",
        coingecko_id: "shiba-inu",
        name: "Shiba Inu",
    },
    CoinDef {
        symbol: "SOL",
        coingecko_id: "solana",
        name: "Solana",
    },
    CoinDef {
        symbol: "SUI",
        coingecko_id: "sui",
        name: "Sui",
    },
    CoinDef {
        symbol: "TON",
        coingecko_id: "the-open-network",
        name: "Toncoin",
    },
    CoinDef {
        symbol: "TRX",
        coingecko_id: "tron",
        name: "TRON",
    },
    CoinDef {
        symbol: "UNI",
        coingecko_id: "uniswap",
        name: "Uniswap",
    },
    CoinDef {
        symbol: "USDC",
        coingecko_id: "usd-coin",
        name: "USD Coin",
    },
    CoinDef {
        symbol: "USDT",
        coingecko_id: "tether",
        name: "Tether",
    },
    CoinDef {
        symbol: "VET",
        coingecko_id: "vechain",
        name: "VeChain",
    },
    CoinDef {
        symbol: "XLM",
        coingecko_id: "stellar",
        name: "Stellar",
    },
    CoinDef {
        symbol: "XMR",
        coingecko_id: "monero",
        name: "Monero",
    },
    CoinDef {
        symbol: "XRP",
        coingecko_id: "ripple",
        name: "XRP",
    },
    CoinDef {
        symbol: "YFI",
        coingecko_id: "yearn-finance",
        name: "yearn.finance",
    },
];

/// Looks up a cryptocurrency by ASCII case-insensitive symbol (2..=6 ASCII letters).
#[must_use]
pub fn lookup_coin(symbol: &str) -> Option<CoinId> {
    let bytes = symbol.as_bytes();
    if !(2..=6).contains(&bytes.len()) || !bytes.iter().all(u8::is_ascii_alphabetic) {
        return None;
    }
    let mut upper = [0_u8; 6];
    for (dst, &src) in upper.iter_mut().zip(bytes) {
        *dst = src.to_ascii_uppercase();
    }
    let key = std::str::from_utf8(&upper[..bytes.len()]).ok()?;
    let idx = COINS.binary_search_by_key(&key, |c| c.symbol).ok()?;
    u8::try_from(idx).ok().map(CoinId)
}
