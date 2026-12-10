//! Core entry points for the screenshots scope feed and latest-screenshot resolution.

use crate::action::Action;
use crate::error::Error;
use crate::plugins::screenshots::{ScreenshotInput, resolve_latest};

use super::Core;

impl Core {
    /// Replaces the RAM-only screenshots feed (`count == 0` empties without posting stale;
    /// non-empty feeds post `RESULTS_STALE`). Allowed inside the event callback.
    pub fn set_screenshots(&self, records: &[ScreenshotInput<'_>]) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        let plugin = self.screenshots.as_ref().ok_or(Error::NotFound {
            what: "screenshots",
        })?;
        plugin.set(records)
    }

    /// Picks the newest valid image in `records` (at most `MAX_LATEST_TRIES` inspected) and
    /// returns `PASTE_IMAGE` (`arg == "paste"`) or `COPY_IMAGE` (`arg == "copy"`). Does not store
    /// `records` or disturb the screenshots scope's view. Allowed inside the event callback.
    pub fn screenshots_latest(
        &self,
        records: &[ScreenshotInput<'_>],
        arg: &str,
    ) -> Result<Action, Error> {
        self.refuse_when_closing_lock_free()?;
        resolve_latest(records, arg)
    }
}
