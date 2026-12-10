//! The file-name index: 12-byte records of name and parent id, one name arena and
//! a path table in one memory-mapped file ([`Base`]), the changes since it in RAM ([`Overlay`]),
//! a journal of those changes ([`Journal`]), and the portable folder walk ([`walk()`]).
//!
//! The crate has no clock, no logging and no settings parsing: the core passes rules in and reads
//! counts back. Unsafe code is limited to mapping the file and the hand-written `Pod` impls of
//! [`Record`]; every read from the map is bounds-checked.
#![deny(missing_docs)]

pub mod base;
pub mod blocked;
pub mod build;
pub mod error;
pub mod format;
pub mod hash;
pub mod journal;
pub mod le;
pub mod mtime;
pub mod overlay;
pub mod qos;
pub mod roots;
pub mod size;
mod u64_column;
pub mod view;
pub mod volume;
pub mod walk;

pub use crate::base::Base;
pub use crate::blocked::Blocked;
pub use crate::build::{Builder, Built, MAX_ENTRIES, TEMP_FILE, base_path, temp_path};
pub use crate::error::IndexError;
pub use crate::format::{DIR, FOLDED, GIT_REPO, NO_PARENT, PACKAGE, Record, SYMLINK};
pub use crate::journal::{Journal, Replayed, journal_path};
pub use crate::overlay::{Op, Overlay};
pub use crate::qos::{Pace, Priority};
pub use crate::roots::{MAX_ROOTS, RootRecord, RootState};
pub use crate::view::{HiddenIds, IndexKeys, IndexView, MAX_DEPTH};
pub use crate::volume::{Reach, RootLook, SystemProbe, VolumeProbe, look_and_classify};
pub use crate::walk::{PACKAGE_EXTENSIONS, TestHook, WalkCounters, WalkRules, is_package, walk};
