//! Core integration tests for the `devtools` plugin, UUID and Pick Color commands,
//! `Core::color_picked`, `[devtools]` settings, and privacy (nothing on disk or in logs).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use crate::abi::{Pick, PluginId, RecordKind, Scope, TextSource};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::devtools::password::{PASSWORD_DEFAULT_LEN, PASSWORD_SYMBOLS};
use crate::devtools::random::RANDOM_KEY_LEN;
use crate::error::ErrorKind;
use crate::test_log;
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::{Shown as At, req};
use crate::test_support::records::app;
use crate::test_support::start::{T0, config, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

const TEST_KEY: [u8; RANDOM_KEY_LEN] = [
    0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f,
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
];

fn temp_dir(name: &str) -> PathBuf {
    temp_dir_in("flash-core-devtools", name)
}

struct Fixture {
    core: Core,
    rx: Receiver<Got>,
    dir: PathBuf,
}

fn dev_config(dir: &Path, dev_tools: bool, color_picker: bool) -> (CoreConfig, Receiver<Got>) {
    let (events, rx) = channel_sink();
    let mut cfg = config(dir, Some(events), &Arc::new(CoreClock::fixed(T0)));
    cfg.selected_text = dev_tools;
    cfg.dev_tools = dev_tools;
    cfg.color_picker = color_picker;
    cfg.random_key = dev_tools.then_some(TEST_KEY);
    (cfg, rx)
}

fn start(name: &str, dev_tools: bool, color_picker: bool) -> Fixture {
    let dir = temp_dir(name);
    let (cfg, rx) = dev_config(&dir, dev_tools, color_picker);
    let core = Core::new(cfg).expect("start core");
    Fixture { core, rx, dir }
}

impl Fixture {
    fn search(&self, text: &str) -> (At, Vec<Row>) {
        let n = self.core.search(&req(text)).expect("search");
        let deadline = Instant::now() + EVENT_WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(Got::Results {
                    query_no,
                    block_no,
                    rows,
                    ..
                }) if query_no == n => {
                    return (At { query_no, block_no }, rows);
                }
                Ok(_) => {}
                Err(e) => panic!("no block for query {n} ({text:?}): {e}"),
            }
        }
    }
}

#[test]
fn a_colour_gives_three_pinned_rows() {
    let f = start("color-rows", true, true);
    let (at, rows) = f.search("#f80");
    assert!(rows.len() >= 3);
    assert_eq!(rows[0].plugin, PluginId::DEVTOOLS);
    assert_eq!(rows[0].kind, RecordKind::Color as u16);
    assert_eq!(rows[0].title, "#ff8800");
    assert_eq!(rows[0].subtitle, "Hex");
    assert_eq!(rows[0].icon_key, "color:ff8800ff");

    assert_eq!(rows[1].kind, RecordKind::Color as u16);
    assert_eq!(rows[1].title, "rgb(255, 136, 0)");
    assert_eq!(rows[1].subtitle, "RGB");
    assert_eq!(rows[1].icon_key, "color:ff8800ff");

    assert_eq!(rows[2].kind, RecordKind::Color as u16);
    assert_eq!(rows[2].title, "hsl(32, 100%, 50%)");
    assert_eq!(rows[2].subtitle, "HSL");
    assert_eq!(rows[2].icon_key, "color:ff8800ff");

    assert_eq!(
        f.core
            .activate(at.query_no, at.block_no, 1, Pick::Primary)
            .unwrap(),
        Action::CopyText("rgb(255, 136, 0)".to_owned())
    );
    assert_eq!(
        f.core
            .activate(at.query_no, at.block_no, 0, Pick::Alternate)
            .unwrap(),
        Action::PasteResult("#ff8800".to_owned())
    );
}

#[test]
fn a_hash_query_that_is_no_colour_gives_none() {
    let f = start("bad-hash", true, true);
    for q in ["#12345", "#ggg", "#ff8800 x"] {
        let (_, rows) = f.search(q);
        assert!(
            rows.iter().all(|r| r.kind != RecordKind::Color as u16),
            "unexpected color row for {q}"
        );
    }
}

