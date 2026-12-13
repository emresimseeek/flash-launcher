//! Web panel, quicklink open-target, browser tab, and media-playback ABI constants shared with
//! the C bridge. All values are append-only.

/// Longest URL a browser tab record may hold (64 KiB): real pages can run past 4 KiB while
/// unbounded `data:` URLs are not useful links to copy.
pub const TAB_URL_MAX_BYTES: usize = 65_536;
/// Bitmask for a tab record: the tab's browser has a reading list Flash can add to.
pub const TAB_FLAG_CAN_READING_LIST: u32 = 1;
/// All defined bits of a tab record's `flags`.
pub const TAB_FLAGS_MASK: u32 = TAB_FLAG_CAN_READING_LIST;

/// Maximum number of track records accepted in one `set_now_playing` feed (a handful of players
/// on macOS or one media session per app on Windows).
pub const NOW_PLAYING_MAX_TRACKS: usize = 16;
/// Maximum UTF-8 byte length of a player token (`[a-z0-9.]`): bounds app-owned player handles
/// without allocation at the FFI boundary.
pub const NOW_PLAYING_TOKEN_MAX_BYTES: usize = 32;
/// Bitmask for a track record: playing now; clear means paused.
pub const TRACK_FLAG_PLAYING: u32 = 1;
/// Bitmask for a track record: the player can mark the track as a favorite.
pub const TRACK_FLAG_CAN_FAVORITE: u32 = 2;
/// Bitmask for a track record: the track is currently marked as a favorite.
pub const TRACK_FLAG_FAVORITED: u32 = 4;
/// All defined bits of a track record's `flags`.
pub const TRACK_FLAGS_MASK: u32 =
    TRACK_FLAG_PLAYING | TRACK_FLAG_CAN_FAVORITE | TRACK_FLAG_FAVORITED;

/// `FlashWebState` bit: the panel's back-forward list has a previous page.
pub const WEB_STATE_CAN_GO_BACK: u32 = 1;
/// `FlashWebState` bit: the panel's back-forward list has a next page.
pub const WEB_STATE_CAN_GO_FORWARD: u32 = 2;
/// `FlashWebState` bit: the panel is currently loading a page.
pub const WEB_STATE_LOADING: u32 = 4;
/// Bitmask of all known `WEB_STATE_*` bits.
pub const WEB_STATE_MASK: u32 =
    WEB_STATE_CAN_GO_BACK | WEB_STATE_CAN_GO_FORWARD | WEB_STATE_LOADING;

/// `FlashWebVisit.flags` bit: update the title of the address without recording a new visit.
pub const WEB_VISIT_FLAG_TITLE_ONLY: u32 = 1;
/// Bitmask of all known `WEB_VISIT_FLAG_*` bits.
pub const WEB_VISIT_FLAGS_MASK: u32 = WEB_VISIT_FLAG_TITLE_ONLY;

/// `FlashQuicklinkInput.opens_in`: open in the default browser (or `open_with`).
pub const QUICKLINK_OPENS_IN_DEFAULT: u32 = 0;
/// `FlashQuicklinkInput.opens_in`: open inside Flash's web panel.
pub const QUICKLINK_OPENS_IN_FLASH: u32 = 1;
/// `FlashQuicklinkRecordV2.flags` bit: the quicklink opens in Flash's web panel by default.
pub const QUICKLINK_FLAG_OPENS_IN_FLASH: u32 = 2;
/// `FlashQuicklinkRecordV2.flags` / `FlashQuicklinkRenderRecordV2.flags` bit: prefer focusing an
/// existing matching browser tab before opening a new tab.
pub const QUICKLINK_FLAG_PREFER_EXISTING_TAB: u32 = 4;

/// App-supplied project source identifier for `projects_supply`. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSource {
    /// Xcode recent projects supplied by the macOS app.
    Xcode = 1,
}

impl ProjectSource {
    /// The source with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<ProjectSource> {
        match value {
            1 => Some(ProjectSource::Xcode),
            _ => None,
        }
    }
}

/// App-supplied bookmark source identifier for `bookmarks_supply`. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BookmarkSource {
    /// Safari bookmarks and Reading List supplied by the macOS app.
    Safari = 1,
}

impl BookmarkSource {
    /// The source with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<BookmarkSource> {
        match value {
            1 => Some(BookmarkSource::Safari),
            _ => None,
        }
    }
}
