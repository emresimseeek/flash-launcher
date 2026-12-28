//! Quicklink favicon fetcher and bounded memory/disk cache matching `FaviconCache.swift`.
//! Contacts DuckDuckGo or Google only when `quicklinks.favicon_provider` is not `"off"`.
//! Plain hostnames never leave memory as filenames: disk entries are keyed by SHA-256 hex.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gtk4::gdk;
use gtk4::glib;

/// `URLSessionFaviconFetcher.maxIconBytes` = 524_288.
pub const MAX_ICON_BYTES: usize = 524_288;
/// `URLSessionFaviconFetcher` `timeoutIntervalForRequest` = 5 s.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REDIRECTS: u32 = 3;
const MAX_MEMORY_ENTRIES: usize = 128;
const MAX_DISK_ENTRIES: usize = 256;
const LOCAL_SUFFIXES: &[&str] = &[
    ".local",
    ".localhost",
    ".internal",
    ".lan",
    ".home",
    ".arpa",
];

/// Mirrors `FaviconProvider` (`quicklinks.favicon_provider`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FaviconProvider {
    #[default]
    Off,
    DuckDuckGo,
    Google,
}

impl FaviconProvider {
    pub fn from_setting(raw: &str) -> Self {
        match raw.trim().trim_matches('"') {
            "duckduckgo" => Self::DuckDuckGo,
            "google" => Self::Google,
            _ => Self::Off,
        }
    }

    /// Returns the HTTPS icon endpoint for a validated public host, or `None` when disabled.
    pub fn request_url(self, host: &str) -> Option<String> {
        match self {
            Self::Off => None,
            Self::DuckDuckGo => Some(format!("https://icons.duckduckgo.com/ip3/{host}.ico")),
            Self::Google => Some(format!(
                "https://www.google.com/s2/favicons?domain={host}&sz=64"
            )),
        }
    }
}

/// Extracts a safe lowercased public DNS hostname from an `http(s)` Quicklink template.
/// Rejects IP literals, local names, templates, and non-HTTP schemes.
pub fn favicon_host(template: &str) -> Option<String> {
    let text = template.trim();
    let (scheme, rest) = text.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let mut authority = &rest[..auth_end];
    if let Some((_, after_at)) = authority.rsplit_once('@') {
        authority = after_at;
    }
    if authority.starts_with('[') {
        return None;
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    is_safe_host(&host).then_some(host)
}

pub fn is_safe_host(host: &str) -> bool {
    if host.is_empty()
        || host.len() > 253
        || !host.contains('.')
        || host.starts_with('.')
        || host.ends_with('.')
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return false;
    }
    // All-numeric hosts are IPv4 literals: never leak private addresses to a provider.
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return false;
    }
    if host == "localhost" || LOCAL_SUFFIXES.iter().any(|s| host.ends_with(s)) {
        return false;
    }
    true
}

/// Disk cache filename derived from SHA-256 so hostnames never appear on disk.
pub fn cache_file_name(host: &str) -> String {
    let digest = sha256(host.as_bytes());
    let mut out = String::with_capacity(69);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out.push_str(".icon");
    out
}

#[derive(Default)]
struct CacheInner {
    provider: FaviconProvider,
    folder: PathBuf,
    order: Vec<String>,
    memory: HashMap<String, gdk::Texture>,
    pending: HashSet<String>,
    failed: HashSet<String>,
    on_ready: Option<Rc<dyn Fn()>>,
}

/// Non-blocking favicon cache confined to the GTK main thread.
#[derive(Clone)]
pub struct FaviconCache {
    inner: Rc<RefCell<CacheInner>>,
}

impl FaviconCache {
    pub fn new(folder: PathBuf, provider: FaviconProvider) -> Self {
        Self {
            inner: Rc::new(RefCell::new(CacheInner {
                provider,
                folder,
                ..CacheInner::default()
            })),
        }
    }

    pub fn set_on_ready(&self, cb: impl Fn() + 'static) {
        self.inner.borrow_mut().on_ready = Some(Rc::new(cb));
    }

    pub fn set_provider(&self, next: FaviconProvider) {
        let mut st = self.inner.borrow_mut();
        if st.provider != next {
            st.provider = next;
            st.failed.clear();
            if next == FaviconProvider::Off {
                st.memory.clear();
                st.order.clear();
            }
        }
    }

    /// Returns a cached texture immediately, or starts one bounded background fetch on a miss.
    pub fn texture_or_load(&self, url_template: &str) -> Option<gdk::Texture> {
        let (provider, host, folder) = {
            let st = self.inner.borrow();
            if st.provider == FaviconProvider::Off {
                return None;
            }
            let host = favicon_host(url_template)?;
            if let Some(tex) = st.memory.get(&host) {
                return Some(tex.clone());
            }
            if st.pending.contains(&host) || st.failed.contains(&host) {
                return None;
            }
            (st.provider, host, st.folder.clone())
        };
        let url = provider.request_url(&host)?;
        self.inner.borrow_mut().pending.insert(host.clone());
        let file = folder.join(cache_file_name(&host));

        crate::panel::spawn_worker("flash-favicon", move || {
            let bytes = cached_or_fetched(&file, &folder, &url);
            glib::MainContext::default().invoke(move || {
                crate::panel::with_app_state(move |st| {
                    st.favicons.finish_load(provider, host, bytes);
                });
            });
        });
        None
    }

