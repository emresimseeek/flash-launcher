//! Plugin image fetches stay bounded: a few at a time per plugin, and a bounded refused set.

use std::sync::{Arc, Condvar, Mutex};

use flash_plugin_capabilities::CapError;
use flash_plugin_capabilities::service::{Fetch, FetchRequest, FetchResponse};
use flash_plugin_protocol::capability::{NetTransferParams, NetTransferResult};
use flash_plugin_protocol::limits::CAP_MAX_FETCHES;

use super::images::{DROPPED_IMAGES_PER_PLUGIN, ImageResolver, REFUSED_IMAGES_PER_PLUGIN};
use crate::abi_pages::ImageState;
use crate::notice::Notice;
use crate::search::Shared;
use crate::sync::lock;
use crate::test_support::wait::wait_until;

/// A fetcher that holds every request until `release` and then refuses it.
#[derive(Default)]
struct HeldFetch {
    started: Mutex<Vec<(String, String)>>,
    is_released: Mutex<bool>,
    released: Condvar,
}

impl HeldFetch {
    fn release(&self) {
        *lock(&self.is_released) = true;
        self.released.notify_all();
    }

    fn started(&self) -> Vec<(String, String)> {
        lock(&self.started).clone()
    }
}

impl Fetch for HeldFetch {
    fn fetch(
        &self,
        plugin_id: &str,
        req: FetchRequest,
        _declared_hosts: &[String],
    ) -> Result<FetchResponse, CapError> {
        lock(&self.started).push((plugin_id.to_owned(), req.url));
        let mut is_released = lock(&self.is_released);
        while !*is_released {
            is_released = self
                .released
                .wait(is_released)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        Err(CapError::network("held"))
    }

    fn transfer(
        &self,
        _plugin_id: &str,
        _req: NetTransferParams,
        _declared_hosts: &[String],
    ) -> Result<NetTransferResult, CapError> {
        Err(CapError::denied("images never transfer"))
    }
}

struct Harness {
    resolver: ImageResolver,
    fetch: Arc<HeldFetch>,
    search: Arc<Shared>,
    dir: flash_testkit::Scratch,
}

impl Harness {
    fn new(tag: &str) -> Self {
        Self {
            resolver: ImageResolver::new(),
            fetch: Arc::new(HeldFetch::default()),
            search: Shared::new(),
            dir: flash_testkit::Scratch::new("images", tag),
        }
    }

    fn open(&self, plugin: &str, image_ref: &str, declared_hosts: &[String]) -> ImageState {
        self.resolver
            .open(
                plugin,
                self.dir.path(),
                &self.dir.path().join(plugin),
                true,
                declared_hosts,
                image_ref,
                Arc::clone(&self.fetch) as Arc<dyn Fetch>,
                Arc::clone(&self.search),
            )
            .unwrap()
            .state
    }

