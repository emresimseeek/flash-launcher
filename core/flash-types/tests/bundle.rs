//! Bundle codec round-trip, determinism, cap boundary and malformed-input tests.

use flash_types::bundle::{
    BUNDLE_PATH_BYTES, BundleCaps, BundleEntry, BundleKind, BundleRejected,
    PACKAGE_BUNDLE_CONTENT_TYPE, SOURCE_BUNDLE_CONTENT_TYPE, decode, encode,
};

#[test]
fn source_and_package_bundles_round_trip_exact_bytes() {
    let binary = [0u8, b'\n', 0xff, 1, 2, 3, b'\r'];
    let files: Vec<(&str, &[u8])> = vec![
        ("src/index.ts", b"export default {}\n"),
        ("plugin.json", b"{\"id\":\"ada/gif\"}"),
        ("empty.txt", b""),
        ("assets/raw.bin", &binary),
    ];

    for kind in [BundleKind::Source, BundleKind::Package] {
        let encoded = encode(kind, &files).unwrap();
        let decoded = decode(&encoded, BundleCaps::DEFAULT).unwrap();
        assert_eq!(decoded.kind, kind);
        assert_eq!(
            decoded.files,
            vec![
                BundleEntry {
                    path: "assets/raw.bin",
                    bytes: &binary,
                },
                BundleEntry {
                    path: "empty.txt",
                    bytes: b"",
                },
                BundleEntry {
                    path: "plugin.json",
                    bytes: b"{\"id\":\"ada/gif\"}",
                },
                BundleEntry {
                    path: "src/index.ts",
                    bytes: b"export default {}\n",
                },
            ]
        );
    }
}

#[test]
fn empty_bundle_round_trips() {
    let encoded = encode(BundleKind::Source, &[]).unwrap();
    assert_eq!(encoded, b"flash-bundle 1\nkind source\nfiles 0\n");
    let decoded = decode(&encoded, BundleCaps::DEFAULT).unwrap();
    assert_eq!(decoded.kind, BundleKind::Source);
    assert_eq!(decoded.files, Vec::new());
}

#[test]
fn encoding_is_byte_identical_regardless_of_input_order() {
    let order_a: &[(&str, &[u8])] = &[
        ("src/b.ts", b"b"),
        ("plugin.json", b"{}"),
        ("src/a.ts", b"a"),
    ];
    let order_b: &[(&str, &[u8])] = &[
        ("src/a.ts", b"a"),
        ("src/b.ts", b"b"),
        ("plugin.json", b"{}"),
    ];
    let bytes_a = encode(BundleKind::Source, order_a).unwrap();
    let bytes_b = encode(BundleKind::Source, order_b).unwrap();
    assert_eq!(bytes_a, bytes_b);
    assert_eq!(
        bytes_a,
        b"flash-bundle 1\nkind source\nfiles 3\n2 plugin.json\n{}1 src/a.ts\na1 src/b.ts\nb"
    );
}

#[test]
fn encode_rejects_unknown_kind_duplicates_and_bad_paths() {
    assert!(encode(BundleKind::Unknown, &[]).is_err());
    assert!(encode(BundleKind::Source, &[("a.txt", b"1"), ("a.txt", b"2")]).is_err());

    let too_long = "a".repeat(BUNDLE_PATH_BYTES + 1);
    let exact_max = "a".repeat(BUNDLE_PATH_BYTES);
    assert!(encode(BundleKind::Source, &[(&exact_max, b"x")]).is_ok());

    for bad_path in [
        "",
        "/abs.txt",
        "dir/",
        "dir//file.txt",
        ".",
        "..",
        "a/./b",
        "a/../b",
        "bad\0name",
        "bad\nname",
        "bad\rname",
        "bad\tname",
        "bad\x7fname",
        &too_long,
    ] {
        let err = encode(BundleKind::Source, &[(bad_path, b"x")]).unwrap_err();
        assert!(matches!(
            err,
            BundleRejected::Malformed { entry: Some(0), .. }
        ));
        // The error display never leaks the offending path.
        if !bad_path.is_empty() && bad_path.len() > 2 {
            assert!(!err.to_string().contains(bad_path), "{err}");
        }
    }
}

#[test]
fn decode_rejects_every_malformed_structure() {
    let cases: &[(&str, &[u8])] = &[
        ("wrong header", b"flash-bundle 2\nkind source\nfiles 0\n"),
        ("missing kind", b"flash-bundle 1\nfiles 0\n"),
        ("unknown kind", b"flash-bundle 1\nkind binary\nfiles 0\n"),
        ("missing files line", b"flash-bundle 1\nkind source\n"),
        (
            "leading zero in file count",
            b"flash-bundle 1\nkind source\nfiles 01\n1 a\nx",
        ),
        (
            "leading zero in entry len",
            b"flash-bundle 1\nkind source\nfiles 1\n01 a\nx",
        ),
        (
            "leading zero on zero len",
            b"flash-bundle 1\nkind source\nfiles 1\n00 a\n",
        ),
        (
            "ten digit len",
            b"flash-bundle 1\nkind source\nfiles 1\n1000000000 a\n",
        ),
        (
            "non-digit len",
            b"flash-bundle 1\nkind source\nfiles 1\n+1 a\nx",
        ),
        (
            "missing space",
            b"flash-bundle 1\nkind source\nfiles 1\n1a\nx",
        ),
        (
            "unsorted paths",
            b"flash-bundle 1\nkind source\nfiles 2\n1 b\nx1 a\ny",
        ),
        (
            "duplicate paths",
            b"flash-bundle 1\nkind source\nfiles 2\n1 a\nx1 a\ny",
        ),
        (
            "dotdot segment",
            b"flash-bundle 1\nkind source\nfiles 1\n1 ../a\nx",
        ),
        (
            "dot segment",
            b"flash-bundle 1\nkind source\nfiles 1\n1 ./a\nx",
        ),
        (
            "empty segment",
            b"flash-bundle 1\nkind source\nfiles 1\n1 a//b\nx",
        ),
        (
            "control char in path",
            b"flash-bundle 1\nkind source\nfiles 1\n1 a\rb\nx",
        ),
        (
            "non utf8 path",
            b"flash-bundle 1\nkind source\nfiles 1\n1 \xff\nx",
        ),
        (
            "truncated file body",
            b"flash-bundle 1\nkind source\nfiles 1\n3 a\nxy",
        ),
        (
            "trailing bytes",
            b"flash-bundle 1\nkind source\nfiles 1\n1 a\nxextra",
        ),
    ];

    for &(label, raw) in cases {
        assert!(
            decode(raw, BundleCaps::DEFAULT).is_err(),
            "expected rejection for {label}"
        );
    }
}

