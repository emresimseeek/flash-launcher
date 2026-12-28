//! Event-driven MPRIS2 client over `gio::DBusConnection` (session bus or private test bus).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use flash_core::Core;
use flash_core::abi::{NOW_PLAYING_TOKEN_MAX_BYTES, TRACK_FLAG_PLAYING};
use flash_core::plugins::now_playing::NowPlayingRecord;
use gtk4::gio::{self, prelude::*};
use gtk4::glib;

const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";
const MPRIS_PROXY_NAME: &str = "org.mpris.MediaPlayer2.playerctld";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_ROOT_IFACE: &str = "org.mpris.MediaPlayer2";
const MPRIS_PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const DBUS_TIMEOUT_MS: i32 = 1500;
const MAX_PLAYERS: usize = 16;

/// Transport action sent to an MPRIS2 player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
    SeekToUs(i64),
    Raise,
}

/// Snapshot of one active MPRIS2 player.
#[derive(Debug, Clone, PartialEq)]
pub struct MprisTrack {
    pub token: String,
    pub bus_name: String,
    pub track_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app_name: String,
    pub icon_key: String,
    pub art_url: Option<String>,
    pub playing: bool,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub can_seek: bool,
    pub can_raise: bool,
    pub duration_us: Option<i64>,
    pub position_us: Option<i64>,
}

impl MprisTrack {
    pub fn to_core_record(&self) -> NowPlayingRecord {
        NowPlayingRecord {
            token: self.token.clone(),
            title: truncate_utf8(&self.title, 512),
            artist: truncate_utf8(&self.artist, 512),
            album: truncate_utf8(&self.album, 512),
            app_name: if self.app_name.is_empty() {
                "Media Player".to_owned()
            } else {
                truncate_utf8(&self.app_name, 128)
            },
            icon_key: truncate_utf8(&self.icon_key, 128),
            flags: if self.playing { TRACK_FLAG_PLAYING } else { 0 },
        }
    }

    pub fn subtitle(&self) -> String {
        match (self.artist.is_empty(), self.album.is_empty()) {
            (true, true) => String::new(),
            (false, true) => self.artist.clone(),
            (true, false) => self.album.clone(),
            (false, false) => format!("{} \u{00B7} {}", self.artist, self.album),
        }
    }
}