    fn open_remote(&self, plugin: &str, n: usize) -> ImageState {
        self.open(plugin, &image_url(n), &["img.example.com".to_owned()])
    }
}

fn image_url(n: usize) -> String {
    format!("https://img.example.com/{n}.png")
}

#[test]
fn a_plugin_never_runs_more_than_the_fetch_cap_at_once() {
    let h = Harness::new("cap");
    for n in 0..=CAP_MAX_FETCHES {
        assert_eq!(h.open_remote("a", n), ImageState::Loading, "{n}");
    }
    wait_until("the first fetches to start", || {
        h.fetch.started().len() == CAP_MAX_FETCHES
    });
    // The over-cap open took no slot, so releasing the held ones runs nothing else.
    h.fetch.release();
    wait_until("the held fetches to finish", || {
        h.resolver.running_fetches("a") == 0
    });
    let started = h.fetch.started();
    assert_eq!(started.len(), CAP_MAX_FETCHES);
    assert!(!started.contains(&("a".to_owned(), image_url(CAP_MAX_FETCHES))));
}

#[test]
fn a_dropped_fetch_runs_once_a_slot_is_free() {
    let h = Harness::new("retry");
    for n in 0..=CAP_MAX_FETCHES {
        h.open_remote("a", n);
    }
    h.fetch.release();
    wait_until("the held fetches to finish", || {
        h.resolver.running_fetches("a") == 0
    });
    assert_eq!(h.open_remote("a", CAP_MAX_FETCHES), ImageState::Loading);
    wait_until("the dropped image to be fetched", || {
        h.fetch
            .started()
            .contains(&("a".to_owned(), image_url(CAP_MAX_FETCHES)))
    });
}

#[test]
fn a_busy_plugin_never_blocks_another_plugins_fetch() {
    let h = Harness::new("two-plugins");
    for n in 0..CAP_MAX_FETCHES {
        h.open_remote("a", n);
    }
    wait_until("plugin a to fill its slots", || {
        h.fetch.started().len() == CAP_MAX_FETCHES
    });
    h.open_remote("b", 0);
    wait_until("plugin b's fetch to start", || {
        h.fetch.started().contains(&("b".to_owned(), image_url(0)))
    });
    h.fetch.release();
}

/// Collects image notices for `plugin` until every reference in `wanted` was announced.
fn announced_until(h: &Harness, plugin: &str, wanted: &[String]) -> Vec<String> {
    let mut seen = Vec::new();
    wait_until("the image notices", || {
        seen.extend(image_notices(h, plugin));
        wanted.iter().all(|w| seen.contains(w))
    });
    seen
}

fn image_notices(h: &Harness, plugin: &str) -> Vec<String> {
    h.search
        .take_notices()
        .into_iter()
        .filter_map(|notice| match notice {
            Notice::PluginImage {
                plugin: of,
                image_ref,
            } if of == plugin => Some(image_ref),
            _ => None,
        })
        .collect()
}

fn fill_slots(h: &Harness, plugin: &str) {
    for n in 0..CAP_MAX_FETCHES {
        assert_eq!(h.open_remote(plugin, n), ImageState::Loading, "{n}");
    }
    wait_until("the slots to fill", || {
        h.resolver.running_fetches(plugin) == CAP_MAX_FETCHES
    });
}

#[test]
fn a_dropped_image_is_announced_once_a_slot_frees() {
    let h = Harness::new("announce");
    fill_slots(&h, "a");
    let dropped: Vec<String> = (CAP_MAX_FETCHES..CAP_MAX_FETCHES + 3)
        .map(image_url)
        .collect();
    for url in &dropped {
        assert_eq!(
            h.open("a", url, &["img.example.com".to_owned()]),
            ImageState::Loading
        );
    }
    // Opening a dropped image again while the cap is still full remembers it once.
    h.open("a", &dropped[0], &["img.example.com".to_owned()]);
    assert_eq!(h.resolver.dropped_count("a"), dropped.len());
    assert_eq!(image_notices(&h, "a"), Vec::<String>::new());

    h.fetch.release();
    let mut wanted: Vec<String> = (0..CAP_MAX_FETCHES).map(image_url).collect();
    wanted.extend(dropped.iter().cloned());
    let seen = announced_until(&h, "a", &wanted);
    wait_until("the fetches to finish", || {
        h.resolver.running_fetches("a") == 0
    });
    let mut seen = seen;
    seen.extend(image_notices(&h, "a"));
    for url in &dropped {
        assert_eq!(seen.iter().filter(|s| *s == url).count(), 1, "{url}");
    }
    assert_eq!(h.resolver.dropped_count("a"), 0);
}

#[test]
fn the_dropped_set_never_exceeds_its_cap() {
    let h = Harness::new("dropped-cap");
    fill_slots(&h, "a");
    let first = CAP_MAX_FETCHES;
    let last = first + DROPPED_IMAGES_PER_PLUGIN + 10;
    for n in first..last {
        assert_eq!(h.open_remote("a", n), ImageState::Loading, "{n}");
        assert!(h.resolver.dropped_count("a") <= DROPPED_IMAGES_PER_PLUGIN);
    }
    assert_eq!(h.resolver.dropped_count("a"), DROPPED_IMAGES_PER_PLUGIN);

    h.fetch.release();
    // The newest dropped images are the ones announced; the oldest were forgotten.
    let newest: Vec<String> = (last - DROPPED_IMAGES_PER_PLUGIN..last)
        .map(image_url)
        .collect();
    let seen = announced_until(&h, "a", &newest);
    assert!(!seen.contains(&image_url(first)));
}

#[test]
fn a_stopped_plugin_gets_no_notice_for_its_dropped_images() {
    let h = Harness::new("stopped");
    fill_slots(&h, "a");
    let dropped = image_url(CAP_MAX_FETCHES);
    assert_eq!(h.open_remote("a", CAP_MAX_FETCHES), ImageState::Loading);
    h.resolver.clear_plugin("a");
    assert_eq!(h.resolver.dropped_count("a"), 0);

    h.fetch.release();
    let finished: Vec<String> = (0..CAP_MAX_FETCHES).map(image_url).collect();
    let mut seen = announced_until(&h, "a", &finished);
    wait_until("the fetches to finish", || {
        h.resolver.running_fetches("a") == 0
    });
    seen.extend(image_notices(&h, "a"));
    assert!(!seen.contains(&dropped));
}

#[test]
fn the_refused_set_keeps_only_the_newest_references() {
    let h = Harness::new("refused-cap");
    let extra = 10;
    for n in 0..REFUSED_IMAGES_PER_PLUGIN + extra {
        // A plugin without declared hosts has every remote image refused at once.
        assert_eq!(h.open("a", &image_url(n), &[]), ImageState::Refused);
    }
    assert_eq!(h.resolver.refused_count("a"), REFUSED_IMAGES_PER_PLUGIN);
    assert!(!h.resolver.is_refused("a", &image_url(0)));
    assert!(h.resolver.is_refused("a", &image_url(extra)));
    assert!(
        h.resolver
            .is_refused("a", &image_url(REFUSED_IMAGES_PER_PLUGIN + extra - 1))
    );
}
