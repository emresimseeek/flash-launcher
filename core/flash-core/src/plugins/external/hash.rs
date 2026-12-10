//! The folder hash a plugin's or script folder's install pins, and the check before every spawn
//! that the folder still matches it. The walk itself lives in `flash-plugin-check`, so install,
//! the hash cache, and `flash check` share one listing and one link/cap rule set.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use flash_plugin_check::{Listed, WalkError, walk};
use flash_plugin_host::pin::hash_listing_with;
use flash_plugin_host::{FolderCheck, FolderVerdict};

/// Why a folder cannot be hashed; the words name no path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HashRefusal {
    /// A link resolves outside the folder or not at all.
    LinkLeaves,
    /// Over the file or byte cap.
    TooLarge,
    /// A read failed.
    Unreadable,
}

impl HashRefusal {
    /// The reason as the plugin list and the install error say it.
    #[must_use]
    pub fn words(&self) -> &'static str {
        match self {
            HashRefusal::LinkLeaves => "a link leaves the folder",
            HashRefusal::TooLarge => "the folder is too large",
            HashRefusal::Unreadable => "the folder cannot be read",
        }
    }
}

impl From<WalkError> for HashRefusal {
    fn from(err: WalkError) -> HashRefusal {
        match err {
            WalkError::LinkOutside { .. } | WalkError::LinkDangling { .. } => {
                HashRefusal::LinkLeaves
            }
            WalkError::TooLarge => HashRefusal::TooLarge,
            WalkError::Unreadable => HashRefusal::Unreadable,
        }
    }
}

#[derive(Debug, Clone)]
struct Cached {
    listing: Vec<Listed>,
    pin: String,
}

/// The hash and its cache, shared by install and every prep thread.
#[derive(Debug, Default)]
pub struct FolderHasher {
    cache: Mutex<HashMap<PathBuf, Cached>>,
    #[cfg(test)]
    pub(crate) content_reads: std::sync::atomic::AtomicUsize,
}

impl FolderHasher {
    /// Hashes `folder` in full and caches its listing: install and a re-pin never trust the cache.
    pub fn pin(&self, folder: &Path) -> Result<String, HashRefusal> {
        let listing = walk(folder).map_err(HashRefusal::from)?;
        let pin = self.hash_contents(folder, &listing)?;
        self.store(folder, listing, &pin);
        Ok(pin)
    }

    fn store(&self, folder: &Path, listing: Vec<Listed>, pin: &str) {
        crate::sync::lock(&self.cache).insert(
            folder.to_owned(),
            Cached {
                listing,
                pin: pin.to_owned(),
            },
        );
    }

    fn cached(&self, folder: &Path, listing: &[Listed]) -> Option<String> {
        let cache = crate::sync::lock(&self.cache);
        let hit = cache.get(folder)?;
        (hit.listing == listing).then(|| hit.pin.clone())
    }

    #[cfg_attr(
        not(test),
        expect(
            clippy::unused_self,
            reason = "tests count the content reads through self"
        )
    )]
    fn hash_contents(&self, folder: &Path, listing: &[Listed]) -> Result<String, HashRefusal> {
        hash_listing_with(folder, listing, || {
            #[cfg(test)]
            self.content_reads
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        })
        .map_err(|_| HashRefusal::Unreadable)
    }
}

impl FolderCheck for FolderHasher {
    fn check(&self, folder: &Path, pin: &str) -> FolderVerdict {
        if pin.is_empty() {
            return FolderVerdict::Changed;
        }
        let listing = match walk(folder).map_err(HashRefusal::from) {
            Ok(listing) => listing,
            Err(refusal) => return FolderVerdict::Invalid(refusal.words().to_owned()),
        };
        let now = match self.cached(folder, &listing) {
            Some(cached) => cached,
            None => match self.hash_contents(folder, &listing) {
                Ok(hashed) => {
                    self.store(folder, listing, &hashed);
                    hashed
                }
                Err(refusal) => return FolderVerdict::Invalid(refusal.words().to_owned()),
            },
        };
        if now == pin {
            FolderVerdict::Matches
        } else {
            FolderVerdict::Changed
        }
    }
}
