//! Helpers and fallback-list reader for `fallbacks_tests.rs`.

use std::path::PathBuf;

use crate::core::Core;
use crate::lists::{FALLBACK_RECORD_LEN, LIST_HEADER_LEN};
use crate::plugins::files::test_support::{Fixture, RowOut, root, start_flagged, tree};
use crate::search::BlockSections;
use crate::test_support::block::u32_at;

pub(crate) const ON: (bool, bool) = (true, false);
pub(crate) const OFF: (bool, bool) = (false, false);

pub(crate) fn start(name: &str, flags: (bool, bool)) -> (Fixture, PathBuf) {
    let (data, t) = tree(name);
    let f = start_flagged(&data, &[&t], None, flags);
    f.scan();
    (f, t)
}

/// A core over an empty tree: the fallback rows without any file.
pub(crate) fn start_empty(name: &str, flags: (bool, bool)) -> Fixture {
    let base = root(name);
    let t = base.join("tree");
    std::fs::create_dir_all(&t).unwrap();
    let f = start_flagged(&base.join("data"), &[&t], None, flags);
    f.scan();
    f
}

pub(crate) fn last(f: &Fixture, text: &str) -> (u64, u64, Vec<RowOut>) {
    f.root_numbered(text).pop().expect("a block")
}

pub(crate) fn sections(f: &Fixture, q: u64, b: u64) -> (u32, u32, u32) {
    let BlockSections {
        results,
        files,
        fallbacks,
        ..
    } = f.core.block_sections(q, b).unwrap();
    (results, files, fallbacks)
}

pub(crate) fn titles_of(rows: &[RowOut], plugin: u16) -> Vec<String> {
    rows.iter()
        .filter(|r| r.plugin == plugin)
        .map(|r| r.title.clone())
        .collect()
}

/// The fallback list as `(item_key, title, kind, hidden)`.
pub(crate) fn fallback_list(core: &Core) -> Vec<(String, String, u32, bool)> {
    let block = core.fallback_list().unwrap();
    let count = u32_at(&block, 4) as usize;
    let text = u32_at(&block, 16) as usize;
    let s = |r: usize, at: usize| {
        let off = u32_at(&block, r + at) as usize;
        let len = u32_at(&block, r + at + 4) as usize;
        String::from_utf8(block[text + off..text + off + len].to_vec()).unwrap()
    };
    (0..count)
        .map(|i| {
            let r = LIST_HEADER_LEN + FALLBACK_RECORD_LEN * i;
            (
                s(r, 0),
                s(r, 8),
                u32_at(&block, r + 16),
                u32_at(&block, r + 20) & 1 == 1,
            )
        })
        .collect()
}

pub(crate) fn keys(core: &Core) -> Vec<String> {
    fallback_list(core).into_iter().map(|e| e.0).collect()
}
