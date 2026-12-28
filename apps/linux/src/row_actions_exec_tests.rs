//! Exhaustive guard test verifying every `RowActionKind` the core lists on Linux has a handler.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use flash_core::abi::{
    OPEN_WINDOW_FLAG_CAN_CLOSE, OPEN_WINDOW_FLAG_CAN_FULL_SCREEN, OPEN_WINDOW_FLAG_CAN_HIDE_APP,
    OPEN_WINDOW_FLAG_CAN_MAXIMIZE, OPEN_WINDOW_FLAG_CAN_MINIMIZE, Scope,
};
use flash_core::plugins::clipboard::{ClipItem, ClipKind};
use flash_core::plugins::open_windows::OpenWindowRecord;
use flash_core::plugins::quicklinks::QuicklinkInput;
use flash_core::plugins::snippets::SnippetInput;
use flash_core::{AppRecord, Core, CoreConfig, Event, SearchRequest};

use super::*;

const TEST_SCOPES: &[(Scope, &str)] = &[
    (Scope::Root, ""),
    (Scope::Root, "DemoApp"),
    (Scope::Root, "NoFileApp"),
    (Scope::Root, "2 + 2"),
    (Scope::Clipboard, ""),
    (Scope::Files, "notes"),
    (Scope::Snippets, ""),
    (Scope::Quicklinks, ""),
    (Scope::Calculator, ""),
    (Scope::OpenWindows, ""),
    (Scope::FileSelection, ""),
    (Scope::Projects, ""),
    (Scope::Obsidian, ""),
    (Scope::Emoji, ""),
    (Scope::Downloads, ""),
    (Scope::RecentFiles, ""),
    (Scope::Timers, ""),
    (Scope::FolderBrowse, ""),
    (Scope::LargeFiles, ""),
    (Scope::GitRepos, ""),
    (Scope::SshHosts, ""),
    (Scope::DevTester, ""),
    (Scope::FileBuffer, ""),
    (Scope::BatchRename, ""),
    (Scope::Docker, ""),
    (Scope::PasteStack, ""),
    (Scope::Workspaces, ""),
    (Scope::Otp, ""),
    (Scope::ImageTools, ""),
    (Scope::DiskCacheHunter, ""),
    (Scope::FileHash, ""),
    (Scope::FolderRules, ""),
    (Scope::LanDrop, ""),
    (Scope::HostsProfiles, ""),
    (Scope::EnvManager, ""),
    (Scope::DuplicateFinder, ""),
    (Scope::DesktopTidy, ""),
    (Scope::StartupServices, ""),
    (Scope::ArchiveInspector, ""),
    (Scope::CertInspector, ""),
    (Scope::FolderTemplates, ""),
    (Scope::PasswordAudit, ""),
    (Scope::DirCompare, ""),
    (Scope::GitignoreGen, ""),
    (Scope::MarkdownTools, ""),
    (Scope::SubnetCalc, ""),
    (Scope::EnvDiff, ""),
    (Scope::HttpInspector, ""),
    (Scope::IpAddresses, ""),
    (Scope::Output, ""),
];

fn linux_core_config(data_dir: &Path, tx: std::sync::mpsc::Sender<Event>) -> CoreConfig {
    CoreConfig {
        data_dir: data_dir.to_path_buf(),
        events: Some(Arc::new(move |ev| {
            let _ = tx.send(ev);
        })),
        fallbacks: true,
        app_actions: true,
        file_actions: true,
        clip_actions: true,
        clip_tools: true,
        qr_codes: true,
        qr_decode: true,
        file_selection: true,
        row_controls: true,
        tertiary_key: true,
        link_entries: true,
        calc_history: true,
        text_records: true,
        arguments: true,
        snippet_templates: true,
        open_windows: true,
        dev_tools: true,
        shell: true,
        emoji: true,
        small_wins: true,
        timers: true,
        integrations: true,
        terminals: true,
        pack16_a: true,
        pack16_b: true,
        pack16_c: true,
        pack16_d: true,
        pack16_e: true,
        pack16_g: true,
        pack30_a: true,
        pack30_b: true,
        pack30_c: true,
        pack30_d: true,
        pack36_a: true,
        pack36_b: true,
        pack36_c: true,
        pack36_d: true,
        pack36_e: true,
        pack36_f: true,
        dark_mode_command: true,
        ip_addresses: true,
        rates: true,
        random_key: Some([7u8; 32]),
        ..Default::default()
    }
}

fn seed_fixture(core: &Core, sample_dir: &Path, sample_file: &Path) {
    core.apps_sync(&[
        AppRecord {
            stable_id: "demo.app".to_owned(),
            name: "DemoApp".to_owned(),
            alt_names: vec![],
            launch: "/usr/bin/true".to_owned(),
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: "/usr/share/applications/demo.desktop".to_owned(),
        },
        AppRecord {
            stable_id: "nofile.app".to_owned(),
            name: "NoFileApp".to_owned(),
            alt_names: vec![],
            launch: "/usr/bin/true".to_owned(),
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: String::new(),
        },
    ])
    .unwrap();
    core.snippet_put(&SnippetInput {
        id: 0,
        name: "Greeting",
        keyword: "!hi",
        text: "Hello world",
        tags: "",
    })
    .unwrap();
    core.quicklink_put(&QuicklinkInput {
        id: 0,
        name: "Example",
        link: "https://example.org/{query}",
        open_with: "",
        tags: "",
        opens_in: 0,
        prefer_existing_tab: false,
    })
    .unwrap();
    seed_clips_and_windows(core, sample_dir, sample_file);
}

