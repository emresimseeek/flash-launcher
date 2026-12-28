//! Lyrics fetching (`lrclib.net`, opt-in privacy toggle in `<data_dir>/media.json`),
//! LRC synced-lyrics parsing, and pure-Rust blurred ambient cover backdrop generation.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use gtk4::gdk;
use gtk4::gdk::prelude::{TextureExt, TextureExtManual};
use gtk4::glib;
use gtk4::prelude::Cast;

/// `MediaEnrichmentService.maxLyricsCache` = 32.
const MAX_LYRICS_CACHE: usize = 32;
/// `MediaEnrichmentService.requestTimeoutSeconds` = 6 s.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);
/// Response cap for `lrclib.net` JSON payloads (256 KiB).
const MAX_LYRICS_BYTES: usize = 256 * 1024;
/// Small canvas dimension used for fast box-blur ambient backdrop generation.
const BLUR_CANVAS_SIZE: usize = 48;
/// Box-blur passes for a smooth Gaussian approximation.
const BLUR_PASSES: usize = 3;

/// One timestamped lyric line (`[mm:ss.xx] text`).
#[derive(Debug, Clone, PartialEq)]
pub struct SyncedLyricLine {
    pub time_secs: f64,
    pub text: String,
}

/// Resolved lyrics state for one track.
#[derive(Debug, Clone, PartialEq)]
pub enum LyricsResult {
    Synced(Vec<SyncedLyricLine>),
    Plain(String),
    Instrumental,
    Unavailable,
}

#[derive(Default)]
struct LyricsCache {
    order: Vec<String>,
    items: HashMap<String, LyricsResult>,
}

fn cache() -> &'static Mutex<LyricsCache> {
    static CACHE: OnceLock<Mutex<LyricsCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LyricsCache::default()))
}

/// Privacy toggle persisted in `<data_dir>/media.json`. Defaults to `false` (no network request
/// to `lrclib.net` unless the user explicitly turns it on).
pub fn is_lyrics_enabled(data_dir: &Path) -> bool {
    let path = data_dir.join("media.json");
    let Ok(bytes) = std::fs::read(&path) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v.get("show_lyrics")?.as_bool())
        .unwrap_or(false)
}

/// Saves the opt-in lyrics preference in `<data_dir>/media.json`.
pub fn set_lyrics_enabled(data_dir: &Path, enabled: bool) -> Result<(), String> {
    let path = data_dir.join("media.json");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create media settings dir: {e}"))?;
    }
    let body = serde_json::json!({ "show_lyrics": enabled }).to_string();
    std::fs::write(&path, body).map_err(|e| format!("Could not save media setting: {e}"))
}

/// Parses standard LRC synced lyrics (`[mm:ss.xx] line`) sorted chronologically.
pub fn parse_lrc(raw: &str) -> Vec<SyncedLyricLine> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        let mut timestamps = Vec::new();
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(close) = after_open.find(']') else {
                break;
            };
            let stamp = &after_open[..close];
            if let Some(secs) = parse_lrc_timestamp(stamp) {
                timestamps.push(secs);
                rest = &after_open[close + 1..];
            } else {
                break;
            }
        }
        let text = rest.trim();
        if text.is_empty() || timestamps.is_empty() {
            continue;
        }
        for t in timestamps {
            out.push(SyncedLyricLine {
                time_secs: t,
                text: text.to_owned(),
            });
        }
    }
    out.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    out
}

fn parse_lrc_timestamp(stamp: &str) -> Option<f64> {
    let (mins_s, secs_s) = stamp.split_once(':')?;
    let mins: f64 = mins_s.trim().parse().ok()?;
    let secs: f64 = secs_s.trim().parse().ok()?;
    if mins < 0.0 || secs < 0.0 || secs >= 60.0 {
        return None;
    }
    Some(mins * 60.0 + secs)
}

/// Returns the active lyric index for playback position `pos_secs`.
pub fn active_line_index(lines: &[SyncedLyricLine], pos_secs: f64) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let mut best = 0usize;
    for (idx, line) in lines.iter().enumerate() {
        if line.time_secs <= pos_secs + 0.15 {
            best = idx;
        } else {
            break;
        }
    }
    Some(best)
}

/// Fetches synced or plain lyrics from `https://lrclib.net` only when `allow_network` is `true`.
pub fn fetch_lyrics(
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: Option<f64>,
    allow_network: bool,
) -> LyricsResult {
    if !allow_network || title.trim().is_empty() {
        return LyricsResult::Unavailable;
    }
    let key = format!(
        "{}|{}|{}",
        artist.trim().to_ascii_lowercase(),
        title.trim().to_ascii_lowercase(),
        album.trim().to_ascii_lowercase()
    );
    if let Ok(c) = cache().lock()
        && let Some(hit) = c.items.get(&key)
    {
        return hit.clone();
    }

    let result = fetch_lrclib_exact(title, artist, album, duration_secs)
        .or_else(|| fetch_lrclib_search(title, artist))
        .unwrap_or(LyricsResult::Unavailable);

    if let Ok(mut c) = cache().lock() {
        if !c.items.contains_key(&key) {
            c.order.push(key.clone());
            if c.order.len() > MAX_LYRICS_CACHE {
                let oldest = c.order.remove(0);
                c.items.remove(&oldest);
            }
        }
        c.items.insert(key, result.clone());
    }
    result
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => {
                out.push('%');
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{b:02X}"));
            }
        }
    }
    out
}

