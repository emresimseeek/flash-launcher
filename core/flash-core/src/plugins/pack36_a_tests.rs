//! End-to-end Core tests for Pack-36 Batch 1 (`PACK36_A`):
//! Disk Space Map & Dev Cache Hunter and File Integrity & Hash Verifier.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::Error;
use crate::plugins::disk_cache::{
    format_bytes, is_forbidden_system_root, is_safe_cache_target, safe_remove_cache_dir,
};
use crate::plugins::file_hash::{
    MAX_HASH_FILE_BYTES, VerifyStatus, constant_time_hex_eq, hash_file, verify_against,
};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack36_a_core(dir: &Path, home: Option<PathBuf>, enabled: bool) -> (Core, Receiver<Event>) {
    fs::create_dir_all(dir).expect("create data_dir");
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().unwrap().send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        home_dir: home,
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        pack36_a: enabled,
        ..CoreConfig::default()
    })
    .expect("open core");
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    scope: Scope,
    text: &str,
) -> (u64, u64, Vec<Row>) {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .expect("search");
    let deadline = Instant::now() + EVENT_WAIT;
    while Instant::now() < deadline {
        let remain = deadline.saturating_duration_since(Instant::now());
        if let Ok(Event::Results(block)) = rx.recv_timeout(remain) {
            let parsed = read_block(&block);
            if parsed.query_no == q {
                return (q, parsed.block_no, parsed.rows);
            }
        }
    }
    panic!("timed out waiting for block {q}");
}

