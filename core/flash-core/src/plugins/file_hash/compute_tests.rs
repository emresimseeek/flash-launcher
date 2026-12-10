//! Caps and cancellation of the streaming file hash.

use std::cell::Cell;
use std::fs;

use flash_testkit::Scratch;

use super::compute::{HASH_TOO_LARGE, hash_file};
use crate::error::Error;

const AREA: &str = "flash-core-file-hash";

#[test]
fn hash_within_the_cap_covers_the_whole_file() {
    let scratch = Scratch::new(AREA, "within-cap");
    let path = scratch.path().join("abc.txt");
    fs::write(&path, b"abc").unwrap();

    let digests = hash_file(&path, 3, &|| false).unwrap().unwrap();

    assert_eq!(digests.bytes, 3);
    assert_eq!(
        digests.sha256_hex,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        digests.blake3_hex,
        blake3::hash(b"abc").to_hex().to_string()
    );
}

#[test]
fn file_over_the_cap_is_refused_without_a_digest() {
    let scratch = Scratch::new(AREA, "over-cap");
    let path = scratch.path().join("big.bin");
    fs::write(&path, vec![1u8; 100]).unwrap();

    let err = hash_file(&path, 99, &|| false).unwrap_err();

    assert!(matches!(
        err,
        Error::InvalidArgument {
            what: HASH_TOO_LARGE
        }
    ));
}

#[test]
fn cancelled_hash_stops_at_the_next_chunk() {
    let scratch = Scratch::new(AREA, "cancel");
    let path = scratch.path().join("big.bin");
    // Sixteen 64 KiB chunks: a hash that ignored the signal would read them all.
    fs::write(&path, vec![3u8; 1024 * 1024]).unwrap();
    let checks = Cell::new(0u32);
    let is_cancelled = || {
        checks.set(checks.get() + 1);
        checks.get() > 1
    };

    assert_eq!(hash_file(&path, u64::MAX, &is_cancelled).unwrap(), None);
    assert_eq!(checks.get(), 2);
}
