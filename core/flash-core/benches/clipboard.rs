//! Clipboard history end to end: keystrokes in the clipboard scope until
//! the RAM block or the FTS block reaches the sink, browsing, capturing, the start-up mirror
//! build and the content hash.
//!
//! Corpora come from a seeded `SplitMix64`: texts are 70% 20-200 bytes, 25% 200-4000 bytes
//! and 5% 4-20 KB, with Turkish words mixed in; "invoice" and "march" sit together in about 0.5%
//! of them. Disk rows are seeded with `WriterConn::put_clips` in batches of 5000, once per run.

use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use criterion::{Criterion, criterion_group};
use flash_core::abi::{CLIP_KINDS_IMAGE, Scope};
use flash_core::plugins::clipboard::{ClipView, content_hash};
use flash_core::{
    ClipItem, ClipKind, Core, CoreClock, CoreConfig, DecimalSeparator, Event, EventSink,
    SearchRequest,
};
use flash_search::fold;
use flash_store::{CivilDate, ClipPut, open, open_reader};
use flash_testkit::SplitMix64;

/// 2026-11-25T08:00:00Z, as the other core benches.
const NOW_MS: i64 = 1_795_593_600_000;
const MIRROR: usize = 2000;
const DISK: usize = 100_000;

// No word holds "inv", "mar" or a fragment of the typo query, so only the marked texts match.
const WORDS: &[&str] = &[
    "the",
    "report",
    "meeting",
    "notes",
    "budget",
    "project",
    "deadline",
    "server",
    "deploy",
    "review",
    "draft",
    "client",
    "office",
    "schedule",
    "update",
    "password",
    "link",
    "address",
    "phone",
    "email",
    "kod",
    "toplantı",
    "şeker",
    "çağrı",
    "ılık",
    "güneş",
    "öğle",
    "yemek",
    "hesap",
    "fatura",
    "proje",
    "takvim",
    "liste",
    "kapı",
    "yol",
    "su",
    "kahve",
    "dosya",
];

fn text(rng: &mut SplitMix64, n: usize) -> String {
    let roll = rng.below(100);
    let size = if roll < 70 {
        20 + rng.below(180)
    } else if roll < 95 {
        200 + rng.below(3800)
    } else {
        4096 + rng.below(16 * 1024)
    };
    let mut out = format!("item {n} ");
    // About one text in 200 holds the two query words.
    if rng.below(200) == 0 {
        out.push_str("invoice march ");
    }
    while out.len() < size {
        out.push_str(WORDS[rng.below(WORDS.len())]);
        out.push(if rng.below(12) == 0 { '\n' } else { ' ' });
    }
    out
}

fn put(text: String, at_ms: i64) -> ClipPut {
    ClipPut {
        hash: content_hash(ClipKind::Text, &text, &[], &[]),
        kind: 1,
        fts_body: Some(fold(&text)),
        text,
        formats: 0,
        source_app: "com.example.editor".to_owned(),
        at_ms,
        width: 0,
        height: 0,
        image_text_wanted: false,
        tags: String::new(),
    }
}

fn bench_dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp/clipboard")
        .join(name)
}

/// A fresh flash.db in `dir` with `rows` seeded texts, the newest last.
fn seed(dir: &Path, rows: usize, seed: u64) {
    let _ = std::fs::remove_dir_all(dir);
    // The core opens flash.db in its db/ folder, so the seed goes there.
    let db = flash_core::db_dir(dir);
    std::fs::create_dir_all(&db).unwrap_or_else(|e| panic!("bench dir: {e}"));
    let day = CivilDate {
        year: 2026,
        month: 11,
        day: 25,
    };
    let mut writer = open(&db, day)
        .unwrap_or_else(|e| panic!("open: {e}"))
        .writer;
    let mut rng = SplitMix64::new(seed);
    let base = NOW_MS - i64::try_from(rows).unwrap_or(0) * 1000;
    let mut batch = Vec::with_capacity(5000);
    for n in 0..rows {
        let at = base + i64::try_from(n).unwrap_or(0) * 1000;
        batch.push(put(text(&mut rng, n), at));
        if batch.len() == 5000 {
            writer
                .put_clips(&batch)
                .unwrap_or_else(|e| panic!("seed: {e}"));
            batch.clear();
        }
    }
    writer
        .put_clips(&batch)
        .unwrap_or_else(|e| panic!("seed: {e}"));
}

