//! The island's sheen: one quiet warm pearl behind the glass while something runs. It never takes
//! a colour from the cover art or the activity, so a loud album or a focus timer cannot turn the
//! top of the screen into a coloured glow. Pure, tested on every OS.

use super::activity::Live;
use crate::theme::{self, Rgb};

/// The sheen behind the island while `live` runs; none while idle.
#[must_use]
pub fn ambient(live: Live) -> Option<Rgb> {
    (live != Live::Idle).then_some(theme::PEARL)
}

#[cfg(test)]
#[path = "tone_tests.rs"]
mod tests;
