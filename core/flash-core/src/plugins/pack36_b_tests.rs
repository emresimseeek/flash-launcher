//! End-to-end Core tests for Pack-36 Batch 2 (`PACK36_B`):
//! Rule-based Folder Automation (Mini Hazel) and One-Click LAN Drop + QR.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::Error;
use crate::plugins::folder_rules::{
    FolderRule, RuleAction, is_forbidden_system_dir, validate_rule_dir,
};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack36_b_core(
    dir: &Path,
    home: Option<PathBuf>,
    enabled: bool,
    qr_codes: bool,
) -> (Core, Receiver<Event>) {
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
        pack36_b: enabled,
        qr_codes,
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

fn http_get(addr: std::net::SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("timeout");
    let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).expect("write req");
    let mut resp = String::new();
    stream.read_to_string(&mut resp).expect("read resp");
    resp
}

#[test]
fn pack36_b_scopes_are_gated_by_flag() {
    let dir = temp_dir_in("flash-core-pack36b", "gated");
    let (core, _rx) = open_pack36_b_core(&dir, None, false, false);
    for scope in [Scope::FolderRules, Scope::LanDrop] {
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
            .expect_err("scope must be refused when pack36_b is off");
        assert!(matches!(err, Error::InvalidArgument { what: "scope" }));
    }
    core.shutdown();
}

#[test]
fn folder_rules_dry_run_execute_undo_and_safety_guards() {
    assert!(is_forbidden_system_dir(Path::new("/")));
    assert!(is_forbidden_system_dir(Path::new("C:\\Windows")));
    assert!(validate_rule_dir(Path::new("relative/dir")).is_err());
    assert!(validate_rule_dir(Path::new("/tmp/../etc")).is_err());

    let dir = temp_dir_in("flash-core-pack36b", "hazel-data");
    let work = temp_dir_in("flash-core-pack36b", "hazel-work");
    let _ = fs::remove_dir_all(&work);
    let inbox = work.join("inbox");
    let pdfs = work.join("pdfs");
    fs::create_dir_all(&inbox).unwrap();
    fs::write(inbox.join("invoice_2026.pdf"), b"pdf-bytes").unwrap();
    fs::write(inbox.join("notes.txt"), b"keep-here").unwrap();

    let (core, rx) = open_pack36_b_core(&dir, Some(work.clone()), true, false);
    let state = core.folder_rules_state().expect("folder rules state");
    state
        .add_rule(FolderRule {
            id: String::new(),
            name: "Archive PDFs".to_owned(),
            source_dir: inbox.clone(),
            extensions: vec!["pdf".to_owned()],
            name_contains: Some("invoice".to_owned()),
            min_bytes: Some(1),
            max_bytes: None,
            min_age_secs: None,
            action: RuleAction::MoveTo {
                dest_dir: pdfs.clone(),
            },
            enabled: true,
        })
        .expect("add rule");

    // Dry-run preview shows 1 planned op and leaves file untouched.
    let (q, b, rows) = search_rows(&core, &rx, Scope::FolderRules, "");
    assert!(rows[0].title.contains("Run Folder Rules (1 planned)"));
    assert!(rows[1].title.contains("Preview Move: invoice_2026.pdf"));
    assert!(inbox.join("invoice_2026.pdf").exists());
    assert!(!pdfs.join("invoice_2026.pdf").exists());

    // Execute all via row 0.
    let exec_msg = core.activate(q, b, 0, Pick::Primary).expect("run rules");
    assert_eq!(
        exec_msg,
        Action::ShowMessage("Folder rules applied 1 ops (0 skipped)".to_owned())
    );
    assert!(!inbox.join("invoice_2026.pdf").exists());
    assert!(pdfs.join("invoice_2026.pdf").exists());
    assert!(inbox.join("notes.txt").exists());

    // Undo row now appears and reverses the move cleanly.
    let (q2, b2, rows2) = search_rows(&core, &rx, Scope::FolderRules, "");
    assert!(
        rows2[1]
            .title
            .contains("Undo Last Folder Rules Run (1 ops)")
    );
    let undo_msg = core.activate(q2, b2, 1, Pick::Primary).expect("undo");
    assert_eq!(
        undo_msg,
        Action::ShowMessage("Undid 1 folder rule operations".to_owned())
    );
    assert!(inbox.join("invoice_2026.pdf").exists());
    assert!(!pdfs.join("invoice_2026.pdf").exists());

    core.shutdown();
    let _ = fs::remove_dir_all(&work);
}

#[test]
fn lan_drop_idle_zero_sockets_pin_auth_download_and_stop() {
    let dir = temp_dir_in("flash-core-pack36b", "landrop-data");
    let work = temp_dir_in("flash-core-pack36b", "landrop-work");
    fs::create_dir_all(&work).unwrap();
    let payload_path = work.join("report.txt");
    fs::write(&payload_path, b"secret-lan-drop-payload").unwrap();

    let (core, rx) = open_pack36_b_core(&dir, Some(work.clone()), true, true);
    let state = core.lan_drop_state().expect("lan drop state");
    assert!(
        state.active_share().is_none(),
        "must be idle with 0 sockets"
    );

    // Start share via launcher scope.
    let (q_start, b_start, rows_start) =
        search_rows(&core, &rx, Scope::LanDrop, &payload_path.to_string_lossy());
    assert_eq!(rows_start[0].title, "Start LAN Drop: report.txt");
    let started = core
        .activate(q_start, b_start, 0, Pick::Primary)
        .expect("start share");
    assert!(matches!(started, Action::ShowMessage(ref m) if m.contains("PIN ")));

    let info = state.active_share().expect("active share");
    assert_eq!(info.pin.len(), 6);

    // Wrong PIN -> 403 Forbidden.
    let bad = http_get(info.addr, "/d/000000-wrong");
    assert!(bad.starts_with("HTTP/1.1 403 Forbidden"));

    // Correct PIN -> 200 OK with exact payload.
    let ok = http_get(info.addr, &format!("/d/{}", info.pin));
    assert!(ok.starts_with("HTTP/1.1 200 OK"));
    assert!(ok.contains("filename=\"report.txt\""));
    assert!(ok.ends_with("secret-lan-drop-payload"));

    // Active scope offers Copy URL, Show QR Code, and Stop Share.
    let (q_act, b_act, rows_act) = search_rows(&core, &rx, Scope::LanDrop, "");
    assert_eq!(rows_act.len(), 3);
    assert_eq!(
        core.activate(q_act, b_act, 0, Pick::Primary)
            .expect("copy url"),
        Action::CopyText(info.url.clone())
    );
    assert_eq!(
        core.activate(q_act, b_act, 1, Pick::Primary)
            .expect("show qr"),
        Action::ShowQrCode(info.url)
    );
    assert_eq!(
        core.activate(q_act, b_act, 2, Pick::Primary).expect("stop"),
        Action::ShowMessage("Stopped LAN Drop share".to_owned())
    );
    assert!(state.active_share().is_none());

    core.shutdown();
    let _ = fs::remove_dir_all(&work);
}