#[test]
fn a_keyword_with_an_argument_is_exact() {
    let f = start("kw-exact", true, true);
    let (at_dice, rows_dice) = f.search("2d6");
    assert_eq!(rows_dice[0].plugin, PluginId::DEVTOOLS);
    assert_eq!(rows_dice[0].kind, RecordKind::Generator as u16);
    assert!(rows_dice[0].subtitle.starts_with("2d6: "));
    let copied = f
        .core
        .activate(at_dice.query_no, at_dice.block_no, 0, Pick::Primary)
        .unwrap();
    assert_eq!(copied, Action::CopyText(rows_dice[0].title.clone()));

    let (_, rows_rand) = f.search("random 1 6");
    assert_eq!(rows_rand[0].plugin, PluginId::DEVTOOLS);
    assert_eq!(rows_rand[0].subtitle, "Random number from 1 to 6");

    let (_, rows_pw) = f.search("password 32");
    assert_eq!(rows_pw[0].plugin, PluginId::DEVTOOLS);
    assert_eq!(rows_pw[0].title, "Generate Password");
    assert_eq!(
        rows_pw[0].subtitle,
        "32 characters: letters, digits, symbols"
    );
}

#[test]
fn a_bare_keyword_is_a_title_match() {
    let f = start("bare-kw", true, true);
    f.core
        .apps_sync(&[
            app("com.apple.Passwords", "Passwords"),
            app("com.coinbase.app", "Coinbase"),
        ])
        .unwrap();

    // Prefix beats WordStart before a whole word completes.
    let (_, passw_rows) = f.search("passw");
    assert_eq!(passw_rows[0].title, "Passwords");
    assert!(passw_rows.iter().any(|r| r.title == "Generate Password"));

    // Once the user picks Passwords, learned picks beat exactness because devtools never learns.
    let (at_pw, pw_rows) = f.search("password");
    let pw_app_idx = pw_rows
        .iter()
        .position(|r| r.title == "Passwords")
        .expect("Passwords app row");
    f.core
        .activate(
            at_pw.query_no,
            at_pw.block_no,
            u32::try_from(pw_app_idx).unwrap(),
            Pick::Primary,
        )
        .unwrap();
    let (_, pw_rows_after) = f.search("password");
    assert_eq!(pw_rows_after[0].title, "Passwords");

    let (_, coi_rows) = f.search("coi");
    assert_eq!(coi_rows[0].title, "Coinbase");
    assert!(coi_rows.iter().any(|r| r.subtitle == "Flip a Coin"));

    // Bare "random" shows default 1..=100; bare "dice" shows default 1d6.
    let (_, rand_rows) = f.search("random");
    let rand_row = rand_rows
        .iter()
        .find(|r| r.plugin == PluginId::DEVTOOLS)
        .expect("devtools random row");
    assert_eq!(rand_row.subtitle, "Random number from 1 to 100");
    assert_eq!(rand_row.matches, [] as [(u16, u16); 0]);

    let (_, dice_rows) = f.search("dice");
    let dice_row = dice_rows
        .iter()
        .find(|r| r.plugin == PluginId::DEVTOOLS)
        .expect("devtools dice row");
    assert!(dice_row.subtitle.starts_with("1d6: "));
    assert_eq!(dice_row.matches, [] as [(u16, u16); 0]);
}

