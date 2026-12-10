//! End-to-end Core and unit tests for Pack-16E (Batch 2d):
//! #12 App Shortcut Cheatsheet (`Scope::ShortcutCheatsheet`) and
//! #10 2FA / OTP (`Scope::Otp` with RFC 6238 TOTP and verification code extractor).

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use flash_store::rusqlite::{Connection, params};

use crate::ClipKind;
use crate::abi::{
    MENU_ITEM_FLAG_CHECKED, MENU_ITEM_FLAG_DISABLED, MENU_ITEM_FLAG_SUBMENU, MENU_ITEM_NO_PARENT,
    Pick, Scope,
};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::cloud::{HostServices, HostStatus, SecretReadResult};
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::ErrorKind;
use crate::plugins::clipboard::ClipItem;
use crate::plugins::menu_items::MenuItemRecord;
use crate::plugins::otp::extract::{extract_otp_codes, read_messages_db_otps};
use crate::plugins::otp::totp::{
    OtpAlgorithm, OtpError, OtpUri, decode_base32, format_code_display, generate_totp,
};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

struct MemoryKeychain {
    secrets: Mutex<HashMap<String, Vec<u8>>>,
    deny_writes: bool,
}

impl MemoryKeychain {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            secrets: Mutex::new(HashMap::new()),
            deny_writes: false,
        })
    }

    fn denying() -> Arc<Self> {
        Arc::new(Self {
            secrets: Mutex::new(HashMap::new()),
            deny_writes: true,
        })
    }

    fn count(&self) -> usize {
        self.secrets.lock().unwrap().len()
    }
}

impl HostServices for MemoryKeychain {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        match self.secrets.lock().unwrap().get(key) {
            Some(bytes) => SecretReadResult::Found(bytes.clone()),
            None => SecretReadResult::NotFound,
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        if self.deny_writes {
            return Err((HostStatus::Denied, -128));
        }
        self.secrets
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.secrets.lock().unwrap().remove(key);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        Ok(String::new())
    }
}

fn pack16e_core(
    name: &str,
    now_ms: i64,
    home: &Path,
    host: Option<Arc<dyn HostServices>>,
    enabled: bool,
) -> (Core, Receiver<Event>, std::path::PathBuf) {
    let dir = temp_dir_in("flash-core-pack16e", name);
    fs::create_dir_all(&dir).unwrap();
    let (tx, rx) = mpsc::channel();
    let tx_lock = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().unwrap().send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.clone(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(now_ms))),
        home_dir: Some(home.to_path_buf()),
        host_services: host,
        menu_items: true,
        pack16_e: enabled,
        ..CoreConfig::default()
    })
    .unwrap();
    (core, rx, dir)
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
        .unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        if let Event::Results(raw) = ev {
            let block = read_block(&raw);
            if block.query_no == q {
                return (block.query_no, block.block_no, block.rows);
            }
        }
    }
    panic!("timed out waiting for block of {scope:?} query {text:?}");
}

#[test]
fn scopes_refused_and_commands_hidden_when_pack16_e_flag_is_off() {
    let home = temp_dir_in("flash-core-pack16e", "flag_off_home");
    fs::create_dir_all(&home).unwrap();
    let (core, rx, _dir) = pack16e_core("flag_off", T0, &home, None, false);

    for scope in [Scope::ShortcutCheatsheet, Scope::Otp] {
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
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidArgument, "{scope:?}");
    }

    let (_q, _b, rows) = search_rows(&core, &rx, Scope::Root, "2fa");
    assert!(
        !rows.iter().any(|r| r.icon_key == "security.otp"),
        "security.otp must be hidden when pack16_e is off"
    );
    let (_q, _b, rows) = search_rows(&core, &rx, Scope::Root, "shortcut cheatsheet");
    assert!(
        !rows
            .iter()
            .any(|r| r.icon_key == "navigation.shortcut_cheatsheet"),
        "navigation.shortcut_cheatsheet must be hidden when pack16_e is off"
    );
}

