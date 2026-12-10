//! Adversarial tests for `flash-plugin-capabilities`.

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use flash_plugin_capabilities::CapError;
use flash_plugin_capabilities::budget::{CapClock, WriteBudget};
use flash_plugin_capabilities::cache::CacheStore;
use flash_plugin_capabilities::files::FilesStore;
use flash_plugin_capabilities::path::validate_rel_path;
use flash_plugin_capabilities::service::{
    BodyOpener, CapDispatcher, Fetch, FetchRequest, FetchResponse, FetchStreamRequest,
    LocalNetworkPolicy, LocalTargetScope, NoopFetch, PluginCapPolicy,
};
use flash_plugin_capabilities::sniff::{
    ImageCheckError, ImageFormats, ImageKind, check_image_file, check_image_file_with,
    sniff_image_bytes, sniff_image_bytes_in,
};
use flash_plugin_capabilities::storage::StorageStore;
use flash_plugin_protocol::base64;
use flash_plugin_protocol::capability::{
    CapId, CapMethod, ChannelKind, NetTransferDirection, NetTransferParams, NetTransferResult,
};
use flash_plugin_protocol::limits::{
    CAP_VALUE_MAX_BYTES, CAP_WRITE_BYTES_PER_MIN, TRANSFER_BYTES_MAX,
};
use flash_plugin_protocol::message::error_code;
use flash_testkit::Scratch;

struct FakeClock(AtomicU64);

impl FakeClock {
    fn new() -> Arc<Self> {
        Arc::new(FakeClock(AtomicU64::new(0)))
    }
    fn advance(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::Relaxed);
    }
}

impl CapClock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

#[test]
fn files_rejects_every_adversarial_path() {
    let scratch = Scratch::new("cap", "paths");
    let root = scratch.path().join("data");
    fs::create_dir_all(&root).unwrap();
    let canary = scratch.path().join("canary.txt");
    fs::write(&canary, b"untouched").unwrap();

    let mut files = FilesStore::new(root);
    let mut budget = WriteBudget::new(FakeClock::new());
    let nine_parts = "a/b/c/d/e/f/g/h/i";
    let long_part = "a".repeat(65);
    let long_path = format!(
        "{}/{}/{}/{}/x",
        "a".repeat(64),
        "b".repeat(64),
        "c".repeat(64),
        "d".repeat(64)
    );
    let mut bad_paths: Vec<&str> = vec![
        "",
        "../canary.txt",
        "a/../../canary.txt",
        "/etc/passwd",
        r"C:\x",
        r"\\server\share\x",
        r"a\b",
        ".hidden",
        "a/.hidden",
        "a/./b",
        "a\0b",
        "CON",
        "con.txt",
        "LPT1.log",
        "NUL",
        "COM9.bin",
        "a:stream",
        nine_parts,
        &long_part,
        &long_path,
        "café.txt",
    ];
    for p in bad_paths.drain(..) {
        assert!(validate_rel_path(p).is_err(), "{p} must be refused");
        assert_eq!(
            files.write(p, b"bad", false, &mut budget).unwrap_err().code,
            error_code::DENIED,
            "{p}"
        );
    }
    assert_eq!(fs::read(&canary).unwrap(), b"untouched");
}

#[cfg(unix)]
#[test]
fn files_refuses_symlinks_pointing_outside() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new("cap", "symlink");
    let root = scratch.path().join("data");
    fs::create_dir_all(&root).unwrap();
    let outside = scratch.path().join("outside.txt");
    fs::write(&outside, b"secret").unwrap();
    symlink(&outside, root.join("link.txt")).unwrap();

    let mut files = FilesStore::new(root);
    let mut budget = WriteBudget::new(FakeClock::new());
    assert_eq!(files.read("link.txt").unwrap_err().code, error_code::DENIED);
    assert_eq!(
        files
            .write("link.txt", b"overwrite", false, &mut budget)
            .unwrap_err()
            .code,
        error_code::DENIED
    );
    assert_eq!(
        files.delete("link.txt").unwrap_err().code,
        error_code::DENIED
    );
    assert_eq!(
        files
            .save_bytes("link.txt", b"overwrite", &mut budget)
            .unwrap_err()
            .code,
        error_code::DENIED
    );
    assert_eq!(fs::read(&outside).unwrap(), b"secret");
}

