//! Currently playing or paused tracks across supported music apps, held in RAM only while the Now
//! Playing scope is open. The app feeds a snapshot at scope entry and clears it when the scope
//! closes or the panel hides.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{
    MAX_APP_STRING_BYTES, NOW_PLAYING_MAX_TRACKS, NOW_PLAYING_TOKEN_MAX_BYTES, Pick, PluginId,
    RecordKind, Scope, TRACK_FLAG_CAN_FAVORITE, TRACK_FLAG_FAVORITED, TRACK_FLAG_PLAYING,
    TRACK_FLAGS_MASK,
};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, RowAction, RowActionKind, RowPlace, Shortcut, shortcuts_of_actions,
};

const PAUSE_TRACK: RowAction = RowAction::activate(Pick::Primary, ENTER, "Pause", "Pause");
const PLAY_TRACK: RowAction = RowAction::activate(Pick::Primary, ENTER, "Play", "Play");
const NEXT_TRACK: RowAction = RowAction::other(RowActionKind::NextTrack, None, "Next Track");
const PREVIOUS_TRACK: RowAction =
    RowAction::other(RowActionKind::PreviousTrack, None, "Previous Track");
const FAVORITE_TRACK: RowAction = RowAction::other(RowActionKind::FavoriteTrack, None, "Favorite");
const REMOVE_FROM_FAVORITES: RowAction =
    RowAction::other(RowActionKind::FavoriteTrack, None, "Remove from Favorites");

const ALL_TRACK_ACTIONS: [RowAction; 6] = [
    PAUSE_TRACK,
    PLAY_TRACK,
    NEXT_TRACK,
    PREVIOUS_TRACK,
    FAVORITE_TRACK,
    REMOVE_FROM_FAVORITES,
];

/// One playing or paused track fed by the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlayingRecord {
    /// App-owned player handle: 1..=32 ASCII bytes of `[a-z0-9.]`, unique within a feed.
    pub token: String,
    /// Track title; empty displays as `"Unknown Track"`.
    pub title: String,
    /// Artist name; may be empty.
    pub artist: String,
    /// Album name; may be empty.
    pub album: String,
    /// Player display name (e.g. `"Music"`, `"Spotify"`); non-empty.
    pub app_name: String,
    /// Player icon key (bundle identifier on macOS, AUMID on Windows); may be empty.
    pub icon_key: String,
    /// Bitmask of `TRACK_FLAG_*` bits.
    pub flags: u32,
}

impl NowPlayingRecord {
    fn is_playing(&self) -> bool {
        self.flags & TRACK_FLAG_PLAYING != 0
    }

    fn can_favorite(&self) -> bool {
        self.flags & TRACK_FLAG_CAN_FAVORITE != 0
    }

    fn is_favorited(&self) -> bool {
        self.flags & TRACK_FLAG_FAVORITED != 0
    }
}

/// Formats `"<artist> · <album>"`, omitting either side when empty.
#[must_use]
pub fn format_subtitle(artist: &str, album: &str) -> String {
    match (artist.is_empty(), album.is_empty()) {
        (true, true) => String::new(),
        (false, true) => artist.to_owned(),
        (true, false) => album.to_owned(),
        (false, false) => format!("{artist} \u{00b7} {album}"),
    }
}

fn is_valid_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= NOW_PLAYING_TOKEN_MAX_BYTES
        && token
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.')
}

fn validate_optional_text(text: &str, what: &'static str) -> Result<(), Error> {
    if text.len() > MAX_APP_STRING_BYTES || text.as_bytes().contains(&0) {
        return Err(Error::InvalidArgument { what });
    }
    Ok(())
}

