//! Store, browser, media, and screenshot command constants extracted from `table.rs`
//! to keep `table.rs` well under the 1,000-line file guard.

use super::table::{RUN_COMMAND, grouped};
use super::{Command, CommandAction, CommandGroup};

pub(super) const STORE_CHECK: Command = grouped(
    "store.check",
    "Check for Plugin Updates",
    &["plugin updates", "store updates"],
    CommandAction::StoreTask("check"),
    RUN_COMMAND,
    CommandGroup::StoreCheck,
);
pub(super) const STORE_PUBLISH: Command = grouped(
    "store.publish",
    "Publish Plugin",
    &["publish", "submit plugin"],
    CommandAction::PublishPlugin,
    RUN_COMMAND,
    CommandGroup::StorePublish,
);
pub(super) const PUBLIC_IP_ADDRESS: Command = grouped(
    "network.public_ip",
    "Public IP Address",
    &[
        "My IP",
        "Public IP",
        "External IP",
        "What Is My IP",
        "My IP Address",
    ],
    CommandAction::SetQuery("my ip"),
    "Show Public IP Address",
    CommandGroup::Rates,
);
pub(super) const PLUGINS_CREATE: Command = grouped(
    "plugins.create",
    "Create Plugin",
    &["New Plugin", "Plugin Template"],
    CommandAction::ShowList("plugin-templates"),
    RUN_COMMAND,
    CommandGroup::CreatePlugin,
);
pub(super) const SEARCH_BROWSER_HISTORY: Command = grouped(
    "browsers.history",
    "Search Browser History",
    &["History", "Browsing History", "Visited Pages"],
    CommandAction::ShowList("browser-history"),
    "Search History",
    CommandGroup::Browsers,
);
pub(super) const SEARCH_BOOKMARKS: Command = grouped(
    "browsers.bookmarks",
    "Search Bookmarks",
    &["Bookmarks", "Favorites"],
    CommandAction::ShowList("bookmarks"),
    "Search Bookmarks",
    CommandGroup::Browsers,
);
pub(super) const SEARCH_BROWSER_TABS: Command = grouped(
    "browsers.tabs",
    "Search Tabs",
    &["Tabs", "Browser Tabs", "Switch Tab", "Find Tab"],
    CommandAction::ShowList("browser-tabs"),
    "Search Tabs",
    CommandGroup::BrowserTabs,
);
pub(super) const NOW_PLAYING: Command = grouped(
    "media.now_playing",
    "Now Playing",
    &[
        "mc",
        "Media Controller",
        "Media",
        "Music",
        "Spotify",
        "Current Track",
        "Current Song",
        "Song",
        "Track",
    ],
    CommandAction::ShowList("now_playing"),
    "Show Now Playing",
    CommandGroup::NowPlaying,
);
pub(super) const WEB_HISTORY: Command = grouped(
    "web.history",
    "Search Web History",
    &["Web History"],
    CommandAction::ShowList("web-history"),
    "Open Web History",
    CommandGroup::WebHistory,
);
pub(super) const SEARCH_SCREENSHOTS: Command = grouped(
    "screenshots.search",
    "Search Screenshots",
    &["Screenshots", "Screen Shots", "Find Screenshot"],
    CommandAction::ShowList("screenshots"),
    "Search Screenshots",
    CommandGroup::Screenshots,
);
pub(super) const PASTE_LATEST_SCREENSHOT: Command = grouped(
    "screenshots.paste_latest",
    "Paste Latest Screenshot",
    &["Latest Screenshot", "Last Screenshot"],
    CommandAction::LatestScreenshot("paste"),
    "Paste Latest Screenshot",
    CommandGroup::Screenshots,
);
pub(super) const COPY_LATEST_SCREENSHOT: Command = grouped(
    "screenshots.copy_latest",
    "Copy Latest Screenshot",
    &["Last Screenshot"],
    CommandAction::LatestScreenshot("copy"),
    "Copy Latest Screenshot",
    CommandGroup::Screenshots,
);
