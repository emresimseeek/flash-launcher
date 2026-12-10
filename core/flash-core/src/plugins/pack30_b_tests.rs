//! Comprehensive unit and integration tests for Pack-30 Batch 2 (`PACK30_B`):
//! Project Folder Template Scaffolder and Offline Password Strength & Entropy Auditor.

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
use crate::plugins::folder_templates::engine::{
    CUSTOM_TEMPLATES_FILE, apply_scaffold, builtin_templates, load_all_templates, plan_scaffold,
    sanitize_project_name, validate_relative_template_path,
};
use crate::plugins::password_audit::auditor::{
    PasswordStrength, audit_password, format_safe_audit_summary,
};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack30_b_core(dir: &Path, enabled: bool) -> (Core, Receiver<Event>) {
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
        pack30_b: enabled,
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

#[test]
fn folder_templates_validates_paths_substitutes_placeholders_and_never_overwrites() {
    assert_eq!(builtin_templates().len(), 5);
    assert!(sanitize_project_name("../escape").is_err());
    assert!(sanitize_project_name("a/b").is_err());
    assert!(sanitize_project_name("C:drive").is_err());
    assert!(sanitize_project_name("bad\0name").is_err());
    assert!(validate_relative_template_path("../outside").is_err());
    assert!(validate_relative_template_path("/etc/passwd").is_err());
    assert!(validate_relative_template_path("C:\\evil").is_err());
    assert!(validate_relative_template_path("src/main.rs").is_ok());

    let dir = temp_dir_in("pack30b", "templates");
    let custom_json = r#"[{"id":"podcast","name":"Podcast Episode","description":"Custom","folders":["audio","notes"],"files":[{"path":"notes/{name}-{date}.md","content":"Episode {name} on {date}"}]}]"#;
    let _ = fs::write(dir.join(CUSTOM_TEMPLATES_FILE), custom_json);
    let all = load_all_templates(&dir);
    assert_eq!(all.len(), 6);

    let podcast = all.iter().find(|t| t.id == "podcast").expect("custom tpl");
    let target_root = dir.join("out");
    let _ = fs::create_dir_all(&target_root);

    let plan = plan_scaffold(podcast, &target_root, "Ep42", "2026-12-08").expect("plan ok");
    assert!(!plan.target_exists);
    let created = apply_scaffold(&plan).expect("apply ok");
    assert_eq!(created.folders_created, 2);
    assert_eq!(created.files_created, 1);
    let note_text =
        fs::read_to_string(created.project_dir.join("notes").join("Ep42-2026-12-08.md"))
            .unwrap_or_default();
    assert_eq!(note_text, "Episode Ep42 on 2026-12-08");

    // Second apply MUST refuse to overwrite existing folder.
    assert!(matches!(
        apply_scaffold(&plan),
        Err(Error::InvalidArgument {
            what: "target_exists"
        })
    ));
}

#[test]
fn password_auditor_detects_weak_patterns_and_never_leaks_raw_password() {
    let weak = audit_password("qwerty1234!2026");
    assert!(weak.findings.iter().any(|f| f.contains("keyboard walk")));
    assert!(weak.findings.iter().any(|f| f.contains("sequential")));
    assert!(weak.findings.iter().any(|f| f.contains("year")));
    let weak_summary = format_safe_audit_summary(&weak);
    assert!(!weak_summary.contains("qwerty1234!2026"));

    let tr_walk = audit_password("fgğıod999");
    assert!(tr_walk.findings.iter().any(|f| f.contains("keyboard walk")));
    assert!(tr_walk.findings.iter().any(|f| f.contains("repeated")));

    let strong_secret = "K9!vQ2#mZ7@pL4$xR8^tW3&";
    let strong = audit_password(strong_secret);
    assert!(matches!(
        strong.strength,
        PasswordStrength::Strong | PasswordStrength::VeryStrong
    ));
    assert!(strong.effective_entropy_bits >= 80.0);
    let strong_summary = format_safe_audit_summary(&strong);
    assert!(!strong_summary.contains(strong_secret));
}

#[test]
fn pack30_b_scopes_roundtrip_and_gating() {
    let dir = temp_dir_in("pack30b", "core");
    let projects_root = dir.join("projects");
    let _ = fs::create_dir_all(&projects_root);

    let (core, rx) = open_pack30_b_core(&dir.join("data"), true);
    if let Some(st) = core.folder_templates_state() {
        st.set_target_root_override(projects_root.clone());
    }

    let (q1, b1, rows1) = search_rows(&core, &rx, Scope::FolderTemplates, "minimal DemoCli");
    assert!(rows1.len() >= 4);
    let preview = core
        .activate(q1, b1, 0, Pick::Alternate)
        .expect("copy preview");
    assert!(matches!(preview, Action::CopyText(ref s) if s.contains("DemoCli")));

    let created = core
        .activate(q1, b1, 0, Pick::Primary)
        .expect("create project folder");
    assert!(matches!(created, Action::ShowMessage(ref s) if s.contains("Created")));
    assert!(projects_root.join("DemoCli").join("README.md").is_file());

    let raw_secret = "MyTopSecret#2026!XyZ";
    let (q2, b2, rows2) = search_rows(&core, &rx, Scope::PasswordAudit, raw_secret);
    assert!(rows2.len() >= 2);
    let audit_copy = core
        .activate(q2, b2, 0, Pick::Primary)
        .expect("copy safe audit summary");
    assert!(
        matches!(audit_copy, Action::CopyText(ref s) if s.contains("Flash Offline Password Audit") && !s.contains(raw_secret))
    );

    assert_eq!(PluginId::FOLDER_TEMPLATES, 90);
    assert_eq!(PluginId::PASSWORD_AUDIT, 91);

    let (off_core, _off_rx) = open_pack30_b_core(&dir.join("off"), false);
    for scope in [Scope::FolderTemplates, Scope::PasswordAudit] {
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
