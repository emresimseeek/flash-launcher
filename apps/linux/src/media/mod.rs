//! MPRIS2 media playback over session D-Bus, bounded cover-art loading, and Media Controller UI.

pub mod artwork;
pub mod css;
pub mod lyrics;
pub mod mpris;
pub mod widget;

pub use css::build_css;
pub use mpris::{MediaAction, MprisService};
pub use widget::MediaControllerView;