#[test]
fn the_password_row_holds_no_password_and_activates_concealed_or_paste() {
    let f = start("pw-row", true, true);
    let (at, rows) = f.search("password 24");
    assert_eq!(rows[0].title, "Generate Password");
    assert_eq!(rows[0].subtitle, "24 characters: letters, digits, symbols");

    let primary = f
        .core
        .activate(at.query_no, at.block_no, 0, Pick::Primary)
        .unwrap();
    let Action::CopyConcealed(pw1) = primary else {
        panic!("expected CopyConcealed, got {primary:?}");
    };
    assert_eq!(pw1.len(), 24);
    assert!(pw1.as_bytes().iter().any(|b| PASSWORD_SYMBOLS.contains(b)));

    let alternate = f
        .core
        .activate(at.query_no, at.block_no, 0, Pick::Alternate)
        .unwrap();
    let Action::PasteResult(pw2) = alternate else {
        panic!("expected PasteResult, got {alternate:?}");
    };
    assert_eq!(pw2.len(), 24);
    assert_ne!(pw1, pw2);
}

#[test]
fn devtools_rows_never_learn() {
    let f = start("no-learn", true, true);
    assert_eq!(
        f.core
            .alias_add("c", "devtools:color.hex")
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        f.core
            .hotkey_set("Cmd+Shift+G", "devtools:password")
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        f.core.pin_set("devtools:dice", 0).map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn without_the_bit_no_devtools_rows_or_dev_commands() {
    let f = start("off", false, false);
    for q in ["#f80", "2d6", "random 1 6", "uuid", "pick color"] {
        let (_, rows) = f.search(q);
        assert!(
            rows.iter().all(|r| r.plugin != PluginId::DEVTOOLS),
            "devtools row leaked for {q}"
        );
        assert!(
            rows.iter().all(|r| !matches!(
                r.title.as_str(),
                "Generate UUID" | "Generate UUID v7" | "Pick Color"
            )),
            "dev command leaked for {q}"
        );
    }
    let cmds = f.core.command_list().unwrap();
    let cmds_text = String::from_utf8_lossy(&cmds);
    assert!(!cmds_text.contains("commands:dev.uuid"));
    assert!(!cmds_text.contains("commands:color.pick"));
    assert_eq!(
        f.core.color_picked(0x3B82_F6FF).map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn dev_commands_generate_uuids_and_pick_color() {
    let f = start("dev-cmds", true, true);
    let (at_v4, rows_v4) = f.search("uuid");
    assert_eq!(rows_v4[0].title, "Generate UUID");
    let Action::CopyText(u4) = f
        .core
        .activate(at_v4.query_no, at_v4.block_no, 0, Pick::Primary)
        .unwrap()
    else {
        panic!("expected CopyText for uuid v4");
    };
    assert_eq!(u4.len(), 36);
    assert_eq!(u4.as_bytes()[14], b'4');

    let (at_v7, rows_v7) = f.search("uuid v7");
    assert_eq!(rows_v7[0].title, "Generate UUID v7");
    let Action::CopyText(u7) = f
        .core
        .activate(at_v7.query_no, at_v7.block_no, 0, Pick::Primary)
        .unwrap()
    else {
        panic!("expected CopyText for uuid v7");
    };
    assert_eq!(u7.len(), 36);
    assert_eq!(u7.as_bytes()[14], b'7');
    let prefix_hex = format!("{}{}", &u7[0..8], &u7[9..13]);
    assert_eq!(i64::from_str_radix(&prefix_hex, 16).unwrap(), T0);

    let (at_pick, rows_pick) = f.search("pick color");
    assert_eq!(rows_pick[0].title, "Pick Color");
    assert_eq!(
        f.core
            .activate(at_pick.query_no, at_pick.block_no, 0, Pick::Primary)
            .unwrap(),
        Action::PickColor
    );

    assert_eq!(
        f.core.color_picked(0x3B82_F6FF).unwrap(),
        Action::CopyText("#3b82f6".to_owned())
    );
    assert_eq!(
        f.core.color_picked(0x3B82_F680).unwrap(),
        Action::CopyText("#3b82f680".to_owned())
    );
}

#[test]
fn password_settings_check_their_range_and_apply() {
    let f = start("pw-settings", true, false);
    assert_eq!(
        f.core
            .setting_set("devtools.password_length", "7")
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        f.core
            .setting_set("devtools.password_length", "129")
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    f.core
        .setting_set("devtools.password_length", "32")
        .unwrap();
    f.core
        .setting_set("devtools.password_symbols", "false")
        .unwrap();

    let (at, rows) = f.search("generate password");
    assert_eq!(rows[0].title, "Generate Password");
    assert_eq!(rows[0].subtitle, "32 characters: letters and digits");
    let Action::CopyConcealed(pw) = f
        .core
        .activate(at.query_no, at.block_no, 0, Pick::Primary)
        .unwrap()
    else {
        panic!("expected CopyConcealed");
    };
    assert_eq!(pw.len(), 32);
    assert!(!pw.as_bytes().iter().any(|b| PASSWORD_SYMBOLS.contains(b)));
}

#[test]
fn no_dev_value_reaches_disk_or_logs() {
    let logs = test_log::capture();
    let f = start("privacy", true, true);
    let (at_color, _) = f.search("#a1b2c3");
    let _ = f
        .core
        .activate(at_color.query_no, at_color.block_no, 0, Pick::Primary);
    let (at_pw, _) = f.search("password");
    let Action::CopyConcealed(pw) = f
        .core
        .activate(at_pw.query_no, at_pw.block_no, 0, Pick::Primary)
        .unwrap()
    else {
        panic!("expected password");
    };
    assert_eq!(pw.len(), PASSWORD_DEFAULT_LEN);
    let (at_u4, _) = f.search("uuid");
    let Action::CopyText(uuid) = f
        .core
        .activate(at_u4.query_no, at_u4.block_no, 0, Pick::Primary)
        .unwrap()
    else {
        panic!("expected uuid");
    };
    let _ = f.core.color_picked(0xDEAF_BEEF).unwrap();
    let marker = "dev1b_privacy_sentinel_9911";
    let marker_json = format!(r#"{{"secret":"{marker}"}}"#);
    f.core
        .text_input_set(&marker_json, TextSource::Selection, 0)
        .unwrap();
    for query in ["format json", "encode base64", "url encode", "sha-256"] {
        let mut r = req(query);
        r.scope = Scope::Text;
        let q = f.core.search(&r).unwrap();
        let deadline = Instant::now() + EVENT_WAIT;
        let (block_no, rows) = loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if let Got::Results {
                query_no,
                block_no,
                rows,
                ..
            } = f.rx.recv_timeout(left).unwrap()
                && query_no == q
            {
                break (block_no, rows);
            }
        };
        if !rows.is_empty() {
            let _ = f.core.activate(q, block_no, 0, Pick::Primary);
            let _ = f.core.activate(q, block_no, 0, Pick::Alternate);
        }
    }
    f.core.text_input_clear().unwrap();
    f.core.flush(std::time::Duration::from_secs(5)).unwrap();
    drop(f.core);

    let log_text = logs.all_lines().join("\n");
    assert!(!log_text.contains(&pw), "password leaked to logs");
    assert!(!log_text.contains(&uuid), "uuid leaked to logs");
    assert!(!log_text.contains("a1b2c3"), "color leaked to logs");
    assert!(
        !log_text.contains("deafbeef"),
        "picked color leaked to logs"
    );
    assert!(!log_text.contains(marker), "text marker leaked to logs");

    for entry in walk_files(&f.dir) {
        let bytes = std::fs::read(&entry).unwrap();
        assert!(
            !bytes.windows(pw.len()).any(|w| w == pw.as_bytes()),
            "password leaked to {}",
            entry.display()
        );
        assert!(
            !bytes.windows(TEST_KEY.len()).any(|w| w == TEST_KEY),
            "random key leaked to {}",
            entry.display()
        );
        assert!(
            !bytes.windows(uuid.len()).any(|w| w == uuid.as_bytes()),
            "uuid leaked to {}",
            entry.display()
        );
        assert!(
            !bytes.windows(marker.len()).any(|w| w == marker.as_bytes()),
            "text marker leaked to {}",
            entry.display()
        );
    }
}

fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walk_files(&path));
            } else {
                out.push(path);
            }
        }
    }
    out
}