fn validate_tracks(records: &[NowPlayingRecord]) -> Result<(), Error> {
    if records.len() > NOW_PLAYING_MAX_TRACKS {
        return Err(Error::InvalidArgument {
            what: "now_playing_count",
        });
    }
    let mut seen = HashSet::with_capacity(records.len());
    for record in records {
        if !is_valid_token(&record.token) || !seen.insert(record.token.as_str()) {
            return Err(Error::InvalidArgument {
                what: "now_playing_token",
            });
        }
        validate_optional_text(&record.title, "now_playing_title")?;
        validate_optional_text(&record.artist, "now_playing_artist")?;
        validate_optional_text(&record.album, "now_playing_album")?;
        if record.app_name.is_empty()
            || record.app_name.len() > MAX_APP_STRING_BYTES
            || record.app_name.as_bytes().contains(&0)
        {
            return Err(Error::InvalidArgument {
                what: "now_playing_app_name",
            });
        }
        validate_optional_text(&record.icon_key, "now_playing_icon_key")?;
        if record.flags & !TRACK_FLAGS_MASK != 0 {
            return Err(Error::InvalidArgument {
                what: "now_playing_flags",
            });
        }
    }
    Ok(())
}

struct TrackEntry {
    token: String,
    display_title: String,
    artist: String,
    album: String,
    subtitle: String,
    app_name: String,
    icon_key: String,
    playing: bool,
    can_favorite: bool,
    favorited: bool,
}

struct NowPlayingView {
    entries: Vec<TrackEntry>,
    keys: KeySet,
}

impl Default for NowPlayingView {
    fn default() -> Self {
        NowPlayingView {
            entries: Vec::new(),
            keys: KeySet::builder().build(),
        }
    }
}

impl NowPlayingView {
    fn build(records: Vec<NowPlayingRecord>) -> Self {
        let mut entries = Vec::with_capacity(records.len());
        let mut builder = KeySet::builder();
        for record in records {
            let playing = record.is_playing();
            let can_favorite = record.can_favorite();
            let favorited = record.is_favorited();
            let display_title = if record.title.is_empty() {
                "Unknown Track".to_owned()
            } else {
                record.title
            };
            let subtitle = format_subtitle(&record.artist, &record.album);
            let mut alts: Vec<&str> = Vec::with_capacity(2);
            if !record.artist.is_empty() {
                alts.push(&record.artist);
            }
            if !record.album.is_empty() {
                alts.push(&record.album);
            }
            builder.push_item(&display_title, &alts);
            entries.push(TrackEntry {
                token: record.token,
                display_title,
                artist: record.artist,
                album: record.album,
                subtitle,
                app_name: record.app_name,
                icon_key: record.icon_key,
                playing,
                can_favorite,
                favorited,
            });
        }
        NowPlayingView {
            entries,
            keys: builder.build(),
        }
    }
}

/// Built-in plugin serving [`Scope::NowPlaying`] from the RAM-only snapshot fed by the app.
pub struct NowPlayingPlugin {
    view: ArcSwap<NowPlayingView>,
    /// RAM-only cached primary track retained across Now Playing scope exit so the opt-in
    /// `now_playing` widget stays populated while music plays. Never written to disk or logs.
    cached_primary: ArcSwap<Option<NowPlayingRecord>>,
    write_lock: Mutex<()>,
    enabled: bool,
}