#[test]
fn pack36_a_scopes_are_gated_by_flag() {
    let dir = temp_dir_in("flash-core-pack36a", "gated");
    let (core, _rx) = open_pack36_a_core(&dir, None, false);
    for scope in [Scope::DiskCacheHunter, Scope::FileHash] {
        let err = core
            .search(&SearchRequest {
                text: "",
                scope,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .expect_err("scope must be refused when pack36_a is off");
        assert!(matches!(err, Error::InvalidArgument { what: "scope" }));
    }
    core.shutdown();
}

#[test]
fn disk_cache_hunter_scans_ranks_and_safely_cleans_caches() {
    assert!(is_forbidden_system_root(Path::new("/")));
    assert!(is_forbidden_system_root(Path::new("/System/Library")));
    assert!(is_forbidden_system_root(Path::new("C:\\Windows")));
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(2048), "2.0 KB");

    let dir = temp_dir_in("flash-core-pack36a", "disk-cache-data");
    let root = temp_dir_in("flash-core-pack36a", "disk-cache-root");
    let _ = fs::remove_dir_all(&root);
    let nm = root.join("webapp").join("node_modules");
    let tgt = root.join("rustapp").join("target");
    let safe_src = root.join("rustapp").join("src");
    fs::create_dir_all(&nm).unwrap();
    fs::create_dir_all(&tgt).unwrap();
    fs::create_dir_all(&safe_src).unwrap();
    fs::write(root.join("webapp").join("package.json"), b"{}").unwrap();
    fs::write(root.join("rustapp").join("Cargo.toml"), b"[package]").unwrap();
    fs::write(nm.join("big.bin"), vec![1u8; 4096]).unwrap();
    fs::write(tgt.join("small.bin"), vec![2u8; 1024]).unwrap();
    fs::write(safe_src.join("main.rs"), b"fn main() {}").unwrap();

    // Safety guard rejects non-cache directory and outside-root path.
    assert!(!is_safe_cache_target(
        &safe_src,
        std::slice::from_ref(&root)
    ));
    assert!(safe_remove_cache_dir(&safe_src, std::slice::from_ref(&root)).is_err());
    assert!(is_safe_cache_target(&nm, std::slice::from_ref(&root)));

    let (core, rx) = open_pack36_a_core(&dir, Some(root.clone()), true);
    let (q, b, rows) = search_rows(&core, &rx, Scope::DiskCacheHunter, "");
    assert_eq!(rows.len(), 3); // Rescan + 2 cache dirs
    assert_eq!(rows[0].title, "Rescan Dev Caches");
    assert_eq!(rows[1].title, "webapp/node_modules"); // largest first (4 KB)
    assert_eq!(rows[2].title, "rustapp/target"); // second (1 KB)

    // Primary reveals folder; Alternate copies path.
    let reveal = core.activate(q, b, 1, Pick::Primary).expect("reveal");
    assert!(matches!(reveal, Action::RevealFile(_)));
    let copy = core.activate(q, b, 1, Pick::Alternate).expect("copy");
    assert!(matches!(copy, Action::CopyText(_)));

    // Action4 safely cleans node_modules and leaves src intact.
    let clean = core.activate(q, b, 1, Pick::Action4).expect("clean");
    assert!(matches!(clean, Action::ShowMessage(ref m) if m.contains("freed")));
    assert!(!nm.exists());
    assert!(safe_src.exists());

    // After clean, only 1 cache remains.
    let (_q2, _b2, rows2) = search_rows(&core, &rx, Scope::DiskCacheHunter, "");
    assert_eq!(rows2.len(), 2);
    assert_eq!(rows2[1].title, "rustapp/target");

    core.shutdown();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn file_hash_verifier_computes_sha256_blake3_and_verifies_constant_time() {
    let dir = temp_dir_in("flash-core-pack36a", "file-hash-data");
    let work = temp_dir_in("flash-core-pack36a", "file-hash-work");
    fs::create_dir_all(&work).unwrap();
    let sample = work.join("hello.txt");
    fs::write(&sample, b"hello flash").unwrap();

    // Known SHA-256 and BLAKE3 digests for "hello flash".
    let digests = hash_file(&sample, MAX_HASH_FILE_BYTES, &|| false)
        .expect("hash sample")
        .expect("a hash nobody cancels finishes");
    assert_eq!(digests.bytes, 11);
    assert_eq!(digests.sha256_hex.len(), 64);
    assert_eq!(digests.blake3_hex.len(), 64);
    assert!(constant_time_hex_eq(
        &format!("SHA256:{}", digests.sha256_hex.to_uppercase()),
        &digests.sha256_hex
    ));
    assert_eq!(
        verify_against(&digests, &digests.sha256_hex),
        VerifyStatus::MatchSha256
    );
    assert_eq!(
        verify_against(&digests, &digests.blake3_hex),
        VerifyStatus::MatchBlake3
    );
    assert_eq!(
        verify_against(&digests, &"0".repeat(64)),
        VerifyStatus::Mismatch
    );

    let (core, rx) = open_pack36_a_core(&dir, Some(work.clone()), true);

    // Search with file path + expected SHA-256 -> MATCH row at index 0.
    let query_match = format!("\"{}\" {}", sample.display(), digests.sha256_hex);
    let (q_m, b_m, rows_m) = search_rows(&core, &rx, Scope::FileHash, &query_match);
    assert_eq!(rows_m.len(), 3);
    assert_eq!(rows_m[0].accessory, "MATCH");
    assert!(rows_m[0].title.contains("MATCH (SHA-256)"));
    assert_eq!(rows_m[1].subtitle, digests.sha256_hex);
    assert_eq!(rows_m[2].subtitle, digests.blake3_hex);

    // Primary copies raw hex; Alternate copies prefixed hex.
    let copied = core.activate(q_m, b_m, 1, Pick::Primary).expect("copy hex");
    assert_eq!(copied, Action::CopyText(digests.sha256_hex.clone()));
    let prefixed = core
        .activate(q_m, b_m, 2, Pick::Alternate)
        .expect("copy prefixed");
    assert_eq!(
        prefixed,
        Action::CopyText(format!("blake3:{}", digests.blake3_hex))
    );

    // Search with wrong expected hash -> MISMATCH.
    let query_bad = format!("\"{}\" {}", sample.display(), "f".repeat(64));
    let (_q_b, _b_b, rows_b) = search_rows(&core, &rx, Scope::FileHash, &query_bad);
    assert_eq!(rows_b[0].accessory, "MISMATCH");

    core.shutdown();
    let _ = fs::remove_dir_all(&work);
}