/// Converts an MPRIS bus name into a valid `NowPlayingRecord.token` (`1..=32` `[a-z0-9.]`).
pub fn sanitize_token(bus_name: &str) -> String {
    let raw = bus_name.strip_prefix(MPRIS_PREFIX).unwrap_or(bus_name);
    let mut out = String::with_capacity(raw.len().min(NOW_PLAYING_TOKEN_MAX_BYTES));
    for ch in raw.chars() {
        if out.len() >= NOW_PLAYING_TOKEN_MAX_BYTES {
            break;
        }
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() || lower == '.' {
            out.push(lower);
        } else if !out.ends_with('.') && !out.is_empty() {
            out.push('.');
        }
    }
    let trimmed = out.trim_matches('.').to_owned();
    if trimmed.is_empty() {
        "player".to_owned()
    } else {
        trimmed
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

type TracksCb = Arc<dyn Fn(Vec<MprisTrack>) + Send + Sync>;

struct Inner {
    conn: Option<gio::DBusConnection>,
    owner_sub: Option<gio::SignalSubscription>,
    props_sub: Option<gio::SignalSubscription>,
    tracks: Vec<MprisTrack>,
    active: bool,
    on_change: Option<TracksCb>,
}

/// Manages event-driven MPRIS2 discovery, state tracking, and transport dispatch.
#[derive(Clone)]
pub struct MprisService {
    core: Option<Arc<Core>>,
    inner: Arc<Mutex<Inner>>,
}

impl MprisService {
    pub fn new(core: Arc<Core>) -> Self {
        Self {
            core: Some(core),
            inner: Arc::new(Mutex::new(Inner {
                conn: None,
                owner_sub: None,
                props_sub: None,
                tracks: Vec::new(),
                active: false,
                on_change: None,
            })),
        }
    }

    /// Creates a service bound to an explicit D-Bus connection (e.g. private test bus).
    #[cfg(test)]
    #[allow(dead_code)]
    pub fn with_connection(conn: gio::DBusConnection) -> Self {
        Self {
            core: None,
            inner: Arc::new(Mutex::new(Inner {
                conn: Some(conn),
                owner_sub: None,
                props_sub: None,
                tracks: Vec::new(),
                active: false,
                on_change: None,
            })),
        }
    }

    pub fn set_on_change(&self, cb: impl Fn(Vec<MprisTrack>) + Send + Sync + 'static) {
        if let Ok(mut st) = self.inner.lock() {
            st.on_change = Some(Arc::new(cb));
        }
    }

    pub fn tracks(&self) -> Vec<MprisTrack> {
        self.inner
            .lock()
            .map(|st| st.tracks.clone())
            .unwrap_or_default()
    }

    pub fn start(&self) {
        let should_subscribe = {
            let Ok(mut st) = self.inner.lock() else {
                return;
            };
            if st.active {
                return;
            }
            st.active = true;
            if st.conn.is_none() {
                st.conn = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok();
            }
            st.conn.is_some()
        };
        if !should_subscribe {
            return;
        }
        self.subscribe_signals();
        self.refresh_async();
    }

    pub fn stop(&self) {
        if let Ok(mut st) = self.inner.lock() {
            st.active = false;
            drop(st.owner_sub.take());
            drop(st.props_sub.take());
            st.tracks.clear();
        }
        if let Some(ref core) = self.core {
            let _ = core.set_now_playing(Vec::new());
        }
    }

    pub fn shutdown(&self) {
        self.stop();
        if let Ok(mut st) = self.inner.lock() {
            st.conn = None;
            st.on_change = None;
        }
    }

    pub fn refresh_async(&self) {
        let me = self.clone();
        crate::panel::spawn_worker("flash-mpris-read", move || {
            me.refresh_sync();
        });
    }

    pub fn refresh_sync(&self) -> Vec<MprisTrack> {
        let Some(conn) = self.connection() else {
            return Vec::new();
        };
        let names = list_mpris_players(&conn);
        let mut tracks = Vec::with_capacity(names.len().min(MAX_PLAYERS));
        let mut used_tokens: HashMap<String, usize> = HashMap::new();

        for bus_name in names.into_iter().take(MAX_PLAYERS) {
            let Some(mut track) = read_player(&conn, &bus_name) else {
                continue;
            };
            let base = sanitize_token(&bus_name);
            let count = used_tokens.entry(base.clone()).or_insert(0);
            track.token = if *count == 0 {
                base
            } else {
                let suffix = format!(".{}", *count);
                let keep = NOW_PLAYING_TOKEN_MAX_BYTES.saturating_sub(suffix.len());
                format!("{}{}", &base[..base.len().min(keep)], suffix)
            };
            *count += 1;
            tracks.push(track);
        }

        // Playing tracks first, then by app name.
        tracks.sort_by(|a, b| {
            b.playing
                .cmp(&a.playing)
                .then_with(|| a.app_name.cmp(&b.app_name))
        });

        let (cb, is_active) = {
            let Ok(mut st) = self.inner.lock() else {
                return tracks;
            };
            st.tracks = tracks.clone();
            (st.on_change.clone(), st.active)
        };

        if is_active {
            if let Some(ref core) = self.core {
                let recs: Vec<NowPlayingRecord> =
                    tracks.iter().map(MprisTrack::to_core_record).collect();
                if let Err(err) = core.set_now_playing(recs) {
                    crate::panel::report_core_error("set_now_playing", &err);
                }
            }
            if let Some(cb) = cb {
                let copy = tracks.clone();
                glib::MainContext::default().invoke(move || cb(copy));
            }
        }
        tracks
    }

    pub fn send_action(&self, token: Option<&str>, action: MediaAction) -> Result<(), String> {
        let conn = self
            .connection()
            .ok_or_else(|| "Session D-Bus is unavailable.".to_owned())?;
        let target = {
            let current = self.tracks();
            let chosen = if let Some(tok) = token {
                current.iter().find(|t| t.token == tok)
            } else {
                current
                    .iter()
                    .find(|t| t.playing)
                    .or_else(|| current.first())
            };
            match chosen {
                Some(t) => Some((t.bus_name.clone(), t.track_id.clone(), t.position_us)),
                None => {
                    let names = list_mpris_players(&conn);
                    names.into_iter().next().map(|b| (b, None, None))
                }
            }
        };
        let Some((bus_name, track_id, pos_us)) = target else {
            return Err("No active media player found.".to_owned());
        };
        call_player_action(&conn, &bus_name, track_id.as_deref(), pos_us, action)?;
        Ok(())
    }

    fn connection(&self) -> Option<gio::DBusConnection> {
        if let Ok(mut st) = self.inner.lock() {
            if st.conn.is_none() {
                st.conn = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok();
            }
            st.conn.clone()
        } else {
            None
        }
    }

    fn subscribe_signals(&self) {
        let Some(conn) = self.connection() else {
            return;
        };
        let me_owner = self.clone();
        let owner_sub = conn.subscribe_to_signal(
            Some("org.freedesktop.DBus"),
            Some("org.freedesktop.DBus"),
            Some("NameOwnerChanged"),
            Some("/org/freedesktop/DBus"),
            None,
            gio::DBusSignalFlags::NONE,
            move |sig| {
                let name = sig
                    .parameters
                    .child_value(0)
                    .get::<String>()
                    .unwrap_or_default();
                if name.starts_with(MPRIS_PREFIX) {
                    me_owner.refresh_async();
                }
            },
        );
        let me_props = self.clone();
        let props_sub = conn.subscribe_to_signal(
            None,
            Some("org.freedesktop.DBus.Properties"),
            Some("PropertiesChanged"),
            Some(MPRIS_PATH),
            Some(MPRIS_PLAYER_IFACE),
            gio::DBusSignalFlags::NONE,
            move |_| {
                me_props.refresh_async();
            },
        );
        if let Ok(mut st) = self.inner.lock() {
            st.owner_sub = Some(owner_sub);
            st.props_sub = Some(props_sub);
        }
    }
}

fn list_mpris_players(conn: &gio::DBusConnection) -> Vec<String> {
    let Ok(reply) = conn.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "ListNames",
        None,
        Some(glib::VariantTy::new("(as)").expect("valid signature")),
        gio::DBusCallFlags::NONE,
        DBUS_TIMEOUT_MS,
        gio::Cancellable::NONE,
    ) else {
        return Vec::new();
    };
    let names: Vec<String> = reply.child_value(0).get().unwrap_or_default();
    let mut players: Vec<String> = names
        .into_iter()
        .filter(|n| n.starts_with(MPRIS_PREFIX))
        .collect();
    // Skip playerctld proxy when real player bus names are present.
    if players.iter().any(|n| n != MPRIS_PROXY_NAME) {
        players.retain(|n| n != MPRIS_PROXY_NAME);
    }
    players.sort();
    players
}

fn get_all_props(conn: &gio::DBusConnection, bus_name: &str, iface: &str) -> Option<glib::Variant> {
    let reply = conn
        .call_sync(
            Some(bus_name),
            MPRIS_PATH,
            "org.freedesktop.DBus.Properties",
            "GetAll",
            Some(&(iface,).to_variant()),
            Some(glib::VariantTy::new("(a{sv})").expect("valid signature")),
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .ok()?;
    Some(reply.child_value(0))
}

fn get_single_prop(
    conn: &gio::DBusConnection,
    bus_name: &str,
    iface: &str,
    prop: &str,
) -> Option<glib::Variant> {
    let reply = conn
        .call_sync(
            Some(bus_name),
            MPRIS_PATH,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&(iface, prop).to_variant()),
            Some(glib::VariantTy::new("(v)").expect("valid signature")),
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .ok()?;
    reply.child_value(0).get::<glib::Variant>()
}

fn dict_lookup(dict: &glib::Variant, key: &str) -> Option<glib::Variant> {
    for i in 0..dict.n_children() {
        let kv = dict.child_value(i);
        if kv.child_value(0).get::<String>().as_deref() == Some(key) {
            let v = kv.child_value(1);
            return if v.type_() == glib::VariantTy::VARIANT {
                v.get::<glib::Variant>()
            } else {
                Some(v)
            };
        }
    }
    None
}

fn read_player(conn: &gio::DBusConnection, bus_name: &str) -> Option<MprisTrack> {
    let player_props = get_all_props(conn, bus_name, MPRIS_PLAYER_IFACE)?;
    let root_props = get_all_props(conn, bus_name, MPRIS_ROOT_IFACE);

    let status = dict_lookup(&player_props, "PlaybackStatus")
        .and_then(|v| v.get::<String>())
        .unwrap_or_default();
    if status == "Stopped" {
        return None;
    }
    let playing = status == "Playing";

    let (mut title, mut artist, mut album, mut art_url, mut duration_us, mut track_id) = (
        String::new(),
        String::new(),
        String::new(),
        None,
        None,
        None,
    );
    if let Some(meta) = dict_lookup(&player_props, "Metadata") {
        if let Some(t) = dict_lookup(&meta, "xesam:title").and_then(|v| v.get::<String>()) {
            title = t;
        }
        if let Some(artists) = dict_lookup(&meta, "xesam:artist") {
            if let Some(list) = artists.get::<Vec<String>>() {
                artist = list
                    .into_iter()
                    .filter(|s| !s.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
            } else if let Some(single) = artists.get::<String>() {
                artist = single;
            }
        }
        if let Some(a) = dict_lookup(&meta, "xesam:album").and_then(|v| v.get::<String>()) {
            album = a;
        }
        if let Some(u) = dict_lookup(&meta, "mpris:artUrl").and_then(|v| v.get::<String>()) {
            let trimmed = u.trim();
            if !trimmed.is_empty() {
                art_url = Some(trimmed.to_owned());
            }
        }
        if let Some(len) = dict_lookup(&meta, "mpris:length") {
            duration_us = len
                .get::<i64>()
                .or_else(|| len.get::<u64>().map(|u| u as i64));
        }
        if let Some(tid) = dict_lookup(&meta, "mpris:trackid") {
            track_id = tid
                .get::<glib::variant::ObjectPath>()
                .map(|p| p.to_string())
                .or_else(|| tid.get::<String>());
        }
    }

    // Position is often omitted from GetAll or stale; fetch directly per MPRIS2 spec.
    let position_us = get_single_prop(conn, bus_name, MPRIS_PLAYER_IFACE, "Position")
        .or_else(|| dict_lookup(&player_props, "Position"))
        .and_then(|v| v.get::<i64>());

    let can_go_next = dict_lookup(&player_props, "CanGoNext")
        .and_then(|v| v.get::<bool>())
        .unwrap_or(true);
    let can_go_previous = dict_lookup(&player_props, "CanGoPrevious")
        .and_then(|v| v.get::<bool>())
        .unwrap_or(true);
    let can_seek = dict_lookup(&player_props, "CanSeek")
        .and_then(|v| v.get::<bool>())
        .unwrap_or(false);

    let fallback_name = bus_name
        .strip_prefix(MPRIS_PREFIX)
        .unwrap_or(bus_name)
        .split('.')
        .next()
        .unwrap_or("Player")
        .to_owned();
    let app_name = root_props
        .as_ref()
        .and_then(|d| dict_lookup(d, "Identity"))
        .and_then(|v| v.get::<String>())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_name);
    let icon_key = root_props
        .as_ref()
        .and_then(|d| dict_lookup(d, "DesktopEntry"))
        .and_then(|v| v.get::<String>())
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!("xdg:{s}"))
        .unwrap_or_default();
    let can_raise = root_props
        .as_ref()
        .and_then(|d| dict_lookup(d, "CanRaise"))
        .and_then(|v| v.get::<bool>())
        .unwrap_or(false);

    Some(MprisTrack {
        token: sanitize_token(bus_name),
        bus_name: bus_name.to_owned(),
        track_id,
        title,
        artist,
        album,
        app_name,
        icon_key,
        art_url,
        playing,
        can_go_next,
        can_go_previous,
        can_seek,
        can_raise,
        duration_us: duration_us.filter(|&d| d > 0),
        position_us: position_us.filter(|&p| p >= 0),
    })
}

fn call_player_action(
    conn: &gio::DBusConnection,
    bus_name: &str,
    track_id: Option<&str>,
    current_pos_us: Option<i64>,
    action: MediaAction,
) -> Result<(), String> {
    let (iface, method, params): (&str, &str, Option<glib::Variant>) = match action {
        MediaAction::PlayPause => (MPRIS_PLAYER_IFACE, "PlayPause", None),
        MediaAction::Next => (MPRIS_PLAYER_IFACE, "Next", None),
        MediaAction::Previous => (MPRIS_PLAYER_IFACE, "Previous", None),
        MediaAction::Raise => (MPRIS_ROOT_IFACE, "Raise", None),
        MediaAction::SeekToUs(target_us) => {
            if let Some(tid) = track_id
                && let Ok(op) = glib::variant::ObjectPath::try_from(tid)
            {
                (
                    MPRIS_PLAYER_IFACE,
                    "SetPosition",
                    Some((op, target_us.max(0)).to_variant()),
                )
            } else {
                let offset = target_us.saturating_sub(current_pos_us.unwrap_or(0));
                (MPRIS_PLAYER_IFACE, "Seek", Some((offset,).to_variant()))
            }
        }
    };
    conn.call_sync(
        Some(bus_name),
        MPRIS_PATH,
        iface,
        method,
        params.as_ref(),
        None,
        gio::DBusCallFlags::NONE,
        DBUS_TIMEOUT_MS,
        gio::Cancellable::NONE,
    )
    .map_err(|e| format!("Media action failed: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_mpris_bus_names_to_valid_core_tokens() {
        assert_eq!(sanitize_token("org.mpris.MediaPlayer2.spotify"), "spotify");
        assert_eq!(
            sanitize_token("org.mpris.MediaPlayer2.vlc.instance_42"),
            "vlc.instance.42"
        );
        let long = format!("org.mpris.MediaPlayer2.{}", "a".repeat(60));
        assert!(sanitize_token(&long).len() <= NOW_PLAYING_TOKEN_MAX_BYTES);
    }
}