/// A delivered block: query number and row count.
struct Block {
    query_no: u64,
    rows: u32,
}

fn core_in(dir: &Path) -> (Core, Receiver<Block>) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        if let Event::Results(block) = event
            && let Ok(tx) = tx.lock()
        {
            let field = |at: usize| block.get(at..at + 8).and_then(|b| b.try_into().ok());
            let query_no = field(8).map_or(0, u64::from_le_bytes);
            let rows = block
                .get(4..8)
                .and_then(|b| b.try_into().ok())
                .map_or(0, u32::from_le_bytes);
            let _ = tx.send(Block { query_no, rows });
        }
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.to_owned(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(NOW_MS))),
        developer_mode: None,
        decimal_separator: DecimalSeparator::Dot,
        file_search_threads: None,
        home_dir: None,
        fallbacks: false,
        seed_web_searches: false,
        box_helper: None,
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    (core, rx)
}

fn request(text: &str) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope: Scope::Clipboard,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

fn next_block(rx: &Receiver<Block>, query_no: u64) -> Block {
    loop {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(block) if block.query_no == query_no => return block,
            Ok(_) => {}
            Err(e) => panic!("no block for query {query_no}: {e}"),
        }
    }
}

/// Times `iters` searches of `text` until block `upto` (1 or 2) of each. A clipboard query always
/// gets its second block, which is awaited outside the timing, so no query overlaps the next.
fn time_search(core: &Core, rx: &Receiver<Block>, text: &str, upto: u32, iters: u64) -> Duration {
    let req = request(text);
    let mut total = Duration::ZERO;
    for _ in 0..iters {
        let started = Instant::now();
        let n = core
            .search(black_box(&req))
            .unwrap_or_else(|e| panic!("search: {e}"));
        let mut seen = 0;
        while seen < upto {
            next_block(rx, n);
            seen += 1;
        }
        total += started.elapsed();
        if upto == 1 && !text.trim().is_empty() {
            next_block(rx, n);
        }
    }
    total
}

fn keystrokes(c: &mut Criterion) {
    let ram_dir = bench_dir("ram");
    seed(&ram_dir, MIRROR, 7);
    let fts_dir = bench_dir("fts");
    seed(&fts_dir, DISK + MIRROR, 11);

    let (ram, ram_rx) = core_in(&ram_dir);
    let check = time_search(&ram, &ram_rx, "inv mar", 1, 1);
    assert!(check > Duration::ZERO);
    let n = ram
        .search(&request("inv mar"))
        .unwrap_or_else(|e| panic!("search: {e}"));
    assert!(
        next_block(&ram_rx, n).rows > 0,
        "the corpus holds the query words"
    );
    next_block(&ram_rx, n);
    let n = ram
        .search(&request("ivnoice"))
        .unwrap_or_else(|e| panic!("search: {e}"));
    assert!(
        next_block(&ram_rx, n).rows > 0,
        "the typo query reaches the fallback"
    );
    next_block(&ram_rx, n);

    let mut group = c.benchmark_group("clipboard");
    group.sample_size(50);
    group.bench_function("keystroke_ram", |b| {
        b.iter_custom(|iters| time_search(&ram, &ram_rx, "inv mar", 1, iters));
    });
    // No word holds "ivnoice", so the substring pass finds nothing and the fuzzy fallback runs
    // over every head.
    group.bench_function("keystroke_fallback", |b| {
        b.iter_custom(|iters| time_search(&ram, &ram_rx, "ivnoice", 1, iters));
    });
    group.bench_function("browse", |b| {
        b.iter_custom(|iters| time_search(&ram, &ram_rx, "", 1, iters));
    });
    group.finish();
    drop(ram);

    let (fts, fts_rx) = core_in(&fts_dir);
    // FTS quotes every word and puts `*` on the last only, so "inv mar" would ask for the
    // whole word "inv" and stream nothing; "invoice mar" streams the ~0.5% of rows that hold
    // both words, which is the work this bench is for.
    let n = fts
        .search(&request("invoice mar"))
        .unwrap_or_else(|e| panic!("search: {e}"));
    next_block(&fts_rx, n);
    assert!(
        next_block(&fts_rx, n).rows >= 50,
        "the FTS block fills the window"
    );
    let mut group = c.benchmark_group("clipboard");
    // Disk work: fewer, longer samples, like the 1M-path bench.
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(8));
    group.bench_function("keystroke_fts_100k", |b| {
        b.iter_custom(|iters| time_search(&fts, &fts_rx, "invoice mar", 2, iters));
    });
    group.bench_function("keystroke_fts_2char", |b| {
        b.iter_custom(|iters| time_search(&fts, &fts_rx, "in", 2, iters));
    });
    group.finish();
}

