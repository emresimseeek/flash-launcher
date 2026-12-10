//! Single entry point for resolving and validating plugin images (`flash_plugin_image_open`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flash_plugin_capabilities::path::{is_link_or_reparse, resolve_no_links, validate_rel_path};
use flash_plugin_capabilities::service::{Fetch, FetchRequest};
use flash_plugin_capabilities::sniff::{ImageKind, sniff_image_bytes};
use flash_plugin_protocol::limits::{CAP_MAX_FETCHES, ROW_IMAGE_BYTES, URL_BYTES};

use crate::abi_pages::{ImageOpenResult, ImageState, ImageType};
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared as Search;

/// Image references remembered as refused per plugin; the oldest is forgotten first, so a plugin
/// naming endless broken images costs bounded memory and a forgotten one is only checked again.
pub(crate) const REFUSED_IMAGES_PER_PLUGIN: usize = 256;

/// Remote images dropped over the fetch cap and remembered per plugin, so each one is announced
/// again once a slot frees. Half the notice queue: one drain must never evict other notices.
pub(crate) const DROPPED_IMAGES_PER_PLUGIN: usize = crate::notice::NOTICE_CAP / 2;

/// Image references of one plugin, oldest first, at most `cap` of them.
#[derive(Debug, Default)]
struct RecentRefs {
    order: VecDeque<String>,
    members: HashSet<String>,
}

impl RecentRefs {
    fn contains(&self, image_ref: &str) -> bool {
        self.members.contains(image_ref)
    }

    fn insert(&mut self, image_ref: &str, cap: usize) {
        if !self.members.insert(image_ref.to_owned()) {
            return;
        }
        self.order.push_back(image_ref.to_owned());
        if self.order.len() > cap
            && let Some(oldest) = self.order.pop_front()
        {
            self.members.remove(&oldest);
        }
    }

    fn take_all(&mut self) -> Vec<String> {
        self.members.clear();
        self.order.drain(..).collect()
    }
}

type RefusedByPlugin = Arc<Mutex<HashMap<String, RecentRefs>>>;
type FetchesByPlugin = Arc<Mutex<HashMap<String, PluginFetches>>>;

/// One plugin's running fetches and the images dropped while all its slots were taken. Both sit
/// under one lock, so an image dropped just as the last fetch ends is still announced.
#[derive(Debug, Default)]
struct PluginFetches {
    running: usize,
    dropped: RecentRefs,
}

/// Per-core image resolution state (tracks refused references and in-flight HTTPS fetches
/// per plugin to avoid retrying broken images on every scroll).
#[derive(Debug, Default)]
pub struct ImageResolver {
    refused: RefusedByPlugin,
    in_flight: Arc<Mutex<HashSet<(String, String)>>>,
    /// Running fetch threads per plugin. Only a finishing thread lowers its plugin's count, so
    /// closing a page while fetches still run never lets a plugin start more than the cap.
    /// Images dropped over the cap are announced when a slot frees, because the apps keep a
    /// `Loading` answer until a notice for that image arrives.
    fetches: FetchesByPlugin,
}

impl ImageResolver {
    /// Creates an empty resolver.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears remembered refused and dropped references for `plugin` (called when a stack or
    /// scope closes, or the plugin stops), so nothing dropped earlier is announced for it.
    pub fn clear_plugin(&self, plugin: &str) {
        crate::sync::lock(&self.refused).remove(plugin);
        crate::sync::lock(&self.in_flight).retain(|(p, _)| p != plugin);
        let _ = take_dropped(&self.fetches, plugin);
    }

    /// Clears remembered failures, in-flight state, and cached image files for `plugin`.
    pub fn clear_disk_cache(&self, plugin: &str, state_dir: &Path) {
        self.clear_plugin(plugin);
        let _ = fs::remove_dir_all(state_dir.join("images"));
    }