#[test]
fn files_quota_append_and_save_bytes() {
    let scratch = Scratch::new("cap", "files-quota");
    let root = scratch.path().join("data");
    let mut files = FilesStore::with_caps(root.clone(), 100, 3);
    let mut budget = WriteBudget::new(FakeClock::new());

    assert_eq!(
        files
            .write("a.bin", &[1u8; 60], false, &mut budget)
            .unwrap(),
        60
    );
    assert_eq!(
        files.write("a.bin", &[2u8; 40], true, &mut budget).unwrap(),
        100
    );
    // One byte past quota -> QUOTA, file unchanged.
    assert_eq!(
        files
            .write("a.bin", &[3u8], true, &mut budget)
            .unwrap_err()
            .code,
        error_code::QUOTA
    );
    assert_eq!(files.read("a.bin").unwrap().len(), 100);

    // saveTo past quota leaves no partial file.
    assert_eq!(
        files
            .save_bytes("over.bin", &[9u8; 10], &mut budget)
            .unwrap_err()
            .code,
        error_code::QUOTA
    );
    assert!(!root.join("over.bin").exists());

    // Entry count cap (3 entries).
    files.delete("a.bin").unwrap();
    files.write("f1", b"1", false, &mut budget).unwrap();
    files.write("f2", b"2", false, &mut budget).unwrap();
    files.write("f3", b"3", false, &mut budget).unwrap();
    assert_eq!(
        files
            .write("f4", b"4", false, &mut budget)
            .unwrap_err()
            .code,
        error_code::QUOTA
    );
    assert_eq!(files.list(None).unwrap().len(), 3);
}

#[test]
fn storage_quota_corrupt_recovery_and_rolling_write_budget() {
    let scratch = Scratch::new("cap", "storage");
    let state_dir = scratch.path().join("state");
    fs::create_dir_all(&state_dir).unwrap();
    fs::write(state_dir.join("storage.json"), b"{not json").unwrap();

    let clock = FakeClock::new();
    let mut store = StorageStore::new(state_dir.clone());
    let mut budget = WriteBudget::new(Arc::clone(&clock) as Arc<dyn CapClock>);

    // Corrupt file is renamed aside and storage starts empty.
    assert_eq!(store.get("k").unwrap(), None);
    assert_eq!(store.corrupt_recoveries(), 1);
    assert!(state_dir.join("storage.json.corrupt").exists());

    // Value over 512 KiB refused.
    let too_big = "x".repeat(CAP_VALUE_MAX_BYTES + 1);
    assert_eq!(
        store.set("big", &too_big, &mut budget).unwrap_err().code,
        error_code::QUOTA
    );

    // Total over STORAGE_BYTES (1 MiB) refused without altering existing file.
    let half = "a".repeat(500 * 1024);
    store.set("k1", &half, &mut budget).unwrap();
    store.set("k2", &half, &mut budget).unwrap();
    assert_eq!(
        store
            .set("k3", &"b".repeat(100 * 1024), &mut budget)
            .unwrap_err()
            .code,
        error_code::QUOTA
    );
    assert_eq!(store.get("k3").unwrap(), None);

    // Rolling 1-minute write budget: exhaust 64 MiB then advance clock by 60 s.
    let mut tight = WriteBudget::with_cap(Arc::clone(&clock) as Arc<dyn CapClock>, 1024);
    tight.try_charge(1000).unwrap();
    assert_eq!(tight.try_charge(100).unwrap_err().code, error_code::BUSY);
    clock.advance(60_000);
    tight.try_charge(100).unwrap();
    assert_eq!(CAP_WRITE_BYTES_PER_MIN, 64 * 1024 * 1024);
}

#[test]
fn cache_lru_eviction_corrupt_index_and_clear() {
    let scratch = Scratch::new("cap", "cache");
    let state_dir = scratch.path().join("state");
    let mut budget = WriteBudget::new(FakeClock::new());
    let mut cache = CacheStore::with_cap(&state_dir, 10);

    cache.set("a", "1111", &mut budget).unwrap();
    cache.set("b", "2222", &mut budget).unwrap();
    cache.set("c", "33", &mut budget).unwrap();
    // Touch "a" so "b" becomes least recently used.
    assert_eq!(cache.get("a").unwrap().as_deref(), Some("1111"));
    // Insert 4 bytes: must evict "b", keeping "a" and "c".
    cache.set("d", "4444", &mut budget).unwrap();
    assert_eq!(cache.get("b").unwrap(), None);
    assert_eq!(cache.get("a").unwrap().as_deref(), Some("1111"));
    assert_eq!(cache.get("c").unwrap().as_deref(), Some("33"));
    assert_eq!(cache.get("d").unwrap().as_deref(), Some("4444"));

    // Over 512 KiB refused.
    assert_eq!(
        cache
            .set("big", &"x".repeat(CAP_VALUE_MAX_BYTES + 1), &mut budget)
            .unwrap_err()
            .code,
        error_code::QUOTA
    );

    cache.clear();
    assert_eq!(cache.get("a").unwrap(), None);

    // Corrupt index empties cache and counts once.
    fs::create_dir_all(state_dir.join("cache")).unwrap();
    fs::write(state_dir.join("cache/cache.index"), b"bad").unwrap();
    let mut fresh = CacheStore::new(&state_dir);
    assert_eq!(fresh.get("a").unwrap(), None);
    assert_eq!(fresh.corrupt_resets(), 1);
}

