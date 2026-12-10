//! Store index and blob fetching over `flash-http`'s `FirstPartyClient` or a local test fixture.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use flash_http::{FirstPartyClient, FirstPartyConfig, FirstPartyError, HttpTimeouts, ProxyChoice};
use flash_types::signed_index::{INDEX_BYTES, INDEX_CERT_BYTES};
use flash_types::store::{STORE_ROOT_KEY, decode_hex_fixed};
use ring::digest::{Context, SHA256};

use crate::cloud::origin::CloudOrigins;

/// Maximum byte length of a signed store index file (envelope headers + cert + index body).
pub const STORE_INDEX_FILE_BYTES: usize = 512 + INDEX_CERT_BYTES + INDEX_BYTES;
/// Per-blob end-to-end download timeout (120 seconds for up to 16 MiB on slow links).
pub const STORE_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
/// Connect timeout for store HTTP requests.
pub const STORE_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Result of fetching `/store/index`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexFetchResult {
    /// Server returned `304 Not Modified` (cached copy remains current).
    NotModified,
    /// Server returned `200 OK` with raw signed envelope bytes and optional `ETag`.
    Fetched {
        bytes: Vec<u8>,
        etag: Option<String>,
    },
    /// No store origin is configured (a build without `FLASH_CLOUD_ORIGIN` and no dev origin).
    Unavailable,
}

/// Failure when fetching a store index or blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreFetchError {
    /// Transport, DNS, timeout, or cancellation failure.
    Offline,
    /// HTTP 4xx/5xx or protocol refusal.
    Http(u16),
    /// Response exceeded cap or digest mismatch.
    Integrity(&'static str),
    /// Local fixture I/O failure.
    Io,
}

/// Test-hook fixture override set by `flash_test_set_store_source`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreFixtureSource {
    /// Fixture directory containing `store/index` and `store/blobs/<sha256>`.
    pub folder: PathBuf,
    /// Pinned 32-byte Ed25519 root public key for this fixture.
    pub root_key: [u8; 32],
}

/// Computes the lowercase SHA-256 hex digest of `bytes`.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut ctx = Context::new(&SHA256);
    ctx.update(bytes);
    let digest = ctx.finish();
    flash_types::store::encode_hex_lower(digest.as_ref())
}

/// Optional build-time production Ed25519 root public key (64 lowercase hex characters), injected
/// for official releases just like `FLASH_CLOUD_ORIGIN`. Open-source builds without this env var
/// keep no compiled-in production store root key.
pub const BUILD_STORE_ROOT_KEY: Option<&str> = option_env!("FLASH_STORE_ROOT_KEY");

/// Resolves the active root public keys for index verification.
///
/// A development root key is accepted only when developer mode is on AND a development origin is
/// active (never in normal production use).
#[must_use]
pub fn resolve_root_keys(
    fixture: Option<&StoreFixtureSource>,
    origins: Option<&CloudOrigins>,
    developer_mode: bool,
    dev_root_hex: &str,
) -> Vec<[u8; 32]> {
    if let Some(fix) = fixture {
        return vec![fix.root_key];
    }
    let mut keys = Vec::new();
    if developer_mode
        && origins.is_some_and(|o| o.is_development)
        && !dev_root_hex.is_empty()
        && let Some(key) = decode_hex_fixed::<32>(dev_root_hex)
    {
        keys.push(key);
    }
    if let Some(prod_hex) = STORE_ROOT_KEY.or(BUILD_STORE_ROOT_KEY)
        && let Some(prod_key) = decode_hex_fixed::<32>(prod_hex)
    {
        keys.push(prod_key);
    }
    keys
}

/// Fetches `/store/index` from the fixture folder or from the active store origin.
pub fn fetch_index(
    fixture: Option<&StoreFixtureSource>,
    origins: Option<&CloudOrigins>,
    proxy: ProxyChoice,
    user_agent: &str,
    if_none_match: Option<&str>,
    cancel: &AtomicBool,
) -> Result<IndexFetchResult, StoreFetchError> {
    if let Some(fix) = fixture {
        return fetch_index_fixture(fix, if_none_match);
    }
    let Some(origins) = origins else {
        return Ok(IndexFetchResult::Unavailable);
    };
    let client = build_store_client(origins, proxy, user_agent)?;
    let url = format!("{}/store/index", origins.store.canonical());
    let resp = client
        .get_conditional(&url, if_none_match, STORE_INDEX_FILE_BYTES, Some(cancel))
        .map_err(|err| map_http_error(&err))?;
    if resp.status == 304 {
        return Ok(IndexFetchResult::NotModified);
    }
    if resp.status != 200 {
        return Err(StoreFetchError::Http(resp.status));
    }
    let etag = resp.header("etag").map(str::to_owned);
    Ok(IndexFetchResult::Fetched {
        bytes: resp.body,
        etag,
    })
}