    /// Resolves `image_ref` for `plugin` against `data_dir` (and `is_box` policy).
    /// On an HTTPS cache miss, starts a background fetch respecting `[network] proxy` and
    /// `declared_hosts`, posting `Notice::PluginImage` when done.
    #[expect(
        clippy::too_many_arguments,
        reason = "groups plugin policy, cache dirs, and async fetch/notify handles for one call"
    )]
    pub(crate) fn open(
        &self,
        plugin: &str,
        data_dir: &Path,
        state_dir: &Path,
        is_box: bool,
        declared_hosts: &[String],
        image_ref: &str,
        fetch: Arc<dyn Fetch>,
        search: Arc<Search>,
    ) -> Result<ImageOpenResult, Error> {
        if image_ref.is_empty()
            || image_ref.len() > URL_BYTES
            || image_ref.chars().any(char::is_control)
        {
            return Err(Error::InvalidArgument {
                what: "invalid image reference",
            });
        }
        if crate::sync::lock(&self.refused)
            .get(plugin)
            .is_some_and(|set| set.contains(image_ref))
        {
            return Ok(refused());
        }

        // Check HTTPS cached image first.
        if image_ref
            .as_bytes()
            .get(..8)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"https://"))
            && image_ref.len() > 8
        {
            if declared_hosts.is_empty() {
                self.remember_refused(plugin, image_ref);
                return Ok(refused());
            }
            let hash = blake3::hash(image_ref.as_bytes()).to_hex();
            let cache_dir = state_dir.join("images");
            let cached = cache_dir.join(hash.as_str());
            if cached.is_file()
                && let Some(res) = inspect_local_file(&cached)
            {
                return Ok(res);
            }
            self.start_https_fetch(
                plugin,
                image_ref,
                cache_dir,
                cached,
                declared_hosts.to_vec(),
                fetch,
                search,
            );
            return Ok(ImageOpenResult {
                state: ImageState::Loading,
                image_type: ImageType::None,
                size_bytes: 0,
                path: String::new(),
            });
        }

        let resolved: Option<PathBuf> = if Path::new(image_ref).is_absolute() {
            if is_box {
                None
            } else {
                Some(PathBuf::from(image_ref))
            }
        } else {
            validate_rel_path(image_ref)
                .ok()
                .and_then(|parts| resolve_no_links(data_dir, &parts).ok())
        };

        let Some(path) = resolved else {
            self.remember_refused(plugin, image_ref);
            return Ok(refused());
        };

        if let Some(res) = inspect_local_file(&path) {
            Ok(res)
        } else {
            self.remember_refused(plugin, image_ref);
            Ok(refused())
        }
    }

    fn remember_refused(&self, plugin: &str, image_ref: &str) {
        remember_refused_in(&self.refused, plugin, image_ref);
    }

    /// Starts one background fetch of `image_ref` unless the same one already runs or `plugin`
    /// already has `CAP_MAX_FETCHES` running. A fetch over the cap is dropped, not refused: it is
    /// remembered and announced once a slot frees, so the app opens it again.
    #[expect(
        clippy::too_many_arguments,
        reason = "spawns detached fetch with owned plugin policy, cache path, and notify handles"
    )]
    fn start_https_fetch(
        &self,
        plugin: &str,
        image_ref: &str,
        cache_dir: PathBuf,
        cached: PathBuf,
        declared_hosts: Vec<String>,
        fetch: Arc<dyn Fetch>,
        search: Arc<Search>,
    ) {
        let key = (plugin.to_owned(), image_ref.to_owned());
        let slot = {
            let mut in_flight = crate::sync::lock(&self.in_flight);
            if in_flight.contains(&key) {
                return;
            }
            let Some(slot) = FetchSlot::take(&self.fetches, plugin, image_ref) else {
                return;
            };
            in_flight.insert(key.clone());
            slot
        };
        let refused = Arc::clone(&self.refused);
        let search_on_failure = Arc::clone(&search);
        let in_flight = Arc::clone(&self.in_flight);
        let in_flight_on_failure = Arc::clone(&self.in_flight);
        let plugin_id = plugin.to_owned();
        let url = image_ref.to_owned();
        let spawned = std::thread::Builder::new()
            .name("flash-plugin-image".to_owned())
            .spawn(move || {
                let ok = fetch_and_cache(
                    &fetch,
                    &plugin_id,
                    &url,
                    &declared_hosts,
                    &cache_dir,
                    &cached,
                );
                if !ok {
                    remember_refused_in(&refused, &plugin_id, &url);
                }
                crate::sync::lock(&in_flight).remove(&key);
                // Freed before the notices, so an open a notice prompts can take the slot.
                for image_ref in slot.release() {
                    search.post(Notice::PluginImage {
                        plugin: plugin_id.clone(),
                        image_ref,
                    });
                }
                search.post(Notice::PluginImage {
                    plugin: plugin_id,
                    image_ref: url,
                });
            });
        // A thread that never started returns its slot when the closure drops; the reference
        // must leave the in-flight set too, or it would never be fetched again. Images dropped
        // meanwhile are announced here, since no finishing thread will.
        if spawned.is_err() {
            crate::sync::lock(&in_flight_on_failure)
                .remove(&(plugin.to_owned(), image_ref.to_owned()));
            for dropped in take_dropped(&self.fetches, plugin) {
                search_on_failure.post(Notice::PluginImage {
                    plugin: plugin.to_owned(),
                    image_ref: dropped,
                });
            }
        }
    }
}

#[cfg(test)]
impl ImageResolver {
    pub(crate) fn running_fetches(&self, plugin: &str) -> usize {
        crate::sync::lock(&self.fetches)
            .get(plugin)
            .map_or(0, |entry| entry.running)
    }

    pub(crate) fn refused_count(&self, plugin: &str) -> usize {
        crate::sync::lock(&self.refused)
            .get(plugin)
            .map_or(0, |refs| refs.members.len())
    }

    pub(crate) fn dropped_count(&self, plugin: &str) -> usize {
        crate::sync::lock(&self.fetches)
            .get(plugin)
            .map_or(0, |entry| entry.dropped.members.len())
    }

    pub(crate) fn is_refused(&self, plugin: &str, image_ref: &str) -> bool {
        crate::sync::lock(&self.refused)
            .get(plugin)
            .is_some_and(|refs| refs.contains(image_ref))
    }
}