#[test]
fn image_sniff_accepts_png_gif_jpeg_and_rejects_mismatches() {
    let scratch = Scratch::new("cap", "sniff");
    let png = scratch.path().join("a.png");
    fs::write(&png, b"\x89PNG\r\n\x1a\n12345678").unwrap();
    assert_eq!(check_image_file(&png, true), Ok(ImageKind::Png));

    let gif = scratch.path().join("a.GIF");
    fs::write(&gif, b"GIF89a1234567890").unwrap();
    assert_eq!(check_image_file(&gif, true), Ok(ImageKind::Gif));

    let jpg = scratch.path().join("a.jpeg");
    fs::write(&jpg, [0xFF, 0xD8, 0xFF, 0xE0, 0, 0]).unwrap();
    assert_eq!(check_image_file(&jpg, true), Ok(ImageKind::Jpeg));

    // GIF bytes named .png -> allowed without ext check, refused with ext check.
    let mismatch = scratch.path().join("fake.png");
    fs::write(&mismatch, b"GIF89a1234567890").unwrap();
    assert_eq!(check_image_file(&mismatch, false), Ok(ImageKind::Gif));
    assert_eq!(
        check_image_file(&mismatch, true),
        Err(ImageCheckError::Invalid)
    );

    // Script file refused.
    let script = scratch.path().join("evil.command");
    fs::write(&script, b"#!/bin/sh\nwhoami\n").unwrap();
    assert_eq!(
        check_image_file(&script, true),
        Err(ImageCheckError::Invalid)
    );

    // Missing file -> NotFound.
    assert_eq!(
        check_image_file(&scratch.path().join("missing.png"), false),
        Err(ImageCheckError::NotFound)
    );

    // HEIC/HEIF brands and TIFF byte orders match under ImageFormats::ALL and stay rejected under WEB.
    for brand in [b"heic", b"heix", b"mif1", b"msf1"] {
        let mut bytes = [0u8; 16];
        bytes[4..8].copy_from_slice(b"ftyp");
        bytes[8..12].copy_from_slice(brand);
        assert_eq!(sniff_image_bytes(&bytes), None);
        assert_eq!(
            sniff_image_bytes_in(&bytes, ImageFormats::ALL),
            Some(ImageKind::Heic)
        );
    }
    assert_eq!(
        sniff_image_bytes_in(b"\x00\x00\x00\x18ftypmp42", ImageFormats::ALL),
        None
    );
    assert_eq!(sniff_image_bytes(b"II*\0rest"), None);
    assert_eq!(sniff_image_bytes(b"MM\0*rest"), None);
    assert_eq!(
        sniff_image_bytes_in(b"II*\0rest", ImageFormats::ALL),
        Some(ImageKind::Tiff)
    );
    assert_eq!(
        sniff_image_bytes_in(b"MM\0*rest", ImageFormats::ALL),
        Some(ImageKind::Tiff)
    );
    assert_eq!(sniff_image_bytes_in(b"short", ImageFormats::ALL), None);

    let heic = scratch.path().join("shot.heic");
    fs::write(&heic, b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00").unwrap();
    assert_eq!(
        check_image_file(&heic, false),
        Err(ImageCheckError::Invalid)
    );
    assert_eq!(
        check_image_file_with(&heic, ImageFormats::ALL, 64, true),
        Ok(ImageKind::Heic)
    );
    assert_eq!(
        check_image_file_with(&heic, ImageFormats::ALL, 4, false),
        Err(ImageCheckError::Invalid)
    );
}

struct StubFetch;

impl Fetch for StubFetch {
    fn fetch(
        &self,
        _plugin_id: &str,
        req: FetchRequest,
        _declared_hosts: &[String],
    ) -> Result<FetchResponse, CapError> {
        Ok(FetchResponse {
            status: 200,
            url: req.url,
            headers: vec![["content-type".to_owned(), "image/gif".to_owned()]],
            body: b"GIF89a-fake".to_vec(),
        })
    }

    fn transfer(
        &self,
        _plugin_id: &str,
        req: NetTransferParams,
        declared_hosts: &[String],
    ) -> Result<NetTransferResult, CapError> {
        let host = req
            .url
            .strip_prefix("https://")
            .and_then(|rest| rest.split(['/', '?', ':']).next())
            .unwrap_or("");
        if !declared_hosts.iter().any(|h| h == host) {
            return Err(CapError::denied("host not declared"));
        }
        let stopped = req.max_ms < 50;
        let transferred = if stopped { req.bytes / 2 } else { req.bytes };
        let server_timing = (req.direction == NetTransferDirection::Upload)
            .then(|| "cfRequestDuration;dur=1.5".to_owned());
        Ok(NetTransferResult {
            status: 200,
            bytes: transferred,
            first_byte_ms: 4.5,
            total_ms: 24.5,
            stopped_at_max_ms: stopped,
            server_timing,
        })
    }
}

#[test]
fn dispatcher_round_trips_storage_files_and_save_to_and_restricts_local_net() {
    let scratch = Scratch::new("cap", "dispatcher");
    let dispatcher = CapDispatcher::new(Arc::new(StubFetch));
    let policy = PluginCapPolicy {
        id: "acme/gif".to_owned(),
        channel: ChannelKind::Box,
        declared_hosts: vec!["api.example.com".to_owned()],
        local_network: LocalNetworkPolicy::default(),
        system_permissions: std::collections::HashSet::new(),
        data_permissions: std::collections::HashSet::new(),
        allow_measure: false,
        data_dir: scratch.path().join("data"),
        state_dir: scratch.path().join("state"),
    };
    dispatcher.register_plugin(policy);

    #[cfg(feature = "test-hooks")]
    {
        assert_eq!(dispatcher.lane_spawns(), 0);
        assert_eq!(dispatcher.fetch_spawns(), 0);
    }

    let (tx, rx) = mpsc::channel();
    let sink = Arc::new(move |resp| {
        let _ = tx.send(resp);
    });
    dispatcher.handle(
        "acme/gif",
        CapId(1),
        CapMethod::NetFetch,
        Some(
            r#"{"method":"GET","url":"https://api.example.com/a.gif","saveTo":"a.gif"}"#.to_owned(),
        ),
        sink,
    );
    let resp = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(resp.error.is_none(), "{:?}", resp.error);
    assert_eq!(
        fs::read(scratch.path().join("data/a.gif")).unwrap(),
        b"GIF89a-fake"
    );

    // Local channel refuses net.fetch, serves files.write.
    let local_disp = CapDispatcher::new(Arc::new(NoopFetch));
    local_disp.register_plugin(PluginCapPolicy {
        id: "acme/local".to_owned(),
        channel: ChannelKind::Local,
        declared_hosts: Vec::new(),
        local_network: LocalNetworkPolicy::default(),
        system_permissions: std::collections::HashSet::new(),
        data_permissions: std::collections::HashSet::new(),
        allow_measure: false,
        data_dir: scratch.path().join("local-data"),
        state_dir: scratch.path().join("local-state"),
    });
    let (tx2, rx2) = mpsc::channel();
    let sink2 = Arc::new(move |resp| {
        let _ = tx2.send(resp);
    });
    local_disp.handle(
        "acme/local",
        CapId(2),
        CapMethod::NetFetch,
        Some(r#"{"method":"GET","url":"https://api.example.com/"}"#.to_owned()),
        sink2,
    );
    let denied = rx2.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(denied.error.unwrap().code, error_code::DENIED);

    let (tx3, rx3) = mpsc::channel();
    let sink3 = Arc::new(move |resp| {
        let _ = tx3.send(resp);
    });
    let payload = format!(
        r#"{{"path":"hello.txt","body":"{}"}}"#,
        base64::encode(b"world")
    );
    local_disp.handle(
        "acme/local",
        CapId(3),
        CapMethod::FilesWrite,
        Some(payload),
        sink3,
    );
    let wrote = rx3.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(wrote.error.is_none());
    assert_eq!(
        fs::read(scratch.path().join("local-data/hello.txt")).unwrap(),
        b"world"
    );
}

struct EchoBodyFetch;

impl Fetch for EchoBodyFetch {
    fn fetch(
        &self,
        _plugin_id: &str,
        req: FetchRequest,
        _declared_hosts: &[String],
    ) -> Result<FetchResponse, CapError> {
        let len = req.body.map_or(0, |b| b.len());
        Ok(FetchResponse {
            status: 200,
            url: req.url,
            headers: Vec::new(),
            body: len.to_string().into_bytes(),
        })
    }
    fn transfer(
        &self,
        _plugin_id: &str,
        _req: NetTransferParams,
        _declared_hosts: &[String],
    ) -> Result<NetTransferResult, CapError> {
        Err(CapError::denied("not used"))
    }
    fn drop_plugin(&self, _plugin_id: &str) {}
}

#[test]
fn files_read_clamps_chunk_to_eof_while_strict_mode_rejects() {
    use flash_plugin_capabilities::files::FilesStore;
    use flash_plugin_protocol::limits::NET_UPLOAD_BYTES;

    let scratch = Scratch::new("caps", "range-clamp");
    let small_path = scratch.path().join("small.bin");
    let small_data = vec![b'x'; 100];
    fs::write(&small_path, &small_data).unwrap();

    let mut store = FilesStore::new(scratch.path().to_path_buf());
    let got = store
        .read_range("small.bin", Some(0), Some(3 * 1024 * 1024))
        .unwrap();
    assert_eq!(got, small_data);
    assert!(store.read_range("small.bin", Some(101), Some(10)).is_err());
    assert!(
        store
            .read_range_capped("small.bin", Some(0), Some(101), NET_UPLOAD_BYTES, true)
            .is_err()
    );
}

#[test]
fn body_parts_uses_upload_cap_and_positional_attachment_reads() {
    use std::collections::HashMap;
    use std::thread;

    use flash_plugin_capabilities::files::read_file_range_at;
    use flash_plugin_protocol::limits::{CAP_REPLY_BODY_BYTES, NET_UPLOAD_BYTES};

    let scratch = Scratch::new("caps", "range-upload");
    let big_len = CAP_REPLY_BODY_BYTES + 1024;
    let big_path = scratch.path().join("big.bin");
    let mut big_data = vec![0u8; big_len];
    for (i, byte) in big_data.iter_mut().enumerate() {
        *byte = u8::try_from(i % 251).unwrap();
    }
    fs::write(&big_path, &big_data).unwrap();
    let handle = Arc::new(fs::File::open(&big_path).unwrap());

    let full = read_file_range_at(
        &handle,
        big_len as u64,
        Some(0),
        None,
        NET_UPLOAD_BYTES,
        true,
    )
    .unwrap();
    assert_eq!(full.len(), big_len);
    assert_eq!(full[0], big_data[0]);
    assert_eq!(full[big_len - 1], big_data[big_len - 1]);

    let mut threads = Vec::new();
    for worker in 0..4usize {
        let h = Arc::clone(&handle);
        let expected = big_data[worker * 4096..(worker + 1) * 4096].to_vec();
        threads.push(thread::spawn(move || {
            for _ in 0..16 {
                let slice = read_file_range_at(
                    &h,
                    big_len as u64,
                    Some((worker * 4096) as u64),
                    Some(4096),
                    NET_UPLOAD_BYTES,
                    true,
                )
                .unwrap();
                assert_eq!(slice, expected);
            }
        }));
    }
    for t in threads {
        t.join().unwrap();
    }

    let disp = CapDispatcher::new(Arc::new(EchoBodyFetch));
    disp.register_plugin(PluginCapPolicy {
        id: "me/up".to_owned(),
        channel: ChannelKind::Box,
        declared_hosts: vec!["api.example.com".to_owned()],
        local_network: LocalNetworkPolicy::default(),
        system_permissions: std::collections::HashSet::new(),
        data_permissions: std::collections::HashSet::new(),
        allow_measure: false,
        data_dir: scratch.path().join("d"),
        state_dir: scratch.path().join("s"),
    });
    let mut atts = HashMap::new();
    atts.insert("att:1".to_owned(), handle);
    disp.register_attachments("me/up", atts);

    let (tx, rx) = mpsc::channel();
    disp.handle(
        "me/up",
        CapId(10),
        CapMethod::NetFetch,
        Some(
            r#"{"method":"POST","url":"https://api.example.com/up","bodyParts":[{"text":"HDR:"},{"file":"att:1"}]}"#
                .to_owned(),
        ),
        Arc::new(move |resp| {
            let _ = tx.send(resp);
        }),
    );
    let resp = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(resp.error.is_none(), "unexpected error: {:?}", resp.error);
    let body_b64 = resp.result.unwrap()["body"].as_str().unwrap().to_owned();
    let decoded = String::from_utf8(base64::decode(&body_b64).unwrap()).unwrap();
    assert_eq!(decoded, (4 + big_len).to_string());
}

#[test]
fn net_transfer_requires_measure_and_enforces_minute_budget_with_clock() {
    let scratch = Scratch::new("cap", "transfer-budget");
    let clock = FakeClock::new();
    let disp =
        CapDispatcher::with_clock(Arc::new(StubFetch), Arc::clone(&clock) as Arc<dyn CapClock>);
    disp.register_plugin(PluginCapPolicy {
        id: "acme/no-measure".to_owned(),
        channel: ChannelKind::Local,
        declared_hosts: vec!["speed.example".to_owned()],
        local_network: LocalNetworkPolicy::default(),
        system_permissions: std::collections::HashSet::new(),
        data_permissions: std::collections::HashSet::new(),
        allow_measure: false,
        data_dir: scratch.path().join("nm-d"),
        state_dir: scratch.path().join("nm-s"),
    });
    disp.register_plugin(PluginCapPolicy {
        id: "acme/speed".to_owned(),
        channel: ChannelKind::Local,
        declared_hosts: vec!["speed.example".to_owned()],
        local_network: LocalNetworkPolicy::default(),
        system_permissions: std::collections::HashSet::new(),
        data_permissions: std::collections::HashSet::new(),
        allow_measure: true,
        data_dir: scratch.path().join("sp-d"),
        state_dir: scratch.path().join("sp-s"),
    });

    let call = |plugin: &str, id: u64, params: String| {
        let (tx, rx) = mpsc::channel();
        disp.handle(
            plugin,
            CapId(id),
            CapMethod::NetTransfer,
            Some(params),
            Arc::new(move |resp| {
                let _ = tx.send(resp);
            }),
        );
        rx.recv_timeout(Duration::from_secs(2)).unwrap()
    };

    // Missing permissions.measure is denied.
    let denied = call(
        "acme/no-measure",
        1,
        r#"{"url":"https://speed.example/__down","direction":"download","bytes":1000,"maxMs":2000}"#
            .to_owned(),
    );
    assert_eq!(denied.error.unwrap().code, error_code::DENIED);

    // Per-call cap > TRANSFER_BYTES_MAX is refused with QUOTA.
    let over_cap = call(
        "acme/speed",
        2,
        format!(
            r#"{{"url":"https://speed.example/__down","direction":"download","bytes":{},"maxMs":2000}}"#,
            TRANSFER_BYTES_MAX + 1
        ),
    );
    assert_eq!(over_cap.error.unwrap().code, error_code::QUOTA);

    // 10 * 100 MB = 1 GB consumes the entire 60s window; next request hits QUOTA.
    for i in 0..10_u64 {
        let ok = call(
            "acme/speed",
            10 + i,
            format!(
                r#"{{"url":"https://speed.example/__down","direction":"download","bytes":{TRANSFER_BYTES_MAX},"maxMs":2000}}"#
            ),
        );
        assert!(ok.error.is_none(), "call {i} failed: {:?}", ok.error);
    }
    let over_min = call(
        "acme/speed",
        21,
        r#"{"url":"https://speed.example/__down","direction":"download","bytes":1,"maxMs":2000}"#
            .to_owned(),
    );
    assert_eq!(over_min.error.unwrap().code, error_code::QUOTA);

    // Advance injected clock by 60_000 ms; window slides clean and next request succeeds.
    clock.advance(60_000);
    let recovered = call(
        "acme/speed",
        22,
        r#"{"url":"https://speed.example/__up","direction":"upload","bytes":100000,"maxMs":2000}"#
            .to_owned(),
    );
    let val = recovered.result.unwrap();
    assert_eq!(val["status"], 200);
    assert_eq!(val["bytes"], 100_000);
    assert_eq!(val["serverTiming"], "cfRequestDuration;dur=1.5");
}

struct FailingCountedFetch {
    billed_per_call: u64,
}

impl Fetch for FailingCountedFetch {
    fn fetch(
        &self,
        _plugin_id: &str,
        _req: FetchRequest,
        _declared_hosts: &[String],
    ) -> Result<FetchResponse, CapError> {
        Err(CapError::denied("not used"))
    }

    fn transfer(
        &self,
        _plugin_id: &str,
        _req: NetTransferParams,
        _declared_hosts: &[String],
    ) -> Result<NetTransferResult, CapError> {
        Err(CapError::network("reset"))
    }

    fn transfer_counted(
        &self,
        _plugin_id: &str,
        _req: NetTransferParams,
        _declared_hosts: &[String],
        billed_bytes: &AtomicU64,
    ) -> Result<NetTransferResult, CapError> {
        billed_bytes.store(self.billed_per_call, Ordering::Release);
        Err(CapError::quota("transfer response exceeds limit"))
    }
}

#[test]
fn transfer_budget_rejects_zero_at_cap_and_charges_failed_transfers() {
    use flash_plugin_capabilities::transfer::TransferBudget;

    // 1. TransferBudget::reserve(0) is rejected once used + reserved >= cap_bytes.
    let clock = FakeClock::new();
    let mut budget = TransferBudget::with_cap(Arc::clone(&clock) as Arc<dyn CapClock>, 1000);
    let r = budget.reserve(1000).unwrap();
    assert_eq!(budget.reserve(0).unwrap_err().code, error_code::QUOTA);
    budget.finish(r, 1000);
    assert_eq!(budget.reserve(0).unwrap_err().code, error_code::QUOTA);
    clock.advance(60_000);
    assert_eq!(budget.reserve(0).unwrap(), 0);

    // 2. Failed/oversized transfers still bill actual transferred bytes to the minute budget.
    let scratch = Scratch::new("cap", "transfer-failed-bill");
    let clock2 = FakeClock::new();
    let disp = CapDispatcher::with_clock(
        Arc::new(FailingCountedFetch {
            billed_per_call: TRANSFER_BYTES_MAX,
        }),
        Arc::clone(&clock2) as Arc<dyn CapClock>,
    );
    disp.register_plugin(PluginCapPolicy {
        id: "acme/fail-bill".to_owned(),
        channel: ChannelKind::Local,
        declared_hosts: vec!["speed.example".to_owned()],
        local_network: LocalNetworkPolicy::default(),
        system_permissions: std::collections::HashSet::new(),
        data_permissions: std::collections::HashSet::new(),
        allow_measure: true,
        data_dir: scratch.path().join("d"),
        state_dir: scratch.path().join("s"),
    });

    let call = |id: u64, bytes: u64| {
        let (tx, rx) = mpsc::channel();
        disp.handle(
            "acme/fail-bill",
            CapId(id),
            CapMethod::NetTransfer,
            Some(format!(
                r#"{{"url":"https://speed.example/__down","direction":"download","bytes":{bytes},"maxMs":2000}}"#
            )),
            Arc::new(move |resp| {
                let _ = tx.send(resp);
            }),
        );
        rx.recv_timeout(Duration::from_secs(2)).unwrap()
    };

    // 10 failed transfers each billing 100 MB exhaust the 1 GB minute cap.
    for i in 0..10_u64 {
        let resp = call(i + 1, 1);
        let err = resp.error.unwrap();
        assert_eq!(err.code, error_code::QUOTA);
        assert_eq!(err.message, "transfer response exceeds limit");
    }

    // Even a 0-byte probe is now rejected by the exhausted minute budget.
    let blocked = call(99, 0);
    let err = blocked.error.unwrap();
    assert_eq!(err.code, error_code::QUOTA);
    assert_eq!(err.message, "transfer minute byte budget exceeded");
}

struct ScopeRecordingFetch;

impl Fetch for ScopeRecordingFetch {
    fn fetch(
        &self,
        _plugin_id: &str,
        req: FetchRequest,
        _declared_hosts: &[String],
    ) -> Result<FetchResponse, CapError> {
        Ok(FetchResponse {
            status: 200,
            url: req.url,
            headers: Vec::new(),
            body: b"public".to_vec(),
        })
    }

    fn fetch_local(
        &self,
        _plugin_id: &str,
        scope: LocalTargetScope,
        req: FetchRequest,
        _declared_endpoints: &[String],
    ) -> Result<FetchResponse, CapError> {
        let tag = match scope {
            LocalTargetScope::Loopback => b"loopback".as_slice(),
            LocalTargetScope::Lan => b"lan".as_slice(),
        };
        Ok(FetchResponse {
            status: 200,
            url: req.url,
            headers: Vec::new(),
            body: tag.to_vec(),
        })
    }

    fn fetch_local_stream(
        &self,
        _plugin_id: &str,
        scope: LocalTargetScope,
        req: FetchStreamRequest,
        _declared_endpoints: &[String],
        open_body: BodyOpener<'_>,
    ) -> Result<FetchResponse, CapError> {
        let mut reader = open_body()?;
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut reader, &mut buf)
            .map_err(|_| CapError::internal("read failed"))?;
        let tag = match scope {
            LocalTargetScope::Loopback => "loopback-stream",
            LocalTargetScope::Lan => "lan-stream",
        };
        Ok(FetchResponse {
            status: 200,
            url: req.url,
            headers: Vec::new(),
            body: format!("{tag}:{}", buf.len()).into_bytes(),
        })
    }

    fn transfer(
        &self,
        _plugin_id: &str,
        _req: NetTransferParams,
        _declared_hosts: &[String],
    ) -> Result<NetTransferResult, CapError> {
        Err(CapError::denied("unused"))
    }
}

#[test]
fn dispatcher_routes_local_network_by_scope_and_streams_body_parts() {
    let scratch = Scratch::new("cap", "local-routing");
    let data_dir = scratch.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(data_dir.join("chunk.bin"), vec![b'a'; 600 * 1024]).unwrap();

    let disp = CapDispatcher::new(Arc::new(ScopeRecordingFetch));
    disp.register_plugin(PluginCapPolicy {
        id: "me/local".to_owned(),
        channel: ChannelKind::Box,
        declared_hosts: vec!["api.example.com".to_owned()],
        local_network: LocalNetworkPolicy {
            loopback: vec!["127.0.0.1:11434".to_owned()],
            lan: vec!["192.168.1.50:8123".to_owned()],
        },
        system_permissions: std::collections::HashSet::new(),
        data_permissions: std::collections::HashSet::new(),
        allow_measure: false,
        data_dir,
        state_dir: scratch.path().join("state"),
    });

    let call = |id: u64, params: &str| {
        let (tx, rx) = mpsc::channel();
        disp.handle(
            "me/local",
            CapId(id),
            CapMethod::NetFetch,
            Some(params.to_owned()),
            Arc::new(move |resp| {
                let _ = tx.send(resp);
            }),
        );
        let resp = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(resp.error.is_none(), "{:?}", resp.error);
        let b64 = resp.result.unwrap()["body"].as_str().unwrap().to_owned();
        String::from_utf8(base64::decode(&b64).unwrap()).unwrap()
    };

    assert_eq!(
        call(
            1,
            r#"{"method":"GET","url":"http://127.0.0.1:11434/api/tags"}"#
        ),
        "loopback"
    );
    assert_eq!(
        call(
            2,
            r#"{"method":"GET","url":"http://192.168.1.50:8123/api/states"}"#
        ),
        "lan"
    );
    assert_eq!(
        call(3, r#"{"method":"GET","url":"https://api.example.com/v1"}"#),
        "public"
    );
    assert_eq!(
        call(
            4,
            r#"{"method":"POST","url":"http://127.0.0.1:11434/api/blobs","bodyParts":[{"text":"H:"},{"file":"chunk.bin"}]}"#
        ),
        format!("loopback-stream:{}", 2 + 600 * 1024)
    );
}

#[test]
fn stop_plugin_keeps_policy_for_idle_respawn_and_unregister_removes_it() {
    let scratch = Scratch::new("cap", "stop-respawn");
    let disp = CapDispatcher::new(Arc::new(NoopFetch));
    disp.register_plugin(PluginCapPolicy {
        id: "flash/speed-test".to_owned(),
        channel: ChannelKind::Local,
        declared_hosts: Vec::new(),
        local_network: LocalNetworkPolicy::default(),
        system_permissions: std::collections::HashSet::new(),
        data_permissions: std::collections::HashSet::new(),
        allow_measure: false,
        data_dir: scratch.path().join("data"),
        state_dir: scratch.path().join("state"),
    });

    let call = |id: u64, method: CapMethod, params: &str| {
        let (tx, rx) = mpsc::channel();
        disp.handle(
            "flash/speed-test",
            CapId(id),
            method,
            Some(params.to_owned()),
            Arc::new(move |resp| {
                let _ = tx.send(resp);
            }),
        );
        rx.recv_timeout(Duration::from_secs(2)).unwrap()
    };

    let set_resp = call(
        1,
        CapMethod::StorageSet,
        r#"{"key":"lastResult","value":"420"}"#,
    );
    assert!(set_resp.error.is_none(), "{:?}", set_resp.error);

    // Idle-stop tears down active state/pools but preserves the plugin's registered policy.
    disp.stop_plugin("flash/speed-test");

    let get_resp = call(2, CapMethod::StorageGet, r#"{"key":"lastResult"}"#);
    assert!(get_resp.error.is_none(), "{:?}", get_resp.error);
    assert_eq!(get_resp.result.unwrap()["value"], "420");

    // Permanent unregister removes the policy so subsequent requests are denied.
    disp.unregister_plugin("flash/speed-test");

    let denied = call(3, CapMethod::StorageGet, r#"{"key":"lastResult"}"#);
    let err = denied.error.expect("expected denied after unregister");
    assert_eq!(err.code, error_code::DENIED);
    assert_eq!(err.message, "plugin not registered");
}