#[test]
fn decode_enforces_each_cap_at_exact_boundary() {
    let two_files = encode(BundleKind::Source, &[("a", b"1234"), ("b", b"5678")]).unwrap();

    // max_files boundary: 2 passes, 1 fails.
    assert!(
        decode(
            &two_files,
            BundleCaps {
                max_files: 2,
                max_total_bytes: 100,
                max_file_bytes: 100,
            }
        )
        .is_ok()
    );
    assert!(
        decode(
            &two_files,
            BundleCaps {
                max_files: 1,
                max_total_bytes: 100,
                max_file_bytes: 100,
            }
        )
        .is_err()
    );

    // max_file_bytes boundary: 4 passes, 3 fails.
    assert!(
        decode(
            &two_files,
            BundleCaps {
                max_files: 10,
                max_total_bytes: 100,
                max_file_bytes: 4,
            }
        )
        .is_ok()
    );
    assert!(
        decode(
            &two_files,
            BundleCaps {
                max_files: 10,
                max_total_bytes: 100,
                max_file_bytes: 3,
            }
        )
        .is_err()
    );

    // max_total_bytes boundary: 8 passes, 7 fails.
    assert!(
        decode(
            &two_files,
            BundleCaps {
                max_files: 10,
                max_total_bytes: 8,
                max_file_bytes: 100,
            }
        )
        .is_ok()
    );
    assert!(
        decode(
            &two_files,
            BundleCaps {
                max_files: 10,
                max_total_bytes: 7,
                max_file_bytes: 100,
            }
        )
        .is_err()
    );
}

#[test]
fn bundle_kind_json_and_content_types() {
    assert_eq!(
        serde_json::to_string(&BundleKind::Source).unwrap(),
        r#""source""#
    );
    assert_eq!(
        serde_json::to_string(&BundleKind::Package).unwrap(),
        r#""package""#
    );
    let unknown: BundleKind = serde_json::from_str(r#""archive""#).unwrap();
    assert_eq!(unknown, BundleKind::Unknown);
    assert_eq!(
        SOURCE_BUNDLE_CONTENT_TYPE,
        "application/vnd.flash.source-bundle"
    );
    assert_eq!(
        PACKAGE_BUNDLE_CONTENT_TYPE,
        "application/vnd.flash.package-bundle"
    );
}

fn one_entry_bundle(path: &str) -> Vec<u8> {
    format!("flash-bundle 1\nkind package\nfiles 1\n1 {path}\nx").into_bytes()
}

#[test]
fn paths_another_os_reads_as_a_location_or_device_are_refused() {
    for bad_path in [
        "C:/evil.txt",
        "c:evil.txt",
        "icon.png:stream",
        r"..\..\evil.txt",
        r"dir\file.txt",
        r"\\server\share\x",
        "a<b",
        "a>b",
        "a\"b",
        "a|b",
        "a?b",
        "a*b",
        "trailing.",
        "dir./file.txt",
        "trailing ",
        "dir /file.txt",
        "CON",
        "con.txt",
        "Prn.tar.gz",
        "aux",
        "NUL .txt",
        "assets/nul",
        "COM1.js",
        "com9",
        "LPT1",
        "lpt9.txt",
        "COM\u{b9}",
        "lpt\u{b3}.log",
        "CONIN$",
        "conout$.txt",
    ] {
        let err = encode(BundleKind::Package, &[(bad_path, b"x")]).unwrap_err();
        assert!(
            matches!(err, BundleRejected::Malformed { entry: Some(0), .. }),
            "encode accepted {bad_path:?}"
        );
        assert!(
            decode(&one_entry_bundle(bad_path), BundleCaps::DEFAULT).is_err(),
            "decode accepted {bad_path:?}"
        );
    }
}

#[test]
fn nested_and_near_reserved_names_are_kept() {
    let files: Vec<(&str, &[u8])> = vec![
        ("assets/icons/icon.png", b"1"),
        ("console.txt", b"2"),
        ("com10.txt", b"3"),
        ("lpt0", b"4"),
        ("nul-safe/auxiliary.md", b"5"),
        (".hidden/plugin.json", b"6"),
        ("dir with space/file name.txt", b"7"),
    ];
    let encoded = encode(BundleKind::Source, &files).unwrap();
    let decoded = decode(&encoded, BundleCaps::DEFAULT).unwrap();
    let mut paths: Vec<&str> = decoded.files.iter().map(|f| f.path).collect();
    paths.sort_unstable();
    let mut expected: Vec<&str> = files.iter().map(|(p, _)| *p).collect();
    expected.sort_unstable();
    assert_eq!(paths, expected);
}