    /// Stores the decoded texture on the GTK main thread if `provider` still matches.
    pub fn finish_load(&self, provider: FaviconProvider, host: String, bytes: Option<Vec<u8>>) {
        let ready_cb = {
            let mut st = self.inner.borrow_mut();
            st.pending.remove(&host);
            let Some(data) = bytes else {
                st.failed.insert(host);
                return;
            };
            if st.provider != provider {
                return;
            }
            let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from(&data)) else {
                st.failed.insert(host);
                return;
            };
            let inner = &mut *st;
            insert_bounded(
                &mut inner.order,
                &mut inner.memory,
                host,
                tex,
                MAX_MEMORY_ENTRIES,
            );
            inner.on_ready.clone()
        };
        if let Some(cb) = ready_cb {
            cb();
        }
    }
}

fn insert_bounded<V>(
    order: &mut Vec<String>,
    map: &mut HashMap<String, V>,
    key: String,
    val: V,
    cap: usize,
) {
    if map.contains_key(&key) {
        order.retain(|k| k != &key);
    }
    order.push(key.clone());
    map.insert(key, val);
    while order.len() > cap {
        let oldest = order.remove(0);
        map.remove(&oldest);
    }
}

fn cached_or_fetched(file: &Path, folder: &Path, url: &str) -> Option<Vec<u8>> {
    if let Some(cached) = read_bounded_file(file, MAX_ICON_BYTES) {
        return Some(cached);
    }
    let fetched = fetch_https_bounded(url)?;
    if fs::create_dir_all(folder).is_ok() {
        let tmp = file.with_extension("tmp");
        if fs::write(&tmp, &fetched).is_ok() {
            let _ = fs::rename(&tmp, file);
            prune_disk_cache(folder, MAX_DISK_ENTRIES);
        }
    }
    Some(fetched)
}

fn read_bounded_file(path: &Path, max_bytes: usize) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() as usize > max_bytes {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity((meta.len() as usize).min(max_bytes));
    file.take((max_bytes + 1) as u64)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.is_empty() || buf.len() > max_bytes {
        return None;
    }
    Some(buf)
}

fn fetch_https_bounded(url: &str) -> Option<Vec<u8>> {
    if !url.starts_with("https://") {
        return None;
    }
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .max_redirects(MAX_REDIRECTS)
        .build()
        .new_agent();
    let resp = agent
        .get(url)
        .header(
            "User-Agent",
            "FlashLauncher/1.0 (https://github.com/emresimseeek/flash-launcher)",
        )
        .call()
        .ok()?;
    if resp.status().as_u16() != 200 {
        return None;
    }
    let mut reader = resp
        .into_body()
        .into_reader()
        .take((MAX_ICON_BYTES + 1) as u64);
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf).ok()?;
    if buf.is_empty() || buf.len() > MAX_ICON_BYTES {
        return None;
    }
    Some(buf)
}

fn prune_disk_cache(folder: &Path, max_entries: usize) {
    let Ok(read_dir) = fs::read_dir(folder) else {
        return;
    };
    let mut entries: Vec<(SystemTime, PathBuf)> = read_dir
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension().and_then(|s| s.to_str()) != Some("icon") {
                return None;
            }
            let modified = e
                .metadata()
                .ok()?
                .modified()
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some((modified, path))
        })
        .collect();
    if entries.len() <= max_entries {
        return;
    }
    entries.sort_by_key(|(t, _)| *t);
    let remove_count = entries.len() - max_entries;
    for (_, path) in entries.into_iter().take(remove_count) {
        let _ = fs::remove_file(path);
    }
}

/// Self-contained RFC 6234 SHA-256 to avoid adding a crate dependency just for cache keys.
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.as_chunks::<64>().0 {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_settings_and_urls_match_macos() {
        assert_eq!(
            FaviconProvider::from_setting("\"off\""),
            FaviconProvider::Off
        );
        assert_eq!(
            FaviconProvider::from_setting("unknown"),
            FaviconProvider::Off
        );
        assert_eq!(FaviconProvider::Off.request_url("example.com"), None);
        assert_eq!(
            FaviconProvider::from_setting("\"duckduckgo\"").request_url("example.com"),
            Some("https://icons.duckduckgo.com/ip3/example.com.ico".to_owned())
        );
        assert_eq!(
            FaviconProvider::from_setting("google").request_url("example.com"),
            Some("https://www.google.com/s2/favicons?domain=example.com&sz=64".to_owned())
        );
    }

    #[test]
    fn host_filter_rejects_private_local_ipv6_and_templates() {
        assert_eq!(
            favicon_host("https://GitHub.com/search?q={query}"),
            Some("github.com".to_owned())
        );
        assert_eq!(
            favicon_host("https://user:pass@docs.rs:443/std"),
            Some("docs.rs".to_owned())
        );
        assert_eq!(favicon_host("http://127.0.0.1:8080/"), None);
        assert_eq!(favicon_host("http://192.168.1.1/admin"), None);
        assert_eq!(favicon_host("http://[::1]/"), None);
        assert_eq!(favicon_host("http://localhost/"), None);
        assert_eq!(favicon_host("http://router.local/"), None);
        assert_eq!(favicon_host("https://{host}.example.com/"), None);
        assert_eq!(favicon_host("file:///etc/passwd"), None);
    }

    #[test]
    fn disk_cache_filename_uses_sha256_and_hides_host() {
        let name = cache_file_name("abc");
        assert_eq!(
            name,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad.icon"
        );
        let site = cache_file_name("secret.example.com");
        assert!(!site.contains("secret"));
    }

    #[test]
    fn cache_evicts_oldest_entries_above_cap() {
        let mut order = Vec::new();
        let mut map = HashMap::new();
        insert_bounded(&mut order, &mut map, "a".to_owned(), 1, 2);
        insert_bounded(&mut order, &mut map, "b".to_owned(), 2, 2);
        insert_bounded(&mut order, &mut map, "c".to_owned(), 3, 2);
        assert!(!map.contains_key("a"));
        assert_eq!(map.get("b"), Some(&2));
        assert_eq!(map.get("c"), Some(&3));
    }
}