fn captures(c: &mut Criterion) {
    let dir = bench_dir("capture");
    seed(&dir, MIRROR, 13);
    let (core, _rx) = core_in(&dir);
    let mut rng = SplitMix64::new(17);
    let mut body = String::new();
    while body.len() < 1000 {
        body.push_str(WORDS[rng.below(WORDS.len())]);
        body.push(' ');
    }
    let mut counter = 0_u64;
    let mut group = c.benchmark_group("clipboard");
    group.bench_function("capture_new", |b| {
        b.iter_custom(|iters| {
            let mut total = Duration::ZERO;
            for _ in 0..iters {
                counter += 1;
                // A new text every time, so every copy is a miss with a full mirror.
                let text = format!("{counter:08} {body}");
                let item = ClipItem {
                    kind: ClipKind::Text,
                    text: &text,
                    html: &[],
                    rtf: &[],
                    png: &[],
                    paths: &[],
                    source_app: "com.example.editor",
                };
                let started = Instant::now();
                core.clipboard_changed(black_box(&item))
                    .unwrap_or_else(|e| panic!("capture: {e}"));
                total += started.elapsed();
            }
            total
        });
    });
    let repeat = format!("{:08} {body}", 1);
    let item = ClipItem {
        kind: ClipKind::Text,
        text: &repeat,
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[],
        source_app: "com.example.editor",
    };
    group.bench_function("capture_repeat", |b| {
        b.iter(|| {
            core.clipboard_changed(black_box(&item))
                .unwrap_or_else(|e| panic!("capture: {e}"));
        });
    });
    group.finish();
}

fn start_up(c: &mut Criterion) {
    let dir = bench_dir("build");
    seed(&dir, MIRROR, 19);
    let rows = open_reader(&flash_core::db_dir(&dir))
        .and_then(|r| r.load_recent_clips(MIRROR))
        .map_or_else(|e| panic!("load: {e}"), |(rows, _)| rows);
    assert_eq!(rows.len(), MIRROR);
    let one_mib: Vec<u8> = (0..1024 * 1024_u32)
        .map(|i| u8::try_from(i % 251).unwrap_or(0))
        .collect();
    let mut group = c.benchmark_group("clipboard");
    group.bench_function("mirror_build_2000", |b| {
        b.iter(|| ClipView::from_loaded_rows(black_box(&rows), MIRROR).len());
    });
    group.bench_function("hash_1mib", |b| {
        b.iter(|| content_hash(ClipKind::Image, "", black_box(&one_mib), &[]));
    });
    group.finish();
}

fn request_kinds(text: &str, clip_kinds: u32) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope: Scope::Clipboard,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds,
        tag: "",
    }
}