/// Parameters describing a verified store blob fetch.
pub struct BlobRequest<'a> {
    pub expected_sha256: &'a str,
    pub expected_size: usize,
    pub max_cap: usize,
}

/// Returns true only when `s` is strictly 64 lowercase ASCII hex characters.
#[must_use]
pub fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && decode_hex_fixed::<32>(s).is_some()
}

/// Fetches `/store/blobs/<sha256>` and verifies exact byte length and SHA-256 digest.
pub fn fetch_blob(
    fixture: Option<&StoreFixtureSource>,
    origins: Option<&CloudOrigins>,
    proxy: ProxyChoice,
    user_agent: &str,
    req: &BlobRequest<'_>,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, StoreFetchError> {
    if !is_valid_sha256_hex(req.expected_sha256) {
        return Err(StoreFetchError::Integrity("invalid blob sha256"));
    }
    if req.expected_size > req.max_cap {
        return Err(StoreFetchError::Integrity("blob exceeds size cap"));
    }
    let bytes = if let Some(fix) = fixture {
        let path = fix
            .folder
            .join("store")
            .join("blobs")
            .join(req.expected_sha256);
        fs::read(&path).map_err(|_| StoreFetchError::Io)?
    } else {
        let Some(origins) = origins else {
            return Err(StoreFetchError::Offline);
        };
        let client = build_store_client(origins, proxy, user_agent)?;
        let url = format!(
            "{}/store/blobs/{}",
            origins.store.canonical(),
            req.expected_sha256
        );
        let resp = client
            .get_conditional(&url, None, req.expected_size, Some(cancel))
            .map_err(|err| map_http_error(&err))?;
        if resp.status != 200 {
            return Err(StoreFetchError::Http(resp.status));
        }
        resp.body
    };
    if bytes.len() != req.expected_size {
        return Err(StoreFetchError::Integrity("blob size mismatch"));
    }
    let actual_sha = sha256_hex(&bytes);
    if actual_sha != req.expected_sha256 {
        return Err(StoreFetchError::Integrity("blob sha256 mismatch"));
    }
    Ok(bytes)
}

fn fetch_index_fixture(
    fix: &StoreFixtureSource,
    if_none_match: Option<&str>,
) -> Result<IndexFetchResult, StoreFetchError> {
    let path = fix.folder.join("store").join("index");
    let bytes = fs::read(&path).map_err(|_| StoreFetchError::Io)?;
    if bytes.len() > STORE_INDEX_FILE_BYTES {
        return Err(StoreFetchError::Integrity("fixture index exceeds cap"));
    }
    let etag = format!("\"{}\"", sha256_hex(&bytes));
    if if_none_match == Some(etag.as_str()) {
        return Ok(IndexFetchResult::NotModified);
    }
    Ok(IndexFetchResult::Fetched {
        bytes,
        etag: Some(etag),
    })
}

fn build_store_client(
    origins: &CloudOrigins,
    proxy: ProxyChoice,
    user_agent: &str,
) -> Result<FirstPartyClient, StoreFetchError> {
    FirstPartyClient::new(FirstPartyConfig {
        hosts: vec![origins.store.host.clone()],
        allowed_port: Some(origins.store.port),
        allow_loopback_http: origins.is_development,
        proxy,
        user_agent: user_agent.to_owned(),
        timeouts: HttpTimeouts {
            connect: STORE_CONNECT_TIMEOUT,
            total: STORE_DOWNLOAD_TIMEOUT,
        },
    })
    .map_err(|err| map_http_error(&err))
}

fn map_http_error(err: &FirstPartyError) -> StoreFetchError {
    match err {
        FirstPartyError::Offline
        | FirstPartyError::Proxy
        | FirstPartyError::ProxyAutoUnsupported
        | FirstPartyError::Tls => StoreFetchError::Offline,
        FirstPartyError::Server(reason) => StoreFetchError::Integrity(reason),
    }
}
