//! Searches and picks through a core, as an app makes them.

use std::sync::mpsc::Receiver;
use std::time::Instant;

use crate::abi::{Pick, Scope};
use crate::core::Core;
use crate::search::SearchRequest;
use crate::test_support::events::Got;
use crate::test_support::wait::EVENT_WAIT;

pub(crate) fn req(text: &str) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope: Scope::Root,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

/// The query and block a test saw, which `activate` takes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) query_no: u64,
    pub(crate) block_no: u64,
}

/// Searches and waits for the block, skipping other events.
pub(crate) fn search(core: &Core, rx: &Receiver<Got>, text: &str) -> (Shown, Vec<String>) {
    let n = core.search(&req(text)).unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Got::Results {
                query_no,
                block_no,
                titles,
                ..
            }) if query_no == n => return (Shown { query_no, block_no }, titles),
            Ok(_) => {}
            Err(e) => panic!("no block for {text:?}: {e}"),
        }
    }
}

/// Searches `text`, then activates the row titled `title`.
pub(crate) fn pick(core: &Core, rx: &Receiver<Got>, text: &str, title: &str, how: Pick) {
    let (n, titles) = search(core, rx, text);
    let row = titles
        .iter()
        .position(|t| t == title)
        .unwrap_or_else(|| panic!("{title:?} not in {titles:?} for {text:?}"));
    core.activate(n.query_no, n.block_no, u32::try_from(row).unwrap(), how)
        .unwrap();
}