impl NowPlayingPlugin {
    /// Creates an empty now-playing plugin.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        NowPlayingPlugin {
            view: ArcSwap::from_pointee(NowPlayingView::default()),
            cached_primary: ArcSwap::from_pointee(None),
            write_lock: Mutex::new(()),
            enabled,
        }
    }

    /// Replaces or clears the held tracks for [`Scope::NowPlaying`]. Returns `true` when the
    /// scope snapshot changed (so the caller should post `ResultsStale`). Invalid records return
    /// an error and leave the held tracks intact.
    ///
    /// Clearing the scope with an empty list clears [`Scope::NowPlaying`] search rows while
    /// preserving the RAM-only widget primary track cache so closing the Now Playing scope does
    /// not wipe the `now_playing` widget while playback continues.
    ///
    /// # Errors
    /// Returns [`Error::InvalidArgument`] when any record fails validation.
    pub fn set_tracks(&self, records: Vec<NowPlayingRecord>) -> Result<bool, Error> {
        validate_tracks(&records)?;
        let _guard = crate::sync::lock(&self.write_lock);
        if records.is_empty() && self.view.load().entries.is_empty() {
            return Ok(false);
        }
        if !records.is_empty() {
            let primary = records
                .iter()
                .find(|r| r.is_playing())
                .or_else(|| records.first())
                .cloned();
            self.cached_primary.store(Arc::new(primary));
        }
        self.view.store(Arc::new(NowPlayingView::build(records)));
        Ok(true)
    }

    /// Explicitly clears the RAM-only cached primary track used by the `now_playing` widget.
    pub fn clear_cached_primary(&self) {
        let _guard = crate::sync::lock(&self.write_lock);
        self.cached_primary.store(Arc::new(None));
    }

    /// Returns the primary currently playing track (or first paused track) for the opt-in widget
    /// strip, falling back to the RAM-only cached primary track when the Now Playing scope has
    /// closed.
    #[must_use]
    pub(crate) fn primary_track(&self) -> Option<NowPlayingRecord> {
        let view = self.view.load();
        if let Some(entry) = view
            .entries
            .iter()
            .find(|e| e.playing)
            .or_else(|| view.entries.first())
        {
            let mut flags = 0_u32;
            if entry.playing {
                flags |= TRACK_FLAG_PLAYING;
            }
            if entry.can_favorite {
                flags |= TRACK_FLAG_CAN_FAVORITE;
            }
            if entry.favorited {
                flags |= TRACK_FLAG_FAVORITED;
            }
            return Some(NowPlayingRecord {
                token: entry.token.clone(),
                title: entry.display_title.clone(),
                artist: entry.artist.clone(),
                album: entry.album.clone(),
                app_name: entry.app_name.clone(),
                icon_key: entry.icon_key.clone(),
                flags,
            });
        }
        (**self.cached_primary.load()).clone()
    }
}

impl Plugin for NowPlayingPlugin {
    fn id(&self) -> u16 {
        PluginId::NOW_PLAYING
    }

    fn name(&self) -> &'static str {
        "now_playing"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::NowPlaying
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        scope == Scope::NowPlaying
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let view = self.view.load();
        let Some(entry) = view.entries.iter().find(|e| e.token == stable_id) else {
            return Err(Error::NotFound {
                what: "now_playing",
            });
        };
        match pick {
            Pick::Primary => Ok(Action::TogglePlayback(entry.token.clone())),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let view = self.view.load();
        let Some(entry) = view.entries.iter().find(|e| e.token == stable_id) else {
            return;
        };
        out.push(if entry.playing {
            PAUSE_TRACK
        } else {
            PLAY_TRACK
        });
        out.push(NEXT_TRACK);
        out.push(PREVIOUS_TRACK);
        if entry.can_favorite {
            out.push(if entry.favorited {
                REMOVE_FROM_FAVORITES
            } else {
                FAVORITE_TRACK
            });
        }
        out.push(RowAction {
            kind: RowActionKind::ShowTrackInApp,
            pick: Pick::Primary,
            shortcut: None,
            flags: 0,
            title: Cow::Owned(format!("Show in {}", entry.app_name)),
            footer: Cow::Borrowed(""),
            title_with_app: "",
            footer_with_app: "",
            extra: None,
        });
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        if self.enabled {
            shortcuts_of_actions(&ALL_TRACK_ACTIONS, out);
        }
    }
}