fn remember_refused_in(refused: &RefusedByPlugin, plugin: &str, image_ref: &str) {
    crate::sync::lock(refused)
        .entry(plugin.to_owned())
        .or_default()
        .insert(image_ref, REFUSED_IMAGES_PER_PLUGIN);
}

/// Takes the images `plugin` dropped over the cap, leaving its running count alone.
fn take_dropped(fetches: &FetchesByPlugin, plugin: &str) -> Vec<String> {
    let mut by_plugin = crate::sync::lock(fetches);
    let Some(entry) = by_plugin.get_mut(plugin) else {
        return Vec::new();
    };
    let dropped = entry.dropped.take_all();
    if entry.running == 0 {
        by_plugin.remove(plugin);
    }
    dropped
}

/// One plugin's claim on a fetch thread, returned when released or dropped.
struct FetchSlot {
    fetches: FetchesByPlugin,
    plugin: String,
    is_held: bool,
}

impl FetchSlot {
    /// Claims a slot for `plugin`. When it already runs `CAP_MAX_FETCHES` fetches, `image_ref`
    /// is remembered as dropped instead, under the same lock a freed slot takes them under.
    fn take(fetches: &FetchesByPlugin, plugin: &str, image_ref: &str) -> Option<Self> {
        let mut by_plugin = crate::sync::lock(fetches);
        let entry = by_plugin.entry(plugin.to_owned()).or_default();
        if entry.running >= CAP_MAX_FETCHES {
            entry.dropped.insert(image_ref, DROPPED_IMAGES_PER_PLUGIN);
            return None;
        }
        entry.running += 1;
        Some(Self {
            fetches: Arc::clone(fetches),
            plugin: plugin.to_owned(),
            is_held: true,
        })
    }

    /// Returns the slot and takes the images dropped while the plugin was full, for the caller
    /// to announce.
    fn release(mut self) -> Vec<String> {
        self.give_back(true)
    }

    fn give_back(&mut self, take_dropped: bool) -> Vec<String> {
        if !std::mem::take(&mut self.is_held) {
            return Vec::new();
        }
        let mut by_plugin = crate::sync::lock(&self.fetches);
        let Some(entry) = by_plugin.get_mut(&self.plugin) else {
            return Vec::new();
        };
        entry.running = entry.running.saturating_sub(1);
        let dropped = if take_dropped {
            entry.dropped.take_all()
        } else {
            Vec::new()
        };
        if entry.running == 0 && entry.dropped.members.is_empty() {
            by_plugin.remove(&self.plugin);
        }
        dropped
    }
}

impl Drop for FetchSlot {
    /// A slot dropped unreleased (its thread never started) leaves the dropped images for the
    /// spawn failure path to announce.
    fn drop(&mut self) {
        let _ = self.give_back(false);
    }
}

fn fetch_and_cache(
    fetch: &Arc<dyn Fetch>,
    plugin_id: &str,
    url: &str,
    declared_hosts: &[String],
    cache_dir: &Path,
    cached: &Path,
) -> bool {
    let req = FetchRequest {
        method: "GET".to_owned(),
        url: url.to_owned(),
        headers: Vec::new(),
        body: None,
    };
    let Ok(resp) = fetch.fetch(plugin_id, req, declared_hosts) else {
        return false;
    };
    if !(200..300).contains(&resp.status)
        || resp.body.is_empty()
        || (resp.body.len() as u64) > ROW_IMAGE_BYTES
        || sniff_image_bytes(&resp.body).is_none()
    {
        return false;
    }
    if fs::create_dir_all(cache_dir).is_err() {
        return false;
    }
    let tmp = cached.with_extension("tmp");
    let Ok(mut file) = fs::File::create(&tmp) else {
        return false;
    };
    if file.write_all(&resp.body).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    fs::rename(&tmp, cached).is_ok()
}

fn refused() -> ImageOpenResult {
    ImageOpenResult {
        state: ImageState::Refused,
        image_type: ImageType::None,
        size_bytes: 0,
        path: String::new(),
    }
}

fn inspect_local_file(path: &Path) -> Option<ImageOpenResult> {
    let meta = fs::symlink_metadata(path).ok()?;
    if is_link_or_reparse(&meta) || !meta.is_file() {
        return None;
    }
    let size = meta.len();
    if size == 0 || size > ROW_IMAGE_BYTES {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut header = [0u8; 16];
    let n = file.read(&mut header).ok()?;
    let image_type = match sniff_image_bytes(&header[..n])? {
        ImageKind::Png => ImageType::Png,
        ImageKind::Gif => ImageType::Gif,
        ImageKind::Jpeg => ImageType::Jpeg,
        ImageKind::Heic | ImageKind::Tiff => return None,
    };
    let abs = path.to_str()?.to_owned();
    Some(ImageOpenResult {
        state: ImageState::Ready,
        image_type,
        size_bytes: u32::try_from(size).unwrap_or(u32::MAX),
        path: abs,
    })
}
