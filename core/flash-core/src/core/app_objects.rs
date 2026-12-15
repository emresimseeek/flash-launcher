//! App-object snapshot setters on [`Core`].

use crate::error::Error;
use crate::plugins::now_playing::NowPlayingRecord;

use super::Core;

impl Core {
    /// Replaces the RAM-only now-playing snapshot; an empty list clears it. Posts `ResultsStale`
    /// whenever the snapshot changes (including clearing a non-empty snapshot); clearing an empty
    /// snapshot posts nothing.
    pub fn set_now_playing(&self, tracks: Vec<NowPlayingRecord>) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self.now_playing.as_ref().ok_or(Error::NotFound {
            what: "now_playing",
        })?;
        if plugin.set_tracks(tracks)? {
            self.search.mark_stale();
            if crate::settings::WidgetsSettings::from_snapshot(&self.settings.snapshot()).enabled {
                self.studio.emit_changed();
            }
        }
        Ok(())
    }
}