impl PluginView for NowPlayingView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.entries.is_empty() {
            return;
        }
        if q.folded.is_empty() {
            let cap = out.capacity();
            if cap == 0 || out.cancelled() {
                return;
            }
            for (slot, _entry) in (0_u32..).zip(&self.entries).take(cap) {
                if out.cancelled() {
                    return;
                }
                out.push(Hit {
                    plugin: PluginId::NOW_PLAYING,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Exact,
                    score: u16::MAX.saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys(&self.keys, PluginId::NOW_PLAYING, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::Track,
            title: &entry.display_title,
            subtitle: &entry.subtitle,
            icon_key: &entry.icon_key,
            accessory: if entry.playing { "Playing" } else { "Paused" },
            stable_id: &entry.token,
            title_is_key: true,
            arg: "",
        })
    }
}

#[cfg(test)]
mod tests {
    use flash_search::{Boosts, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    use super::{NowPlayingPlugin, NowPlayingRecord, format_subtitle};
    use crate::abi::{
        MAX_APP_STRING_BYTES, NOW_PLAYING_MAX_TRACKS, Pick, RecordKind, TRACK_FLAG_CAN_FAVORITE,
        TRACK_FLAG_FAVORITED, TRACK_FLAG_PLAYING,
    };
    use crate::action::Action;
    use crate::error::Error;
    use crate::plugin::{Plugin, RowInput, RowScratch};
    use crate::row_actions::{ActionsOut, RowActionKind, RowPlace};

    fn sample_music(flags: u32) -> NowPlayingRecord {
        NowPlayingRecord {
            token: "music".into(),
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            app_name: "Music".into(),
            icon_key: "com.apple.Music".into(),
            flags,
        }
    }

    fn sample_spotify(flags: u32) -> NowPlayingRecord {
        NowPlayingRecord {
            token: "spotify".into(),
            title: "Bohemian Rhapsody".into(),
            artist: "Queen".into(),
            album: "A Night at the Opera".into(),
            app_name: "Spotify".into(),
            icon_key: "com.spotify.client".into(),
            flags,
        }
    }

    fn run_search(plugin: &NowPlayingPlugin, raw: &str) -> Vec<(String, String, String, String)> {
        let view = plugin.view();
        let mut folded = FoldedQuery::new();
        folded.set(raw);
        let mut matcher = DefaultMatcher::default();
        matcher.prepare(&folded);
        let mut candidates = Vec::new();
        let boosts = Boosts::default();
        let mut q = Query {
            raw,
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: 64,
            boosts: &boosts,
        };
        let mut sink = Sink::new(32);
        view.search(&mut q, &mut sink);
        let hits = sink.finish();
        let input = RowInput {
            raw,
            folded: &folded,
            query_no: 1,
        };
        let mut scratch = RowScratch::default();
        hits.iter()
            .filter_map(|hit| {
                let row = view.row(hit, &input, &mut scratch)?;
                assert_eq!(row.kind, RecordKind::Track);
                Some((
                    row.stable_id.to_owned(),
                    row.title.to_owned(),
                    row.subtitle.to_owned(),
                    row.accessory.to_owned(),
                ))
            })
            .collect()
    }

    #[test]
    fn the_subtitle_skips_empty_parts() {
        assert_eq!(format_subtitle("M83", "Hurry Up"), "M83 \u{00b7} Hurry Up");
        assert_eq!(format_subtitle("M83", ""), "M83");
        assert_eq!(format_subtitle("", "Hurry Up"), "Hurry Up");
        assert_eq!(format_subtitle("", ""), "");
    }

    #[test]
    fn play_or_pause_follows_the_flag() {
        let plugin = NowPlayingPlugin::new(true);
        plugin
            .set_tracks(vec![
                sample_music(TRACK_FLAG_PLAYING | TRACK_FLAG_CAN_FAVORITE),
                sample_spotify(0),
            ])
            .unwrap();

        let rows = run_search(&plugin, "");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "music");
        assert_eq!(rows[0].3, "Playing");
        assert_eq!(rows[1].0, "spotify");
        assert_eq!(rows[1].3, "Paused");

        let mut playing_out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("music", RowPlace::Search, &mut playing_out);
        let playing_actions = playing_out.finish();
        assert_eq!(playing_actions[0].kind, RowActionKind::Activate);
        assert_eq!(playing_actions[0].title, "Pause");
        assert_eq!(playing_actions[0].footer, "Pause");

        let mut paused_out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("spotify", RowPlace::Search, &mut paused_out);
        let paused_actions = paused_out.finish();
        assert_eq!(paused_actions[0].kind, RowActionKind::Activate);
        assert_eq!(paused_actions[0].title, "Play");
        assert_eq!(paused_actions[0].footer, "Play");
    }

    #[test]
    fn favorite_or_remove_follows_the_flags() {
        let plugin = NowPlayingPlugin::new(true);
        plugin
            .set_tracks(vec![
                sample_music(TRACK_FLAG_PLAYING | TRACK_FLAG_CAN_FAVORITE),
                NowPlayingRecord {
                    token: "music.fav".into(),
                    ..sample_music(
                        TRACK_FLAG_PLAYING | TRACK_FLAG_CAN_FAVORITE | TRACK_FLAG_FAVORITED,
                    )
                },
                sample_spotify(TRACK_FLAG_PLAYING),
            ])
            .unwrap();

        let mut out_can = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("music", RowPlace::Search, &mut out_can);
        let fav = out_can
            .finish()
            .into_iter()
            .find(|a| a.kind == RowActionKind::FavoriteTrack)
            .unwrap();
        assert_eq!(fav.title, "Favorite");

        let mut out_fav = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("music.fav", RowPlace::Search, &mut out_fav);
        let remove = out_fav
            .finish()
            .into_iter()
            .find(|a| a.kind == RowActionKind::FavoriteTrack)
            .unwrap();
        assert_eq!(remove.title, "Remove from Favorites");

        let mut out_spotify = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("spotify", RowPlace::Search, &mut out_spotify);
        assert!(
            !out_spotify
                .finish()
                .iter()
                .any(|a| a.kind == RowActionKind::FavoriteTrack)
        );
    }

    #[test]
    fn show_names_the_app() {
        let plugin = NowPlayingPlugin::new(true);
        plugin
            .set_tracks(vec![sample_music(TRACK_FLAG_PLAYING), sample_spotify(0)])
            .unwrap();

        let mut music_out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("music", RowPlace::Search, &mut music_out);
        let show_music = music_out
            .finish()
            .into_iter()
            .find(|a| a.kind == RowActionKind::ShowTrackInApp)
            .unwrap();
        assert_eq!(show_music.title, "Show in Music");

        let mut spotify_out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("spotify", RowPlace::Search, &mut spotify_out);
        let show_spotify = spotify_out
            .finish()
            .into_iter()
            .find(|a| a.kind == RowActionKind::ShowTrackInApp)
            .unwrap();
        assert_eq!(show_spotify.title, "Show in Spotify");
    }

    #[test]
    fn toggle_playback_carries_the_token() {
        let plugin = NowPlayingPlugin::new(true);
        plugin
            .set_tracks(vec![sample_music(TRACK_FLAG_PLAYING)])
            .unwrap();
        assert_eq!(
            plugin.activate("music", "", Pick::Primary).unwrap(),
            Action::TogglePlayback("music".into())
        );
        assert!(matches!(
            plugin.activate("music", "", Pick::Alternate),
            Err(Error::InvalidArgument { what: "pick" })
        ));
        assert!(matches!(
            plugin.activate("missing", "", Pick::Primary),
            Err(Error::NotFound {
                what: "now_playing"
            })
        ));
    }

    #[test]
    fn empty_title_displays_unknown_track_and_filters_by_artist_and_album() {
        let plugin = NowPlayingPlugin::new(true);
        plugin
            .set_tracks(vec![NowPlayingRecord {
                title: String::new(),
                ..sample_music(TRACK_FLAG_PLAYING)
            }])
            .unwrap();
        let rows = run_search(&plugin, "");
        assert_eq!(rows[0].1, "Unknown Track");
        assert_eq!(run_search(&plugin, "M83").len(), 1);
        assert_eq!(run_search(&plugin, "Dreaming").len(), 1);
        assert_eq!(run_search(&plugin, "zzzzz").len(), 0);
    }

    #[test]
    fn the_track_feed_refuses_invalid_inputs() {
        let plugin = NowPlayingPlugin::new(true);
        plugin
            .set_tracks(vec![sample_music(TRACK_FLAG_PLAYING)])
            .unwrap();

        let too_many: Vec<NowPlayingRecord> = (0..=NOW_PLAYING_MAX_TRACKS)
            .map(|i| NowPlayingRecord {
                token: format!("p.{i}"),
                ..sample_music(0)
            })
            .collect();
        assert!(matches!(
            plugin.set_tracks(too_many),
            Err(Error::InvalidArgument {
                what: "now_playing_count"
            })
        ));

        for bad_token in ["", "Upper", "has space", "bad-dash", &"a".repeat(33)] {
            assert!(matches!(
                plugin.set_tracks(vec![NowPlayingRecord {
                    token: bad_token.into(),
                    ..sample_music(0)
                }]),
                Err(Error::InvalidArgument {
                    what: "now_playing_token"
                })
            ));
        }

        // Duplicate tokens rejected.
        assert!(matches!(
            plugin.set_tracks(vec![sample_music(0), sample_music(TRACK_FLAG_PLAYING)]),
            Err(Error::InvalidArgument {
                what: "now_playing_token"
            })
        ));

        // Empty app name rejected.
        assert!(matches!(
            plugin.set_tracks(vec![NowPlayingRecord {
                app_name: String::new(),
                ..sample_music(0)
            }]),
            Err(Error::InvalidArgument {
                what: "now_playing_app_name"
            })
        ));

        // Unknown flags rejected.
        assert!(matches!(
            plugin.set_tracks(vec![sample_music(1 << 8)]),
            Err(Error::InvalidArgument {
                what: "now_playing_flags"
            })
        ));

        // Overlong title rejected.
        assert!(matches!(
            plugin.set_tracks(vec![NowPlayingRecord {
                title: "x".repeat(MAX_APP_STRING_BYTES + 1),
                ..sample_music(0)
            }]),
            Err(Error::InvalidArgument {
                what: "now_playing_title"
            })
        ));

        // Original track remains intact after errors.
        assert_eq!(run_search(&plugin, "").len(), 1);
        assert!(plugin.set_tracks(Vec::new()).unwrap());
        assert!(!plugin.set_tracks(Vec::new()).unwrap());
    }

    #[test]
    fn primary_track_survives_scope_clear_and_preserves_artist_and_album() {
        let plugin = NowPlayingPlugin::new(true);
        plugin
            .set_tracks(vec![
                sample_spotify(0),
                sample_music(TRACK_FLAG_PLAYING | TRACK_FLAG_CAN_FAVORITE),
            ])
            .unwrap();

        let live = plugin.primary_track().unwrap();
        assert_eq!(live.token, "music");
        assert_eq!(live.title, "Midnight City");
        assert_eq!(live.artist, "M83");
        assert_eq!(live.album, "Hurry Up, We're Dreaming");

        // Closing the Now Playing scope clears search rows while keeping widget metadata alive.
        assert!(plugin.set_tracks(Vec::new()).unwrap());
        assert_eq!(run_search(&plugin, "").len(), 0);
        let cached = plugin.primary_track().unwrap();
        assert_eq!(cached.token, "music");
        assert_eq!(cached.title, "Midnight City");
        assert_eq!(cached.artist, "M83");
        assert_eq!(cached.album, "Hurry Up, We're Dreaming");

        // Explicit cache clear empties the widget fallback cleanly.
        plugin.clear_cached_primary();
        assert!(plugin.primary_track().is_none());
    }
}