#[test]
fn rfc_6238_appendix_b_test_vectors_match_sha1_sha256_sha512() {
    // Official RFC 6238 Appendix B seeds:
    let seed_sha1 = b"12345678901234567890";
    let seed_sha256 = b"12345678901234567890123456789012";
    let seed_sha512 = b"1234567890123456789012345678901234567890123456789012345678901234";

    let vectors: &[(u64, &str, &str, &str)] = &[
        (59, "94287082", "46119246", "90693936"),
        (1_111_111_109, "07081804", "68084774", "25091201"),
        (1_111_111_111, "14050471", "67062674", "99943326"),
        (1_234_567_890, "89005924", "91819424", "93441116"),
        (2_000_000_000, "69279037", "90698825", "38618901"),
        (20_000_000_000, "65353130", "77737706", "47863826"),
    ];

    for &(t, sha1_want, sha256_want, sha512_want) in vectors {
        let c1 = generate_totp(seed_sha1, t, 8, 30, OtpAlgorithm::Sha1).unwrap();
        assert_eq!(c1.code, sha1_want, "SHA1 at T={t}");
        assert_eq!(c1.remaining_secs, 30 - (t % 30));

        let c256 = generate_totp(seed_sha256, t, 8, 30, OtpAlgorithm::Sha256).unwrap();
        assert_eq!(c256.code, sha256_want, "SHA256 at T={t}");

        let c512 = generate_totp(seed_sha512, t, 8, 30, OtpAlgorithm::Sha512).unwrap();
        assert_eq!(c512.code, sha512_want, "SHA512 at T={t}");
    }

    assert_eq!(format_code_display("123456"), "123 456");
    assert_eq!(format_code_display("12345678"), "1234 5678");
}

#[test]
fn base32_and_otpauth_uri_parsing_and_debug_redaction() {
    // "12345678901234567890" in RFC 4648 Base32 is GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ.
    let decoded = decode_base32("gezd-gnbv gy3t qojq GEZDGNBVGY3TQOJQ====").unwrap();
    assert_eq!(decoded.as_bytes(), b"12345678901234567890");
    assert_eq!(
        decode_base32("not!valid").unwrap_err(),
        OtpError::InvalidBase32
    );

    let uri = OtpUri::parse(
        "otpauth://totp/GitHub:alice%40example.com?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=GitHub&algorithm=SHA1&digits=6&period=30",
    )
    .unwrap();
    assert_eq!(uri.issuer, "GitHub");
    assert_eq!(uri.label, "alice@example.com");
    assert_eq!(uri.digits, 6);
    assert_eq!(uri.period, 30);
    assert_eq!(uri.algorithm, OtpAlgorithm::Sha1);
    assert_eq!(uri.secret.as_bytes(), b"12345678901234567890");

    // Debug output must never leak the secret bytes.
    let dbg = format!("{uri:?}");
    assert!(!dbg.contains("1234567890"));
    assert!(!dbg.contains("GEZDGNBV"));
    assert!(dbg.contains("***"));

    assert_eq!(
        OtpUri::parse("otpauth://hotp/Test?secret=GEZDGNBV").unwrap_err(),
        OtpError::UnsupportedScheme
    );
    assert_eq!(
        OtpUri::parse("otpauth://totp/Test?issuer=Test").unwrap_err(),
        OtpError::MissingSecret
    );
    assert_eq!(
        OtpUri::parse("otpauth://totp/Test?secret=GEZDGNBV&digits=9").unwrap_err(),
        OtpError::InvalidDigits
    );
}

#[test]
fn totp_roundtrip_stores_seed_only_in_keychain_never_plaintext_on_disk() {
    let home = temp_dir_in("flash-core-pack16e", "totp_roundtrip_home");
    fs::create_dir_all(&home).unwrap();
    let keychain = MemoryKeychain::new();
    // T = 59s -> RFC 6238 6-digit SHA1 for seed "12345678901234567890" is last 6 digits of 94287082 = "287082".
    let (core, rx, dir) = pack16e_core(
        "totp_roundtrip",
        59_000,
        &home,
        Some(Arc::clone(&keychain) as Arc<dyn HostServices>),
        true,
    );

    let uri = "otpauth://totp/GitHub:alice@example.com?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=GitHub&digits=6&period=30";
    let (q, b, rows) = search_rows(&core, &rx, Scope::Otp, uri);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].title.contains("Add 2FA Account"));
    assert!(rows[0].title.contains("GitHub"));
    assert!(
        !rows[0].title.contains("GEZDGNBV") && !rows[0].subtitle.contains("GEZDGNBV"),
        "secret must never appear in row text"
    );

    let add_action = core.activate(q, b, 0, Pick::Primary).unwrap();
    assert!(matches!(add_action, Action::ShowMessage(msg) if msg.contains("Added 2FA account")));
    assert_eq!(keychain.count(), 1);

    // Inspect accounts.json on disk: must exist and contain ZERO secret material!
    let json_text = fs::read_to_string(dir.join("otp").join("accounts.json")).unwrap();
    assert!(json_text.contains("GitHub"));
    assert!(json_text.contains("otp."));
    assert!(!json_text.contains("GEZDGNBV"));
    assert!(!json_text.contains("1234567890"));

    // Search Scope::Otp: live TOTP row shows "287 082 (1s)".
    let (q2, b2, rows2) = search_rows(&core, &rx, Scope::Otp, "github");
    assert_eq!(rows2.len(), 1);
    assert_eq!(rows2[0].title, "GitHub");
    assert_eq!(rows2[0].subtitle, "alice@example.com");
    assert_eq!(rows2[0].accessory, "287 082 (1s)");

    // Primary copies concealed; Alternate pastes result.
    assert_eq!(
        core.activate(q2, b2, 0, Pick::Primary).unwrap(),
        Action::CopyConcealed("287082".to_owned())
    );
    assert_eq!(
        core.activate(q2, b2, 0, Pick::Alternate).unwrap(),
        Action::PasteResult("287082".to_owned())
    );

    // Leaving scope wipes RAM cache; reopening reloads cleanly from HostServices.
    core.scope_left(Scope::Otp).unwrap();
    let (q3, b3, rows3) = search_rows(&core, &rx, Scope::Otp, "");
    assert_eq!(rows3.len(), 1);
    assert_eq!(rows3[0].accessory, "287 082 (1s)");

    // Action3 deletes account from both HostServices and accounts.json.
    let del_action = core.activate(q3, b3, 0, Pick::Action3).unwrap();
    assert!(matches!(del_action, Action::ShowMessage(msg) if msg.contains("Deleted 2FA account")));
    assert_eq!(keychain.count(), 0);
    let (_q4, _b4, rows4) = search_rows(&core, &rx, Scope::Otp, "");
    assert_eq!(rows4.len(), 1);
    assert_eq!(rows4[0].title, "No 2FA Accounts");
}

