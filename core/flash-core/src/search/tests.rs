use super::{Kept, LastBlock, SearchRequest, Shared};
use crate::abi::{MAX_MULTILINE_QUERY_BYTES, MAX_QUERY_BYTES, Scope};
use crate::error::ErrorKind;

fn req(text: &str, limit: u32, offset: u32) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope: Scope::Root,
        limit,
        offset,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

#[test]
fn window_uses_default_limit_and_accepts_the_max_range() {
    assert_eq!(
        req("a", 0, 0).window(MAX_QUERY_BYTES).unwrap(),
        ("a", 50, 0)
    );
    assert_eq!(
        req("a", 50, 450).window(MAX_QUERY_BYTES).unwrap(),
        ("a", 50, 450)
    );
}

#[test]
fn window_refuses_limit_and_offset_past_the_cap() {
    assert_eq!(
        req("a", 51, 0)
            .window(MAX_QUERY_BYTES)
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        req("a", 51, 450)
            .window(MAX_QUERY_BYTES)
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        req("a", 1, 500)
            .window(MAX_QUERY_BYTES)
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        req("a", 0, u32::MAX)
            .window(MAX_QUERY_BYTES)
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn a_long_query_is_cut_at_the_last_whole_char() {
    let long = "x".repeat(1025);
    assert_eq!(
        req(&long, 0, 0).window(MAX_QUERY_BYTES).unwrap().0,
        &long[..1024]
    );
    assert_eq!(
        req(&long[..1024], 0, 0).window(MAX_QUERY_BYTES).unwrap().0,
        &long[..1024]
    );
    // "ş" is two bytes and would cross the limit: the cut keeps the 1023 bytes before it.
    let across = format!("{}ş", "a".repeat(1023));
    assert_eq!(
        req(&across, 0, 0).window(MAX_QUERY_BYTES).unwrap().0,
        "a".repeat(1023).as_str()
    );
    // 4 MiB is cut without walking it: the window is computed from the limit alone.
    let huge = "y".repeat(4 << 20);
    let started = std::time::Instant::now();
    assert_eq!(
        req(&huge, 0, 0).window(MAX_QUERY_BYTES).unwrap().0.len(),
        1024
    );
    assert!(started.elapsed() < std::time::Duration::from_millis(50));
}

#[test]
fn a_multiline_window_cuts_before_a_char_that_straddles_sixteen_kib() {
    // "€" is three bytes starting one byte before the limit: the cut keeps the bytes before it.
    let head = format!("{}b", "a\n".repeat((MAX_MULTILINE_QUERY_BYTES - 2) / 2));
    let across = format!("{head}€tail");
    assert_eq!(head.len(), MAX_MULTILINE_QUERY_BYTES - 1);
    assert_eq!(
        req(&across, 0, 0)
            .window(MAX_MULTILINE_QUERY_BYTES)
            .unwrap()
            .0,
        head
    );
}

#[test]
fn last_block_keys() {
    let mut last = LastBlock::default();
    last.reset(3, 1, true, "saf", "Saf");
    last.push("apps", "com.apple.Safari", "");
    last.push("calculator", "result", "42");
    assert_eq!(last.arg(0), Some(""));
    assert_eq!(last.arg(1), Some("42"));
    last.push("apps", "x", "");
    assert_eq!(last.key(0), Some("apps:com.apple.Safari"));
    assert_eq!(last.key(2), Some("apps:x"));
    assert_eq!(last.key(3), None);
    assert_eq!(last.arg(3), None);
}

#[test]
fn resolve_rejects_stale_and_out_of_range() {
    let shared = Shared::new();
    assert_eq!(
        shared.resolve(0, 0, 0).map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
    {
        let mut block = LastBlock::default();
        block.reset(4, 7, true, "a", "A");
        block.push("apps", "a", "rust lang");
        shared.last.lock().unwrap().keep(&mut block);
    }
    let got = shared.resolve(4, 7, 0).unwrap();
    assert_eq!(
        (
            got.key.as_str(),
            got.folded.as_str(),
            got.arg.as_str(),
            got.is_home
        ),
        ("apps:a", "a", "rust lang", false)
    );
    assert_eq!(
        shared.resolve(3, 7, 0).map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        shared.resolve(4, 7, 1).map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    for block_no in [0, 6, 8] {
        assert_eq!(
            shared.resolve(4, block_no, 0).map_err(|e| e.kind()),
            Err(ErrorKind::NotFound),
            "block {block_no}"
        );
    }
}

#[test]
fn both_blocks_of_the_latest_query_resolve_and_a_new_query_drops_them() {
    let mut kept = Kept::default();
    let mut spare = LastBlock::default();
    spare.reset(5, 1, true, "s", "s");
    spare.push("fast", "first", "");
    kept.keep(&mut spare);
    spare.reset(5, 2, true, "s", "s");
    spare.push("slow", "better", "");
    spare.push("fast", "first", "");
    kept.keep(&mut spare);
    assert_eq!(kept.find(5, 1).unwrap().key(0), Some("fast:first"));
    assert_eq!(kept.find(5, 2).unwrap().key(0), Some("slow:better"));
    spare.reset(6, 3, true, "t", "t");
    kept.keep(&mut spare);
    assert_eq!(kept.find(6, 3).unwrap().block_no, 3);
    assert!(matches!(
        kept.find(5, 2),
        Err(crate::error::Error::NotFound { what: "query" })
    ));
    assert!(
        matches!(
            kept.find(6, 2),
            Err(crate::error::Error::NotFound { what: "block" })
        ),
        "the old second block is gone"
    );
}

// Delivery swaps buffers instead of allocating: once each of the three has held a
// block of the usual size, the spare handed back is always one of the three warm buffers, so
// refilling it neither allocates nor grows. Capacities alone cannot show this: a fresh buffer
// regrows to the same capacity.
#[test]
fn kept_blocks_reuse_their_buffers_once_warm() {
    fn caps(b: &LastBlock) -> [usize; 6] {
        [
            b.folded.capacity(),
            b.raw_query.capacity(),
            b.keys.capacity(),
            b.ends.capacity(),
            b.args.capacity(),
            b.arg_ends.capacity(),
        ]
    }
    // Addresses identify buffers; a buffer handed back by `keep` must be a warm one.
    fn ptrs(b: &LastBlock) -> [usize; 6] {
        [
            b.folded.as_ptr() as usize,
            b.raw_query.as_ptr() as usize,
            b.keys.as_ptr() as usize,
            b.ends.as_ptr() as usize,
            b.args.as_ptr() as usize,
            b.arg_ends.as_ptr() as usize,
        ]
    }
    fn fill(spare: &mut LastBlock, query_no: u64, block_no: u64) {
        spare.reset(query_no, block_no, true, "some query", "Some Query");
        for row in 0..50 {
            spare.push(
                "clipboard",
                "0123456789abcdef",
                if row % 2 == 0 { "" } else { "arg" },
            );
        }
    }
    let mut kept = Kept::default();
    let mut spare = LastBlock::default();
    let mut block_no = 1;
    for query_no in 1..=4 {
        for _ in 0..2 {
            fill(&mut spare, query_no, block_no);
            kept.keep(&mut spare);
            block_no += 1;
        }
    }
    let mut warm_caps = [caps(&kept.first), caps(&kept.second), caps(&spare)];
    warm_caps.sort_unstable();
    let mut warm_ptrs = [ptrs(&kept.first), ptrs(&kept.second), ptrs(&spare)];
    warm_ptrs.sort_unstable();
    assert!(warm_caps.iter().flatten().all(|&c| c > 0), "{warm_caps:?}");
    for query_no in 5..=104 {
        // One block or two, as root and clipboard queries do.
        let blocks = 1 + query_no % 2;
        for _ in 0..blocks {
            let before = (ptrs(&spare), caps(&spare));
            fill(&mut spare, query_no, block_no);
            assert_eq!((ptrs(&spare), caps(&spare)), before, "refill reallocated");
            kept.keep(&mut spare);
            assert!(
                warm_ptrs.contains(&ptrs(&spare)),
                "query {query_no}: keep handed back a buffer that is not a warm one"
            );
            block_no += 1;
        }
    }
    let mut now_caps = [caps(&kept.first), caps(&kept.second), caps(&spare)];
    now_caps.sort_unstable();
    let mut now_ptrs = [ptrs(&kept.first), ptrs(&kept.second), ptrs(&spare)];
    now_ptrs.sort_unstable();
    assert_eq!(now_caps, warm_caps);
    assert_eq!(now_ptrs, warm_ptrs);
}

#[test]
fn closing_refuses_new_queries() {
    let shared = Shared::new();
    assert_eq!(shared.submit(&req("a", 0, 0)).unwrap(), 1);
    assert_eq!(shared.submit(&req("a", 0, 0)).unwrap(), 2);
    shared.close();
    assert!(shared.is_closing.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(
        shared.submit(&req("a", 0, 0)).map_err(|e| e.kind()),
        Err(ErrorKind::Cancelled)
    );
}

#[test]
fn index_progress_waits_once_and_never_pushes_an_error_out() {
    use crate::notice::{NOTICE_CAP, Notice};
    use crate::plugins::files::{IndexState, IndexStatus};
    let shared = Shared::new();
    let status = |scanned| IndexStatus {
        state: IndexState::Scanning,
        cursor: 0,
        entries: 0,
        scanned,
        skipped: 0,
        flags: 0,
    };
    shared.post(Notice::IndexProgress(status(1)));
    shared.post(Notice::Error(crate::error::Error::Timeout { what: "test" }));
    // A long scan posts every 250 ms, far more often than the queue has room for.
    let last = NOTICE_CAP as u64 * 4;
    for scanned in 2..=last {
        shared.post(Notice::IndexProgress(status(scanned)));
    }
    let slot = shared.slot.lock().unwrap();
    assert_eq!(slot.notices.len(), 2);
    assert!(matches!(
        slot.notices[0],
        Notice::IndexProgress(s) if s.scanned == last
    ));
    assert!(matches!(slot.notices[1], Notice::Error(_)));
}