fn time_search_kinds(
    core: &Core,
    rx: &Receiver<Block>,
    text: &str,
    clip_kinds: u32,
    upto: u32,
    iters: u64,
) -> Duration {
    let req = request_kinds(text, clip_kinds);
    let mut total = Duration::ZERO;
    for _ in 0..iters {
        let started = Instant::now();
        let n = core
            .search(black_box(&req))
            .unwrap_or_else(|e| panic!("search: {e}"));
        let mut seen = 0;
        while seen < upto {
            next_block(rx, n);
            seen += 1;
        }
        total += started.elapsed();
        if upto == 1 && !text.trim().is_empty() {
            next_block(rx, n);
        }
    }
    total
}

fn seed_pinned_clips(dir: &Path, rows: usize, seed_no: u64, pin_count: usize, long_pins: usize) {
    seed(dir, rows, seed_no);
    let db = flash_core::db_dir(dir);
    let day = CivilDate {
        year: 2026,
        month: 11,
        day: 25,
    };
    let mut writer = open(&db, day)
        .unwrap_or_else(|e| panic!("open: {e}"))
        .writer;
    let mut extras = Vec::with_capacity(pin_count + 10);
    let base = NOW_MS + 1000;
    for i in 0..pin_count {
        let body = if i < long_pins {
            format!("{} invoice march pin {i}", "pad ".repeat(1300))
        } else {
            format!("pinned item {i} invoice march")
        };
        extras.push(put(body, base + i64::try_from(i).unwrap_or(0) * 1000));
    }
    let png = [
        0x89_u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0,
    ];
    for i in 0..10_u8 {
        let mut bytes = png.to_vec();
        bytes.push(i);
        extras.push(ClipPut {
            hash: content_hash(ClipKind::Image, "", &bytes, &[]),
            kind: 2,
            fts_body: None,
            text: String::new(),
            formats: 0,
            source_app: "com.example.editor".to_owned(),
            at_ms: base + 100_000 + i64::from(i) * 1000,
            width: 8,
            height: 8,
            image_text_wanted: false,
            tags: String::new(),
        });
    }
    writer
        .put_clips(&extras)
        .unwrap_or_else(|e| panic!("seed extras: {e}"));
    for clip in extras.iter().take(pin_count) {
        writer
            .set_clip_pinned(&clip.hash, true, pin_count)
            .unwrap_or_else(|e| panic!("pin: {e}"));
    }
}

fn pinned_and_filtered(c: &mut Criterion) {
    let ram_dir = bench_dir("ram-pinned");
    seed_pinned_clips(&ram_dir, MIRROR, 23, 50, 0);
    let (ram, ram_rx) = core_in(&ram_dir);
    let mut group = c.benchmark_group("clipboard");
    group.sample_size(50);
    group.bench_function("keystroke_ram_pinned_50", |b| {
        b.iter_custom(|iters| time_search(&ram, &ram_rx, "inv mar", 1, iters));
    });
    group.bench_function("keystroke_ram_filtered", |b| {
        b.iter_custom(|iters| time_search_kinds(&ram, &ram_rx, "", CLIP_KINDS_IMAGE, 1, iters));
    });
    group.bench_function("browse_pinned", |b| {
        b.iter_custom(|iters| time_search(&ram, &ram_rx, "", 1, iters));
    });
    group.finish();
    drop(ram);

    let fts_dir = bench_dir("fts-pinned");
    seed_pinned_clips(&fts_dir, DISK + MIRROR, 29, 50, 5);
    let (fts, fts_rx) = core_in(&fts_dir);
    let mut group = c.benchmark_group("clipboard");
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(8));
    group.bench_function("keystroke_fts_100k_pinned", |b| {
        b.iter_custom(|iters| time_search(&fts, &fts_rx, "invoice mar", 2, iters));
    });
    group.finish();
}

criterion_group!(benches, keystrokes, pinned_and_filtered, captures, start_up);
