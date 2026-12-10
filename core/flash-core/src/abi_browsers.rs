//! Browser tabs ABI constants and state enum shared with the C bridge. All values are
//! append-only.

/// Maximum number of open tab records accepted in one `flash_browser_tabs_set` feed.
pub const MAX_TABS: usize = 2_000;
/// Maximum number of per-browser state records accepted in one `flash_browser_tabs_set` feed.
pub const MAX_BROWSER_STATES: usize = 32;
/// Maximum UTF-8 byte length of a browser bundle identifier in a tab or state record.
pub const MAX_TAB_APP_BYTES: usize = 255;
/// Maximum UTF-8 byte length of a window or tab reference in a tab record.
pub const MAX_TAB_REF_BYTES: usize = 64;

/// `FlashBrowserTab.flags` bit: the selected tab of its window.
pub const BROWSER_TAB_FLAG_ACTIVE: u32 = 1;
/// `FlashBrowserTab.flags` bit: in the browser's frontmost window.
pub const BROWSER_TAB_FLAG_FRONT_WINDOW: u32 = 2;
/// Bitmask of all defined `BROWSER_TAB_FLAG_*` bits.
pub const BROWSER_TAB_FLAGS_MASK: u32 = BROWSER_TAB_FLAG_ACTIVE | BROWSER_TAB_FLAG_FRONT_WINDOW;

/// `FlashBrowserState.flags` bit: the browser exposes a reload command.
pub const BROWSER_FLAG_CAN_RELOAD: u32 = 1;
/// Bitmask of all defined `BROWSER_FLAG_*` bits.
pub const BROWSER_FLAGS_MASK: u32 = BROWSER_FLAG_CAN_RELOAD;

/// Consent or read status of one running browser in `Scope::BrowserTabs`. 0 is never valid;
/// append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrowserTabsState {
    /// Tabs were read and listed (no tail row is emitted).
    Listed = 1,
    /// Tabs are still being read (emits the reading placeholder).
    Reading = 2,
    /// Automation consent has not yet been requested (emits an Allow row).
    NotAsked = 3,
    /// Automation consent was denied (emits a denied status row opening App Actions).
    Denied = 4,
    /// macOS did not answer the consent check in time.
    NoAnswer = 5,
    /// The browser failed or timed out while answering tab reads.
    Failed = 6,
}

impl BrowserTabsState {
    /// The browser tabs state with this ABI number, if valid.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<BrowserTabsState> {
        match value {
            1 => Some(BrowserTabsState::Listed),
            2 => Some(BrowserTabsState::Reading),
            3 => Some(BrowserTabsState::NotAsked),
            4 => Some(BrowserTabsState::Denied),
            5 => Some(BrowserTabsState::NoAnswer),
            6 => Some(BrowserTabsState::Failed),
            _ => None,
        }
    }
}