#[test]
fn totp_refuses_saving_when_keychain_unavailable_or_denied() {
    let home = temp_dir_in("flash-core-pack16e", "totp_no_keychain_home");
    fs::create_dir_all(&home).unwrap();
    let uri = "otpauth://totp/Bank:me?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

    // Case 1: host_services is None.
    let (core, rx, dir) = pack16e_core("totp_no_host", 59_000, &home, None, true);
    let (q, b, _) = search_rows(&core, &rx, Scope::Otp, uri);
    let act = core.activate(q, b, 0, Pick::Primary).unwrap();
    assert!(matches!(act, Action::ShowMessage(msg) if msg.contains("Could not save 2FA secret")));
    assert!(!dir.join("otp").join("accounts.json").exists());

    // Case 2: host_services denies write.
    let denied = MemoryKeychain::denying();
    let (core2, rx2, dir2) = pack16e_core(
        "totp_denied_host",
        59_000,
        &home,
        Some(denied as Arc<dyn HostServices>),
        true,
    );
    let (q2, b2, _) = search_rows(&core2, &rx2, Scope::Otp, uri);
    let act2 = core2.activate(q2, b2, 0, Pick::Primary).unwrap();
    assert!(matches!(act2, Action::ShowMessage(msg) if msg.contains("denied")));
    assert!(!dir2.join("otp").join("accounts.json").exists());
}

#[test]
fn otp_extractor_handles_clipboard_sentences_and_readonly_messages_db() {
    // Pure extractor cases:
    assert_eq!(extract_otp_codes("482910")[0].code, "482910");
    assert_eq!(extract_otp_codes("482 910")[0].code, "482910");
    assert_eq!(
        extract_otp_codes("Your GitHub verification code is 918273.")[0].code,
        "918273"
    );
    assert_eq!(
        extract_otp_codes("G-554433 is your Google verification code.")[0].code,
        "554433"
    );
    assert_eq!(
        extract_otp_codes("Banka doğrulama kodunuz: 741 852")[0].code,
        "741852"
    );
    assert_eq!(extract_otp_codes("Copyright 2026 Flash Inc.").len(), 0);
    assert_eq!(extract_otp_codes("Total cost is $1299 for order").len(), 0);
    assert_eq!(extract_otp_codes("Call +1-555-0199 anytime").len(), 0);

    // Read-only Messages chat.db fixture test:
    let home = temp_dir_in("flash-core-pack16e", "messages_db_home");
    let msg_dir = home.join("Library").join("Messages");
    fs::create_dir_all(&msg_dir).unwrap();
    let db_path = msg_dir.join("chat.db");
    let now_unix_secs: i64 = 1_750_000_000;
    let apple_now_nanos: i64 = (now_unix_secs - 978_307_200) * 1_000_000_000;
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE handle (ROWID INTEGER PRIMARY KEY, id TEXT);
             CREATE TABLE message (ROWID INTEGER PRIMARY KEY, text TEXT, handle_id INTEGER, is_from_me INTEGER, date INTEGER);",
        )
        .unwrap();
        conn.execute("INSERT INTO handle (ROWID, id) VALUES (1, 'GitHub')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO message (text, handle_id, is_from_me, date) VALUES (?1, 1, 0, ?2)",
            params![
                "Your verification code is 604921",
                apple_now_nanos - 30_000_000_000_i64
            ],
        )
        .unwrap();
        // Outgoing message (is_from_me = 1) must be ignored.
        conn.execute(
            "INSERT INTO message (text, handle_id, is_from_me, date) VALUES (?1, 1, 1, ?2)",
            params!["My code is 111222", apple_now_nanos - 10_000_000_000_i64],
        )
        .unwrap();
        // Old message (2 hours ago) must be ignored.
        conn.execute(
            "INSERT INTO message (text, handle_id, is_from_me, date) VALUES (?1, 1, 0, ?2)",
            params!["Old code 999888", apple_now_nanos - 7_200_000_000_000_i64],
        )
        .unwrap();
    }

    let extracted = read_messages_db_otps(&db_path, now_unix_secs * 1000, 900);
    assert_eq!(extracted.len(), 1);
    assert_eq!(extracted[0].code, "604921");
    assert_eq!(extracted[0].source_label, "GitHub");

    // Missing file silently returns empty.
    assert_eq!(
        read_messages_db_otps(&home.join("missing.db"), now_unix_secs * 1000, 900).len(),
        0
    );

    // End-to-end Core clipboard OTP extraction in Scope::Otp.
    let (core, rx, _dir) = pack16e_core("clip_otp", now_unix_secs * 1000, &home, None, true);
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Text,
        text: "Login security code: 314159",
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[],
        source_app: "",
    })
    .unwrap();
    let (q, b, rows) = search_rows(&core, &rx, Scope::Otp, "");
    let clip_idx = rows
        .iter()
        .position(|r| r.title == "314 159")
        .expect("clipboard OTP row must appear");
    assert_eq!(
        core.activate(q, b, u32::try_from(clip_idx).unwrap(), Pick::Primary)
            .unwrap(),
        Action::CopyConcealed("314159".to_owned())
    );
}

