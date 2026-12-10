//! First-party HTTP transport for ECB, Frankfurter, `CoinGecko`, and public IP endpoints.
//!
//! Each operation builds a fresh [`FirstPartyClient`] with the exact host allowlist and drops it
//! when done so no agent, pool, or TLS root store outlives the operation.

use flash_http::{
    FirstPartyClient, FirstPartyConfig, FirstPartyError, FirstPartyResponse, HttpTimeouts,
    ProxyChoice,
};

use super::ecb::RATES_REPLY_BODY_BYTES;
use super::public_ip::IP_REPLY_BODY_BYTES;
use super::store::RatesReason;

/// ECB daily reference rates URL.
pub const ECB_URL: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
/// Frankfurter v2 EUR-base rates URL.
pub const FRANKFURTER_V2_URL: &str = "https://api.frankfurter.dev/v2/rates?base=EUR";
/// `CoinGecko` Demo / keyless simple price root.
pub const COINGECKO_SIMPLE_PRICE_URL: &str = "https://api.coingecko.com/api/v3/simple/price";
/// Primary IPv4 public-IP URL (icanhazip, operated by Cloudflare).
pub const ICANHAZIP_V4_URL: &str = "https://ipv4.icanhazip.com/";
/// Primary IPv6 public-IP URL (icanhazip, operated by Cloudflare).
pub const ICANHAZIP_V6_URL: &str = "https://ipv6.icanhazip.com/";
/// Fallback IPv4 public-IP URL (ipify).
pub const IPIFY_V4_URL: &str = "https://api.ipify.org/";
/// Fallback IPv6 public-IP URL (ipify).
pub const IPIFY_V6_URL: &str = "https://api6.ipify.org/";

/// Exact host allowlist for all rates and public-IP requests.
pub const ALLOWED_HOSTS: &[&str] = &[
    "www.ecb.europa.eu",
    "api.frankfurter.dev",
    "api.coingecko.com",
    "ipv4.icanhazip.com",
    "ipv6.icanhazip.com",
    "api.ipify.org",
    "api6.ipify.org",
];

/// Raw HTTP reply returned by [`RatesTransport`].
#[derive(Debug, Clone)]
pub struct RatesHttpResponse {
    /// HTTP status code.
    pub status: u16,
    /// Optional `Retry-After` header value.
    pub retry_after: Option<String>,
    /// Response body bytes.
    pub body: Vec<u8>,
}

/// Transport seam for rates and public-IP requests (real HTTP in production, scripted in tests).
pub trait RatesTransport: Send + Sync {
    /// Performs one GET request to `url` with `accept`, optional `api_key` (`x-cg-demo-api-key`),
    /// `proxy`, and `max_body_bytes`.
    fn get(
        &self,
        url: &str,
        accept: &str,
        api_key: Option<&str>,
        proxy: &ProxyChoice,
        max_body_bytes: usize,
    ) -> Result<RatesHttpResponse, RatesReason>;
}

/// Production transport backed by [`FirstPartyClient`] on `flash-http`.
#[derive(Debug, Clone)]
pub struct LiveRatesTransport {
    user_agent: String,
    timeouts: HttpTimeouts,
}

impl LiveRatesTransport {
    /// Creates a transport with `User-Agent: Flash/<build_version>`.
    #[must_use]
    pub fn new(user_agent: String) -> Self {
        Self {
            user_agent,
            timeouts: HttpTimeouts::default(),
        }
    }

    /// Builds a fresh [`FirstPartyClient`] for one operation.
    pub fn build_client(&self, proxy: &ProxyChoice) -> Result<FirstPartyClient, RatesReason> {
        let cfg = FirstPartyConfig {
            hosts: ALLOWED_HOSTS.iter().map(|&h| h.to_owned()).collect(),
            allowed_port: None,
            allow_loopback_http: false,
            proxy: proxy.clone(),
            user_agent: self.user_agent.clone(),
            timeouts: self.timeouts,
        };
        FirstPartyClient::new(cfg).map_err(|e| classify_first_party_error(&e))
    }
}

impl RatesTransport for LiveRatesTransport {
    fn get(
        &self,
        url: &str,
        accept: &str,
        api_key: Option<&str>,
        proxy: &ProxyChoice,
        max_body_bytes: usize,
    ) -> Result<RatesHttpResponse, RatesReason> {
        let client = self.build_client(proxy)?;
        execute_on_client(&client, url, accept, api_key, max_body_bytes)
    }
}

/// Executes one rates GET request on an existing [`FirstPartyClient`].
pub fn execute_on_client(
    client: &FirstPartyClient,
    url: &str,
    accept: &str,
    api_key: Option<&str>,
    max_body_bytes: usize,
) -> Result<RatesHttpResponse, RatesReason> {
    let header_pair = api_key.map(|k| ("x-cg-demo-api-key", k));
    let extra = header_pair.as_slice();
    let resp = client
        .get_with_headers(url, accept, extra, max_body_bytes)
        .map_err(|e| classify_first_party_error(&e))?;
    Ok(from_first_party_response(resp))
}

fn from_first_party_response(resp: FirstPartyResponse) -> RatesHttpResponse {
    let retry_after = resp.header("retry-after").map(str::to_owned);
    RatesHttpResponse {
        status: resp.status,
        retry_after,
        body: resp.body,
    }
}

/// Maps a [`FirstPartyError`] variant to a [`RatesReason`].
#[must_use]
pub const fn classify_first_party_error(err: &FirstPartyError) -> RatesReason {
    match err {
        FirstPartyError::Offline => RatesReason::Offline,
        FirstPartyError::Proxy => RatesReason::Proxy,
        FirstPartyError::ProxyAutoUnsupported => RatesReason::ProxyAutoUnsupported,
        FirstPartyError::Tls => RatesReason::Tls,
        FirstPartyError::Server(_) => RatesReason::Server,
    }
}

/// Builds the `CoinGecko` `/simple/price` URL for a fixed static `coin_id` and `vs_lower`.
#[must_use]
pub fn coingecko_url(coin_id: &str, vs_lower: &str) -> String {
    format!(
        "{COINGECKO_SIMPLE_PRICE_URL}?ids={coin_id}&vs_currencies={vs_lower}&include_last_updated_at=true"
    )
}

/// Returns the byte cap for a rates reply.
#[must_use]
pub const fn rates_body_cap() -> usize {
    RATES_REPLY_BODY_BYTES
}

/// Returns the byte cap for a public-IP reply.
#[must_use]
pub const fn ip_body_cap() -> usize {
    IP_REPLY_BODY_BYTES
}