fn fetch_lrclib_exact(
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: Option<f64>,
) -> Option<LyricsResult> {
    let mut url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}",
        percent_encode_query(title),
        percent_encode_query(artist)
    );
    if !album.is_empty() {
        url.push_str("&album_name=");
        url.push_str(&percent_encode_query(album));
    }
    if let Some(d) = duration_secs.filter(|&d| d > 0.0) {
        let secs = d.round() as u64;
        url.push_str(&format!("&duration={secs}"));
    }
    let body = http_get_bounded(&url)?;
    let val: serde_json::Value = serde_json::from_slice(&body).ok()?;
    decode_lrclib_record(&val)
}

fn fetch_lrclib_search(title: &str, artist: &str) -> Option<LyricsResult> {
    let q = if artist.trim().is_empty() {
        title.trim().to_owned()
    } else {
        format!("{} {}", artist.trim(), title.trim())
    };
    let url = format!(
        "https://lrclib.net/api/search?q={}",
        percent_encode_query(&q)
    );
    let body = http_get_bounded(&url)?;
    let val: serde_json::Value = serde_json::from_slice(&body).ok()?;
    let arr = val.as_array()?;
    for item in arr {
        if let Some(res) = decode_lrclib_record(item) {
            return Some(res);
        }
    }
    None
}

fn decode_lrclib_record(val: &serde_json::Value) -> Option<LyricsResult> {
    if let Some(synced) = val.get("syncedLyrics").and_then(serde_json::Value::as_str) {
        let trimmed = synced.trim();
        if !trimmed.is_empty() {
            let lines = parse_lrc(trimmed);
            if !lines.is_empty() {
                return Some(LyricsResult::Synced(lines));
            }
        }
    }
    if let Some(plain) = val.get("plainLyrics").and_then(serde_json::Value::as_str) {
        let trimmed = plain.trim();
        if !trimmed.is_empty() {
            return Some(LyricsResult::Plain(trimmed.to_owned()));
        }
    }
    if val
        .get("instrumental")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        return Some(LyricsResult::Instrumental);
    }
    None
}

fn http_get_bounded(url: &str) -> Option<Vec<u8>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .max_redirects(2)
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
    if !resp.status().is_success() {
        return None;
    }
    let mut buf = Vec::new();
    resp.into_body()
        .into_reader()
        .take((MAX_LYRICS_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.is_empty() || buf.len() > MAX_LYRICS_BYTES {
        return None;
    }
    Some(buf)
}

/// Builds a soft blurred ambient backdrop texture from `source` on the GTK thread using a small
/// downsampled RGBA box blur (zero extra image dependencies).
pub fn build_blurred_backdrop(source: &gdk::Texture) -> Option<gdk::Texture> {
    let src_w = source.width().max(1) as usize;
    let src_h = source.height().max(1) as usize;
    let stride = src_w * 4;
    let mut bgra = vec![0u8; stride * src_h];
    source.download(&mut bgra, stride);

    let size = BLUR_CANVAS_SIZE;
    let mut buf = vec![0u8; size * size * 4];
    for y in 0..size {
        let sy = (y * src_h) / size;
        for x in 0..size {
            let sx = (x * src_w) / size;
            let si = (sy * src_w + sx) * 4;
            let di = (y * size + x) * 4;
            // Keep BGRA8888 layout for gdk::MemoryTexture.
            buf[di] = bgra[si];
            buf[di + 1] = bgra[si + 1];
            buf[di + 2] = bgra[si + 2];
            buf[di + 3] = bgra[si + 3];
        }
    }

    let mut tmp = vec![0u8; buf.len()];
    for _ in 0..BLUR_PASSES {
        box_blur_pass(&buf, &mut tmp, size, 3);
        std::mem::swap(&mut buf, &mut tmp);
    }

    let bytes = glib::Bytes::from_owned(buf);
    let tex = gdk::MemoryTexture::new(
        size as i32,
        size as i32,
        gdk::MemoryFormat::B8g8r8a8,
        &bytes,
        size * 4,
    );
    Some(tex.upcast())
}

fn box_blur_pass(src: &[u8], dst: &mut [u8], size: usize, radius: usize) {
    let r = radius as isize;
    for y in 0..size {
        for x in 0..size {
            let mut sums = [0u32; 4];
            let mut count = 0u32;
            for dy in -r..=r {
                let ny = (y as isize + dy).clamp(0, size as isize - 1) as usize;
                for dx in -r..=r {
                    let nx = (x as isize + dx).clamp(0, size as isize - 1) as usize;
                    let idx = (ny * size + nx) * 4;
                    sums[0] += u32::from(src[idx]);
                    sums[1] += u32::from(src[idx + 1]);
                    sums[2] += u32::from(src[idx + 2]);
                    sums[3] += u32::from(src[idx + 3]);
                    count += 1;
                }
            }
            let out = (y * size + x) * 4;
            dst[out] = (sums[0] / count) as u8;
            dst[out + 1] = (sums[1] / count) as u8;
            dst[out + 2] = (sums[2] / count) as u8;
            dst[out + 3] = (sums[3] / count) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lrc_timestamps_and_finds_active_line() {
        let lrc =
            "[ti:Song]\n[00:05.00] First line\n[00:12.50][00:40.00] Chorus\n[00:20.00] Verse\n";
        let lines = parse_lrc(lrc);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].text, "First line");
        assert!((lines[1].time_secs - 12.5).abs() < 1e-6);
        assert_eq!(lines[3].text, "Chorus");
        assert_eq!(active_line_index(&lines, 13.0), Some(1));
        assert_eq!(active_line_index(&lines, 25.0), Some(2));
    }

    #[test]
    fn never_fetches_lyrics_when_network_disabled() {
        assert_eq!(
            fetch_lyrics("Midnight Signal", "Harbor Station", "", Some(120.0), false),
            LyricsResult::Unavailable
        );
    }
}