#[test]
fn shortcut_cheatsheet_filters_groups_matches_aliases_and_activates() {
    let home = temp_dir_in("flash-core-pack16e", "cheatsheet_home");
    fs::create_dir_all(&home).unwrap();
    let (core, rx, _dir) = pack16e_core("cheatsheet", T0, &home, None, true);

    let records = vec![
        MenuItemRecord {
            token: "m.0".to_owned(),
            title: "File".to_owned(),
            shortcut: String::new(),
            parent: MENU_ITEM_NO_PARENT,
            flags: MENU_ITEM_FLAG_SUBMENU,
        },
        MenuItemRecord {
            token: "m.1".to_owned(),
            title: "Save".to_owned(),
            shortcut: "\u{2318}S".to_owned(),
            parent: 0,
            flags: 0,
        },
        MenuItemRecord {
            token: "m.2".to_owned(),
            title: "Print...".to_owned(),
            shortcut: String::new(),
            parent: 0,
            flags: 0,
        },
        MenuItemRecord {
            token: "m.3".to_owned(),
            title: "Revert".to_owned(),
            shortcut: "\u{2318}R".to_owned(),
            parent: 0,
            flags: MENU_ITEM_FLAG_DISABLED,
        },
        MenuItemRecord {
            token: "m.4".to_owned(),
            title: "View".to_owned(),
            shortcut: String::new(),
            parent: MENU_ITEM_NO_PARENT,
            flags: MENU_ITEM_FLAG_SUBMENU,
        },
        MenuItemRecord {
            token: "m.5".to_owned(),
            title: "Command Palette".to_owned(),
            shortcut: "\u{21e7}\u{2318}P".to_owned(),
            parent: 4,
            flags: MENU_ITEM_FLAG_CHECKED,
        },
    ];

    core.set_menu_items("com.example.editor".to_owned(), records)
        .unwrap();

    // Empty query lists only enabled leaf items with shortcuts in menu order.
    let (q, b, rows) = search_rows(&core, &rx, Scope::ShortcutCheatsheet, "");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Save");
    assert_eq!(rows[0].subtitle, "File");
    assert_eq!(rows[0].accessory, "\u{2318}S");
    assert_eq!(rows[1].title, "Command Palette");
    assert_eq!(rows[1].subtitle, "View");
    assert_eq!(rows[1].accessory, "\u{2713} \u{21e7}\u{2318}P");

    // Primary runs menu item; Alternate copies shortcut text.
    assert_eq!(
        core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::PressMenuItem("m.1".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 1, Pick::Alternate).unwrap(),
        Action::CopyText("\u{21e7}\u{2318}P".to_owned())
    );

    // Search by human-readable modifier alias ("shift cmd p").
    let (_q2, _b2, alias_rows) = search_rows(&core, &rx, Scope::ShortcutCheatsheet, "shift cmd p");
    assert_eq!(alias_rows.len(), 1);
    assert_eq!(alias_rows[0].title, "Command Palette");

    // Leaving scope clears snapshot.
    core.scope_left(Scope::ShortcutCheatsheet).unwrap();
    let (_q3, _b3, after_leave) = search_rows(&core, &rx, Scope::ShortcutCheatsheet, "");
    assert_eq!(after_leave.len(), 0);
}
