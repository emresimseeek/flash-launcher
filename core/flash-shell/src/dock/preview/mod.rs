//! Live window previews: hovering a running app on the dock opens a glass popup with one card
//! per window (a title bar over a live DWM thumbnail), resting on a card peeks that window, and
//! a click brings it forward. [`layout`] and [`hover`] are plain geometry and timing; the window,
//! drawing and peek are Windows only.

pub mod hover;
pub mod layout;

#[cfg(windows)]
#[expect(unsafe_code, reason = "DWM thumbnails and the preview window")]
mod card;
#[cfg(windows)]
#[expect(unsafe_code, reason = "Direct2D and DirectWrite drawing")]
mod paint;
#[cfg(windows)]
#[expect(unsafe_code, reason = "the peek veil window and its DWM thumbnail")]
mod peek;

#[cfg(windows)]
pub use card::{Outcome, Place, Preview, Source};