fn seed_clips_and_windows(core: &Core, sample_dir: &Path, sample_file: &Path) {
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Text,
        text: "{\"key\":\"value\"}",
        html: b"<b>hello</b>",
        rtf: b"{\\rtf1 hello}",
        png: &[],
        paths: &[],
        source_app: "zed",
    })
    .unwrap();
    let tiny_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15\xc4\x89\x00\x00\x00\rIDATx\x9cc`\x00\x00\x00\x02\x00\x01H\xaf\xa4q\x00\x00\x00\x00IEND\xaeB`\x82";
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Image,
        text: "",
        html: &[],
        rtf: &[],
        png: tiny_png,
        paths: &[],
        source_app: "snapshot",
    })
    .unwrap();
    let p_str = sample_file.to_string_lossy().into_owned();
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Files,
        text: "",
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[p_str.as_str()],
        source_app: "nautilus",
    })
    .unwrap();
    let roots_json =
        serde_json::to_string(&vec![sample_dir.to_string_lossy().into_owned()]).unwrap();
    core.setting_set("files.roots", &roots_json).unwrap();
    core.index_scan().unwrap();
    std::thread::sleep(Duration::from_millis(400));
    core.set_open_windows(vec![OpenWindowRecord {
        token: "win.1".to_owned(),
        title: "Editor".to_owned(),
        app_name: "Zed".to_owned(),
        icon_key: String::new(),
        flags: OPEN_WINDOW_FLAG_CAN_MINIMIZE
            | OPEN_WINDOW_FLAG_CAN_MAXIMIZE
            | OPEN_WINDOW_FLAG_CAN_CLOSE
            | OPEN_WINDOW_FLAG_CAN_FULL_SCREEN
            | OPEN_WINDOW_FLAG_CAN_HIDE_APP,
    }])
    .unwrap();
}

fn wait_for_block(rx: &std::sync::mpsc::Receiver<Event>, qno: u64) -> crate::block::ResultBlock {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while std::time::Instant::now() < deadline {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left.min(Duration::from_millis(200))) {
            Ok(Event::Results(bytes)) => {
                if let Some(block) = crate::block::ResultBlock::decode(&bytes)
                    && block.query_no == qno
                {
                    return block;
                }
            }
            // Some scopes scan the disk, so a quiet moment is not the end.
            Ok(_) | Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    panic!("timed out waiting for query {qno}");
}

#[test]
fn every_core_action_listed_on_linux_has_a_handler() {
    let dir = std::env::temp_dir().join(format!(
        "flash-linux-all-actions-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let sample_dir = dir.join("files");
    fs::create_dir_all(&sample_dir).unwrap();
    let sample_file = sample_dir.join("notes.txt");
    fs::write(&sample_file, "hello").unwrap();

    let (tx, rx) = std::sync::mpsc::channel();
    let core = Core::new(linux_core_config(&dir, tx)).unwrap();
    seed_fixture(&core, &sample_dir, &sample_file);

    let mut missing = Vec::new();
    let mut checked = 0usize;
    for &(scope, query) in TEST_SCOPES {
        let req = SearchRequest {
            text: query,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        };
        let qno = core.search(&req).unwrap();
        let block = wait_for_block(&rx, qno);
        for row_idx in 0..block.rows.len() {
            let actions = core
                .row_actions(block.query_no, block.block_no, row_idx as u32)
                .unwrap_or_default();
            for act in actions {
                checked += 1;
                if !has_linux_handler(act.kind) {
                    missing.push(format!(
                        "{scope:?}({query:?}) -> {:?} ({})",
                        act.kind, act.title
                    ));
                }
            }
        }
    }
    let cmd_bytes = core.command_list().unwrap();
    assert!(
        !cmd_bytes.windows(14).any(|w| w == b"processes.kill"),
        "processes.kill must stay hidden while processes flag is off"
    );
    assert!(
        core.search(&SearchRequest {
            text: "",
            scope: Scope::Processes,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .is_err(),
        "Scope::Processes must stay refused while processes flag is off"
    );
    let _ = fs::remove_dir_all(&dir);
    assert!(
        checked > 20,
        "expected core to return many Linux row actions"
    );
    assert!(
        missing.is_empty(),
        "Linux row actions without handlers:\n{}",
        missing.join("\n")
    );
}

#[test]
fn pid_ownership_check_accepts_self_and_rejects_pid_one() {
    let me = std::process::id() as i32;
    assert!(pid_belongs_to_current_user(me));
    assert!(!pid_belongs_to_current_user(1));
    assert!(!pid_belongs_to_current_user(0));
}
