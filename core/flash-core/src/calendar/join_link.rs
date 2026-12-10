//! Video meeting join link extractor for calendar events.
//!
//! Checks provider-native conference fields first, then scans `location`, `url`, and the first
//! 16 KiB of `notes` for HTTPS Zoom, Google Meet, Microsoft Teams, and Webex links without using
//! regular expressions.

use std::net::IpAddr;

use super::model::CALENDAR_NOTES_BYTES;

/// Matched video conferencing service name (safe for privacy-clean metrics/logs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeetingService {
    Zoom,
    GoogleMeet,
    Teams,
    Webex,
    ProviderField,
}

/// Extracts the single best HTTPS video meeting link from an event's provider fields and text.
#[must_use]
pub fn extract_join_link(
    provider_url: Option<&str>,
    location: &str,
    event_url: &str,
    notes: &str,
) -> Option<(String, MeetingService)> {
    if let Some(raw) = provider_url
        && let Some(clean) = validate_https_meeting_url(raw.trim())
    {
        let service = classify_known_meeting_url(&clean).unwrap_or(MeetingService::ProviderField);
        return Some((clean, service));
    }
    for text in [
        location,
        event_url,
        truncate_utf8(notes, CALENDAR_NOTES_BYTES),
    ] {
        if let Some(found) = scan_text_for_meeting_link(text) {
            return Some(found);
        }
    }
    None
}

/// Classifies an already-validated HTTPS URL against the supported meeting service host/path rules.
#[must_use]
pub fn classify_known_meeting_url(url: &str) -> Option<MeetingService> {
    let (host, path) = split_https_host_path(url)?;
    if (host == "zoom.us" || host.ends_with(".zoom.us"))
        && (path.starts_with("/j/") || path.starts_with("/my/") || path.starts_with("/w/"))
    {
        return Some(MeetingService::Zoom);
    }
    if host == "meet.google.com" && is_google_meet_code_path(path) {
        return Some(MeetingService::GoogleMeet);
    }
    if host == "teams.microsoft.com"
        && (path.starts_with("/l/meetup-join/") || path.starts_with("/meet/"))
    {
        return Some(MeetingService::Teams);
    }
    if host == "teams.live.com" && path.starts_with("/meet/") {
        return Some(MeetingService::Teams);
    }
    if (host == "webex.com" || host.ends_with(".webex.com"))
        && (path.starts_with("/meet/")
            || path.starts_with("/join/")
            || path.starts_with("/wbxmjs/"))
    {
        return Some(MeetingService::Webex);
    }
    None
}

fn scan_text_for_meeting_link(text: &str) -> Option<(String, MeetingService)> {
    let mut rest = text;
    while let Some(pos) = find_https_prefix(rest) {
        let candidate_slice = &rest[pos..];
        let raw_end = candidate_slice
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '(' | ')' | '[' | ']')
            })
            .unwrap_or(candidate_slice.len());
        let trimmed = candidate_slice[..raw_end].trim_end_matches(['.', ',', ';', ':', '!', '?']);
        if let Some(clean) = validate_https_meeting_url(trimmed)
            && let Some(service) = classify_known_meeting_url(&clean)
        {
            return Some((clean, service));
        }
        let advance = pos + 8;
        if advance >= rest.len() {
            break;
        }
        rest = &rest[advance..];
    }
    None
}

fn find_https_prefix(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    if bytes.len() < 8 {
        return None;
    }
    for i in 0..=bytes.len() - 8 {
        if bytes[i..i + 8].eq_ignore_ascii_case(b"https://") {
            return Some(i);
        }
    }
    None
}

/// Validates that `raw` is a clean `https://` URL without userinfo, control bytes, or IP hosts.
fn validate_https_meeting_url(raw: &str) -> Option<String> {
    if raw.len() < 12 || raw.len() > 2048 || raw.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return None;
    }
    let after_scheme = if raw.get(..8)?.eq_ignore_ascii_case("https://") {
        &raw[8..]
    } else {
        return None;
    };
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    if authority.starts_with('[') {
        // Refuse IPv6 literals.
        return None;
    }
    let host = match authority.split_once(':') {
        Some((h, port)) => {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            h
        }
        None => authority,
    };
    if host.is_empty() || host.parse::<IpAddr>().is_ok() {
        return None;
    }
    if !host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    Some(format!("https://{after_scheme}"))
}

fn split_https_host_path(url: &str) -> Option<(String, &str)> {
    let after = url.strip_prefix("https://")?;
    let auth_end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let authority = &after[..auth_end];
    let host = authority
        .split_once(':')
        .map_or(authority, |(h, _)| h)
        .to_ascii_lowercase();
    let rest = &after[auth_end..];
    let path_end = rest.find(['?', '#']).unwrap_or(rest.len());
    let path = &rest[..path_end];
    Some((host, path))
}

fn is_google_meet_code_path(path: &str) -> bool {
    let Some(code) = path.strip_prefix('/') else {
        return false;
    };
    let code = code.strip_suffix('/').unwrap_or(code);
    let bytes = code.as_bytes();
    bytes.len() == 12
        && bytes[3] == b'-'
        && bytes[8] == b'-'
        && bytes[0..3].iter().all(u8::is_ascii_alphabetic)
        && bytes[4..8].iter().all(u8::is_ascii_alphabetic)
        && bytes[9..12].iter().all(u8::is_ascii_alphabetic)
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}
