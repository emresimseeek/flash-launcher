//! Comprehensive unit and integration tests for Pack-36 Batch 4 (`PACK36_D`):
//! Startup & Background Services Inspector and Universal Archive Inspector & Safe Extractor.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use crate::abi::{Pick, PluginId, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::Error;
use crate::plugins::archive_inspector::parser::{
    ArchiveFormat, EntryMethod, extract_to_sibling, inspect_archive_file, validate_entry_path,
};
use crate::plugins::startup_services::scanner::{
    StartupRoot, StartupRootKind, parse_launch_agent_plist, scan_startup_roots,
};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack36_d_core(dir: &Path, enabled: bool) -> (Core, Receiver<Event>) {
    fs::create_dir_all(dir).expect("create data_dir");
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().expect("lock").send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        pack36_d: enabled,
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
    panic!("timed out waiting for query {q}");
}

fn build_stored_zip(entries: &[(&str, &[u8], u16, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();

    for &(name, data, method, ext_attr) in entries {
        let local_offset = u32::try_from(out.len()).unwrap_or(0);
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).unwrap_or(0);
        let data_len = u32::try_from(data.len()).unwrap_or(0);

        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        cd.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        cd.extend_from_slice(&0x031Eu16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&data_len.to_le_bytes());
        cd.extend_from_slice(&data_len.to_le_bytes());
        cd.extend_from_slice(&name_len.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&ext_attr.to_le_bytes());
        cd.extend_from_slice(&local_offset.to_le_bytes());
        cd.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(out.len()).unwrap_or(0);
    let cd_size = u32::try_from(cd.len()).unwrap_or(0);
    let count = u16::try_from(entries.len()).unwrap_or(0);
    out.extend_from_slice(&cd);

    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_ustar(entries: &[(&str, u8, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for &(name, typeflag, data) in entries {
        let mut header = [0u8; 512];
        let name_bytes = name.as_bytes();
        let copy_len = name_bytes.len().min(100);
        header[..copy_len].copy_from_slice(&name_bytes[..copy_len]);
        header[100..108].copy_from_slice(b"0000644\0");
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        let size_octal = format!("{:011o}\0", data.len());
        header[124..136].copy_from_slice(size_octal.as_bytes());
        header[136..148].copy_from_slice(b"00000000000\0");
        header[148..156].copy_from_slice(b"        ");
        header[156] = typeflag;
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");

        let checksum: u32 = header.iter().map(|&b| u32::from(b)).sum();
        let sum_str = format!("{checksum:06o}\0 ");
        header[148..156].copy_from_slice(sum_str.as_bytes());

        out.extend_from_slice(&header);
        out.extend_from_slice(data);
        let rem = data.len() % 512;
        if rem != 0 {
            out.extend(std::iter::repeat_n(0u8, 512 - rem));
        }
    }
    out.extend_from_slice(&[0u8; 1024]);
    out
}

#[test]
fn startup_scanner_parses_macos_plists_and_windows_startup_folders_cross_platform() {
    let dir = temp_dir_in("pack36d", "startup");
    let mac_user = dir.join("mac_user");
    let mac_sys = dir.join("mac_sys");
    let win_user = dir.join("win_user");
    let win_common = dir.join("win_common");
    let _ = fs::create_dir_all(&mac_user);
    let _ = fs::create_dir_all(&mac_sys);
    let _ = fs::create_dir_all(&win_user);
    let _ = fs::create_dir_all(&win_common);

    let plist_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>Label</key><string>com.flash.helper</string>
  <key>ProgramArguments</key><array><string>/usr/local/bin/flash-agent</string><string>--daemon</string></array>
  <key>RunAtLoad</key><true/>
  <key>Disabled</key><false/>
</dict></plist>"#;
    let parsed = parse_launch_agent_plist(plist_xml);
    assert_eq!(parsed.label.as_deref(), Some("com.flash.helper"));
    assert_eq!(parsed.program, "/usr/local/bin/flash-agent --daemon");
    assert!(parsed.run_at_load);
    assert!(!parsed.disabled);

    let _ = fs::write(mac_user.join("com.flash.helper.plist"), plist_xml);
    let _ = fs::write(
        mac_sys.join("com.sys.daemon.plist"),
        "<plist><dict><key>Label</key><string>com.sys.daemon</string><key>Program</key><string>/sbin/sysd</string><key>Disabled</key><true/></dict></plist>",
    );
    let _ = fs::write(win_user.join("MyApp.lnk"), b"shortcut");
    let _ = fs::write(win_user.join("ignored.txt"), b"not startup");
    let _ = fs::write(win_common.join("Updater.exe"), b"bin");

    let report = scan_startup_roots(&[
        StartupRoot {
            path: mac_user,
            kind: StartupRootKind::MacUserLaunchAgents,
        },
        StartupRoot {
            path: mac_sys,
            kind: StartupRootKind::MacSystemLaunchAgents,
        },
        StartupRoot {
            path: win_user,
            kind: StartupRootKind::WinUserStartup,
        },
        StartupRoot {
            path: win_common,
            kind: StartupRootKind::WinCommonStartup,
        },
    ]);

    assert_eq!(report.entries.len(), 4);
    assert!(
        report
            .entries
            .iter()
            .any(|e| e.label == "com.flash.helper" && e.run_at_load && !e.kind.is_system())
    );
    assert!(
        report
            .entries
            .iter()
            .any(|e| e.label == "com.sys.daemon" && e.disabled && e.kind.is_system())
    );
    assert!(
        report
            .entries
            .iter()
            .any(|e| e.label == "MyApp" && !e.kind.is_system())
    );
    assert!(
        report
            .entries
            .iter()
            .any(|e| e.label == "Updater" && e.kind.is_system())
    );
}

#[test]
fn archive_path_validator_blocks_zip_slip_drive_letters_and_nul() {
    assert!(validate_entry_path("docs/readme.md").is_ok());
    assert!(validate_entry_path("../evil.txt").is_err());
    assert!(validate_entry_path("a/../../evil.txt").is_err());
    assert!(validate_entry_path("/etc/passwd").is_err());
    assert!(validate_entry_path("\\Windows\\System32\\cmd.exe").is_err());
    assert!(validate_entry_path("C:\\evil.txt").is_err());
    assert!(validate_entry_path("bad\0name.txt").is_err());
}

#[test]
fn archive_inspector_reads_and_safely_extracts_zip_and_tar_without_overwriting() {
    let dir = temp_dir_in("pack36d", "archive");

    let zip_path = dir.join("bundle.zip");
    let zip_bytes = build_stored_zip(&[
        ("hello.txt", b"hello flash", 0, 0),
        ("nested/data.txt", b"12345", 0, 0),
    ]);
    let _ = fs::write(&zip_path, zip_bytes);

    let summary = inspect_archive_file(&zip_path, &|| false)
        .expect("zip inspection succeeds")
        .expect("a read nobody cancels finishes");
    assert_eq!(summary.format, ArchiveFormat::Zip);
    assert_eq!(summary.entries.len(), 2);
    assert!(!summary.has_security_issues());
    assert_eq!(summary.entries[0].method, EntryMethod::Stored);

    let first = extract_to_sibling(&zip_path).expect("first extract succeeds");
    assert_eq!(first.output_dir, dir.join("bundle"));
    assert_eq!(first.files_extracted, 2);
    assert_eq!(
        fs::read_to_string(first.output_dir.join("hello.txt")).unwrap_or_default(),
        "hello flash"
    );

    let second = extract_to_sibling(&zip_path).expect("second extract allocates sibling (2)");
    assert_eq!(second.output_dir, dir.join("bundle (2)"));
    assert_eq!(second.files_extracted, 2);

    let evil_zip = dir.join("evil.zip");
    let _ = fs::write(
        &evil_zip,
        build_stored_zip(&[("../escape.txt", b"nope", 0, 0)]),
    );
    let evil_summary = inspect_archive_file(&evil_zip, &|| false)
        .expect("evil zip inspects")
        .expect("a read nobody cancels finishes");
    assert!(evil_summary.has_security_issues());
    assert!(extract_to_sibling(&evil_zip).is_err());

    let tar_path = dir.join("release.tar");
    let _ = fs::write(
        &tar_path,
        build_ustar(&[("src/main.rs", b'0', b"fn main() {}")]),
    );
    let tar_summary = inspect_archive_file(&tar_path, &|| false)
        .expect("tar inspects")
        .expect("a read nobody cancels finishes");
    assert_eq!(tar_summary.format, ArchiveFormat::Tar);
    assert!(!tar_summary.has_security_issues());
    let tar_done = extract_to_sibling(&tar_path).expect("tar extracts");
    assert_eq!(tar_done.files_extracted, 1);
    assert_eq!(
        fs::read_to_string(tar_done.output_dir.join("src").join("main.rs")).unwrap_or_default(),
        "fn main() {}"
    );

    let sym_tar = dir.join("symlink.tar");
    let _ = fs::write(&sym_tar, build_ustar(&[("link", b'2', b"")]));
    let sym_summary = inspect_archive_file(&sym_tar, &|| false)
        .expect("symlink tar inspects")
        .expect("a read nobody cancels finishes");
    assert!(sym_summary.has_security_issues());
    assert!(extract_to_sibling(&sym_tar).is_err());
}

#[test]
fn pack36_d_scopes_roundtrip_and_gating() {
    let dir = temp_dir_in("pack36d", "core");
    let startup_dir = dir.join("startup");
    let _ = fs::create_dir_all(&startup_dir);
    let _ = fs::write(startup_dir.join("DemoAgent.bat"), b"@echo off");

    let zip_path = dir.join("sample.zip");
    let _ = fs::write(&zip_path, build_stored_zip(&[("note.txt", b"abc", 0, 0)]));

    let (core, rx) = open_pack36_d_core(&dir.join("data"), true);
    if let Some(st) = core.startup_services_state() {
        st.set_roots_override(vec![StartupRoot {
            path: startup_dir,
            kind: StartupRootKind::WinUserStartup,
        }]);
    }

    let (q1, b1, rows1) = search_rows(&core, &rx, Scope::StartupServices, "");
    assert!(rows1.len() >= 2);
    let act1 = core
        .activate(q1, b1, 0, Pick::Primary)
        .expect("copy startup report");
    assert!(matches!(act1, Action::CopyText(ref s) if s.contains("DemoAgent")));

    let (q2, b2, rows2) = search_rows(
        &core,
        &rx,
        Scope::ArchiveInspector,
        &zip_path.display().to_string(),
    );
    assert!(rows2.len() >= 3);
    let act2 = core
        .activate(q2, b2, 1, Pick::Primary)
        .expect("copy contents manifest");
    assert!(matches!(act2, Action::CopyText(ref s) if s.contains("note.txt")));

    assert_eq!(PluginId::STARTUP_SERVICES, 86);
    assert_eq!(PluginId::ARCHIVE_INSPECTOR, 87);

    let (off_core, _off_rx) = open_pack36_d_core(&dir.join("off"), false);
    for scope in [Scope::StartupServices, Scope::ArchiveInspector] {
        let res = off_core.search(&SearchRequest {
            text: "",
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        });
        assert!(matches!(res, Err(Error::InvalidArgument { what: "scope" })));
    }
}
