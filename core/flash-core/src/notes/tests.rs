//! Unit and integration tests for Notes & Tasks service, quick-add parser, Markdown export,
//! `Scope::FlashNotes` / `Scope::FlashTasks` plugins, and Sync F2 round-trip & conflict resolution.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use flash_store::{CivilDate, FlashNoteRow, FlashTaskRow, open_reader};
use flash_types::sync::{ItemKind, ItemState};

use super::{
    FlashNote, NoteSaveInput, NotesService, ParsedQuickTask, TaskPriority, TaskSaveInput,
    export_note_markdown, is_valid_civil_date, parse_quick_task,
};
use crate::abi::{ActionKind, Pick, PluginId, RecordKind, Scope};
use crate::clock::CoreClock;
use crate::cloud::origin::parse_development_origin;
use crate::core::{Core, CoreConfig};
use crate::dangling::Dangling;
use crate::devtools::random::RandomStream;
use crate::error::Error;
use crate::root::RootRulesHolder;
use crate::search::{SearchRequest, Shared};
use crate::settings::{SettingsService, SettingsStart};
use crate::shortcuts::Shortcuts;
use crate::sync_engine::apply::ApplyOutcome;
use crate::sync_engine::cycle::{run_conflicts_fetch, run_cycle};
use crate::sync_engine::fake_api::{FakeSyncServerState, FakeSyncTransport};
use crate::sync_engine::notes::{apply_remote_note, apply_remote_task, encode_note, encode_task};
use crate::sync_engine::{HeldReason, SyncLocal, SyncShared};
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::start::temp_dir;
use crate::writer;

const T0: i64 = 1_796_515_200_000; // 2026-12-06 00:00:00 UTC

fn req(text: &str, scope: Scope) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope,
        limit: 20,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

fn notes_core(name: &str, clock: &Arc<CoreClock>) -> (Core, std::sync::mpsc::Receiver<Got>) {
    let dir = temp_dir(name);
    let (sink, rx) = channel_sink();
    let cfg = CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(Arc::clone(clock)),
        notes: true,
        ..CoreConfig::default()
    };
    (Core::new(cfg).unwrap(), rx)
}

fn next_results(
    rx: &std::sync::mpsc::Receiver<Got>,
    query_no: u64,
) -> (u64, Vec<crate::test_support::block::Row>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left).unwrap() {
            Got::Results {
                query_no: q,
                block_no,
                rows,
                ..
            } if q == query_no => return (block_no, rows),
            _ => {}
        }
    }
}

#[test]
fn quick_add_parser_extracts_priority_and_due_date() {
    let today = CivilDate {
        year: 2026,
        month: 12,
        day: 6,
    };
    let parsed = parse_quick_task("Buy milk !high tomorrow", today);
    assert_eq!(parsed.title, "Buy milk");
    assert_eq!(parsed.priority, TaskPriority::High);
    assert_eq!(parsed.due_date, "2026-12-07");

    let p2 = parse_quick_task("p2 Prepare slides today", today);
    assert_eq!(p2.title, "Prepare slides");
    assert_eq!(p2.priority, TaskPriority::Medium);
    assert_eq!(p2.due_date, "2026-12-06");

    let explicit = parse_quick_task("Renew passport !low 2027-01-15", today);
    assert_eq!(explicit.title, "Renew passport");
    assert_eq!(explicit.priority, TaskPriority::Low);
    assert_eq!(explicit.due_date, "2027-01-15");

    // Metadata-only input falls back cleanly to keeping the literal text.
    let fallback = parse_quick_task("today", today);
    assert_eq!(fallback.title, "today");
    assert_eq!(fallback.priority, TaskPriority::None);
    assert_eq!(fallback.due_date, "");
}

#[test]
fn export_note_markdown_emits_yaml_frontmatter() {
    let note = FlashNote {
        id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
        title: "Meeting \"Q4\" Notes".to_owned(),
        body: "# Agenda\n- Ship notes\n".to_owned(),
        pinned: true,
        created_at: T0,
        updated_at: T0 + 86_400_000,
    };
    let md = export_note_markdown(&note);
    assert_eq!(
        md,
        "---\ntitle: \"Meeting \\\"Q4\\\" Notes\"\ncreated: 2026-12-06\nupdated: 2026-12-07\npinned: true\n---\n\n# Agenda\n- Ship notes\n"
    );
}

#[test]
fn notes_and_tasks_are_lazy_until_first_access_and_emit_notes_changed() {
    let clock = Arc::new(CoreClock::fixed(T0));
    let (core, rx) = notes_core("notes-lazy-events", &clock);
    assert!(!core.personal.notes.as_ref().unwrap().is_loaded());

    let created = core
        .notes_save(NoteSaveInput {
            id: "",
            title: "Design Doc",
            body: "# Notes\nTurkish: İstanbul güneş",
            pinned: true,
        })
        .unwrap();
    assert!(core.personal.notes.as_ref().unwrap().is_loaded());
    assert_eq!(created.title, "Design Doc");
    assert!(created.pinned);

    // NotesChanged notice arrives on the event channel.
    let mut saw_notes_changed = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        if let Ok(Got::NotesChanged) = rx.recv_timeout(Duration::from_millis(50)) {
            saw_notes_changed = true;
            break;
        }
    }
    assert!(saw_notes_changed, "expected Event::NotesChanged after save");

    let exported = core.notes_export_md(&created.id).unwrap();
    assert!(exported.contains("title: \"Design Doc\""));
    assert!(exported.contains("# Notes\nTurkish: İstanbul güneş"));
}

#[test]
fn notes_scope_search_create_pin_copy_and_delete() {
    let clock = Arc::new(CoreClock::fixed(T0));
    let (core, rx) = notes_core("notes-scope", &clock);

    let n1 = core
        .notes_save(NoteSaveInput {
            id: "",
            title: "Rust Async Patterns",
            body: "Use bounded channels for backpressure.",
            pinned: false,
        })
        .unwrap();

    // Empty query shows New Note, Open Floating Notes, and existing note.
    let q1 = core.search(&req("", Scope::FlashNotes)).unwrap();
    let (b1, rows1) = next_results(&rx, q1);
    assert_eq!(rows1[0].title, "New Note…");
    assert_eq!(rows1[1].title, "Open Floating Notes");
    assert_eq!(rows1[2].title, "Rust Async Patterns");
    assert_eq!(rows1[2].kind, RecordKind::FlashNote as u16);
    assert_eq!(rows1[2].plugin, PluginId::FLASH_NOTES);

    // Primary pick opens floating window with note id; Alternate copies body.
    let open = core.activate(q1, b1, 2, Pick::Primary).unwrap();
    assert_eq!(open.kind(), ActionKind::OpenFlashNotesWindow);
    assert_eq!(open.into_arg(), n1.id);

    let copy = core.activate(q1, b1, 2, Pick::Alternate).unwrap();
    assert_eq!(copy.kind(), ActionKind::CopyText);
    assert_eq!(copy.into_arg(), "Use bounded channels for backpressure.");

    // Action3 toggles pin.
    let pin = core.activate(q1, b1, 2, Pick::Action3).unwrap();
    assert_eq!(pin.kind(), ActionKind::None);
    assert!(core.notes_list().unwrap()[0].pinned);

    // Typed query finds matching note via FTS5 + appends "New Note “...”" tail row.
    let q2 = core
        .search(&req("backpressure", Scope::FlashNotes))
        .unwrap();
    let (b2, rows2) = next_results(&rx, q2);
    assert_eq!(rows2.len(), 2);
    assert_eq!(rows2[0].title, "Rust Async Patterns");
    assert_eq!(rows2[1].title, "New Note \u{201C}backpressure\u{201D}");

    // Activating the tail row creates a note and returns OpenFlashNotesWindow(new_id).
    let created_act = core.activate(q2, b2, 1, Pick::Primary).unwrap();
    assert_eq!(created_act.kind(), ActionKind::OpenFlashNotesWindow);
    let new_id = created_act.into_arg();
    assert_eq!(new_id.len(), 32);
    assert_eq!(core.notes_list().unwrap().len(), 2);

    // Action4 soft-deletes the note (row 0 of the active q2 block).
    let del = core.activate(q2, b2, 0, Pick::Action4).unwrap();
    assert_eq!(del.kind(), ActionKind::None);
    assert_eq!(core.notes_list().unwrap().len(), 1);
}

#[test]
fn tasks_scope_quick_add_toggle_priority_and_delete() {
    let clock = Arc::new(CoreClock::fixed(T0));
    let (core, rx) = notes_core("tasks-scope", &clock);

    // Typed query shows row 0 quick-add.
    let q1 = core
        .search(&req("buy coffee !high today", Scope::FlashTasks))
        .unwrap();
    let (b1, rows1) = next_results(&rx, q1);
    assert_eq!(rows1[0].title, "Add Task \u{201C}buy coffee\u{201D}");
    assert_eq!(rows1[0].accessory, "High · Today");
    assert_eq!(rows1[0].kind, RecordKind::FlashTask as u16);
    assert_eq!(rows1[0].plugin, PluginId::FLASH_TASKS);

    let added = core.activate(q1, b1, 0, Pick::Primary).unwrap();
    assert_eq!(added.kind(), ActionKind::QuickAddFlashTask);
    let task_id = added.into_arg();
    let tasks = core.tasks_list(false).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, task_id);
    assert_eq!(tasks[0].title, "buy coffee");
    assert_eq!(tasks[0].priority, TaskPriority::High);
    assert_eq!(tasks[0].due_date, "2026-12-06");

    // Empty query lists active task + Open Tasks Window tail row.
    let q2 = core.search(&req("", Scope::FlashTasks)).unwrap();
    let (b2, rows2) = next_results(&rx, q2);
    assert_eq!(rows2[0].title, "○ buy coffee");
    assert_eq!(rows2[1].title, "Open Tasks Window");

    // Enter toggles completion.
    let toggle = core.activate(q2, b2, 0, Pick::Primary).unwrap();
    assert_eq!(toggle.kind(), ActionKind::None);
    assert_eq!(core.tasks_list(false).unwrap(), Vec::new());
    assert!(core.tasks_list(true).unwrap()[0].completed);

    // Action4 sets priority to Medium; Action8 deletes.
    core.activate(q2, b2, 0, Pick::Action4).unwrap();
    assert_eq!(
        core.tasks_list(true).unwrap()[0].priority,
        TaskPriority::Medium
    );
    core.activate(q2, b2, 0, Pick::Action8).unwrap();
    assert_eq!(core.tasks_list(true).unwrap(), Vec::new());
}

fn sync_device(
    name: &str,
    seed: u8,
    clock: Arc<CoreClock>,
) -> (SyncLocal, Arc<NotesService>, writer::WriterHandle) {
    let dir = temp_dir(name);
    let db_dir = crate::core::db_dir(&dir);
    std::fs::create_dir_all(&db_dir).unwrap();
    let opened = flash_store::open(
        &db_dir,
        CivilDate {
            year: 2026,
            month: 12,
            day: 6,
        },
    )
    .unwrap();
    let search = Shared::new();
    let (writer_handle, _join) =
        writer::spawn(opened.writer, Arc::clone(&search), 1, dir.clone()).unwrap();
    let random = Arc::new(RandomStream::new([seed; 32]));
    let shortcuts = Arc::new(Shortcuts::new());
    let plugins: Arc<[Arc<dyn crate::plugin::Plugin>]> = Arc::from(Vec::new());
    let root_rules = Arc::new(RootRulesHolder::new(Arc::clone(&plugins), 1));
    let dangling = Arc::new(Dangling::new(&plugins, &shortcuts, &search));
    let settings = Arc::new(
        SettingsService::start(SettingsStart {
            dir: &dir,
            plugins,
            shared: Arc::clone(&search),
            developer_mode: None,
            shortcuts: Arc::clone(&shortcuts),
            dangling: Arc::clone(&dangling),
            root_rules,
            core_id: 1,
        })
        .unwrap(),
    );
    settings.set("sync.enabled", "true").unwrap();
    let shared = Arc::new(SyncShared::new(settings.sync_settings()));
    let notes = Arc::new(NotesService::new(
        db_dir.clone(),
        Some(writer_handle.clone()),
        Arc::clone(&clock),
        Some(Arc::clone(&random)),
        Arc::clone(&search),
    ));
    let shared_for_hook = Arc::clone(&shared);
    let clock_for_hook = Arc::clone(&clock);
    let writer_for_hook = writer_handle.clone();
    notes.set_sync_commit_hook(Arc::new(move |mut ops, item_key| {
        if shared_for_hook.is_enabled() {
            ops.push(flash_store::WriteOp::SyncPendingMark {
                item_key,
                changed_at: clock_for_hook.now_ms() / 1000,
            });
        }
        writer_for_hook.commit(ops)
    }));
    let local = SyncLocal {
        db_dir,
        writer: Arc::new(writer_handle.clone()),
        settings,
        snippets: None,
        quicklinks: None,
        notes: Some(Arc::clone(&notes)),
        shortcuts,
        dangling,
        search,
        random,
        clock,
        shared,
        host: None,
    };
    (local, notes, writer_handle)
}

#[test]
fn sync_f2_round_trip_conflict_and_tombstone_for_notes_and_tasks() {
    let clock_a = Arc::new(CoreClock::fixed(T0));
    let clock_b = Arc::new(CoreClock::fixed(T0));
    let (local_a, notes_a, _wa) = sync_device("sync-notes-a", 1, Arc::clone(&clock_a));
    let (local_b, notes_b, _wb) = sync_device("sync-notes-b", 2, Arc::clone(&clock_b));
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct_notes")));
    server.lock().unwrap().now_s = T0 / 1000;
    let transport = FakeSyncTransport::new(Arc::clone(&server));
    let api_origin = parse_development_origin("http://127.0.0.1:8080").unwrap();

    // Device A creates a note and a task and syncs.
    let note = notes_a
        .save_note(NoteSaveInput {
            id: "",
            title: "Shared Note",
            body: "Initial body",
            pinned: true,
        })
        .unwrap();
    let task = notes_a
        .save_task(TaskSaveInput {
            id: "",
            title: "Sync Task",
            notes: "Details",
            priority: TaskPriority::High,
            due_date: "2026-12-08",
            completed: false,
        })
        .unwrap();
    let out_a = run_cycle(&local_a, &transport, &api_origin, "tok", "test");
    assert!(!out_a.failed);

    // Device B syncs and receives both the note and the task.
    let out_b = run_cycle(&local_b, &transport, &api_origin, "tok", "test");
    assert!(!out_b.failed);
    let b_notes = notes_b.list_notes().unwrap();
    assert_eq!(b_notes.len(), 1);
    assert_eq!(b_notes[0].id, note.id);
    assert_eq!(b_notes[0].title, "Shared Note");
    assert!(b_notes[0].pinned);
    let b_tasks = notes_b.list_tasks(true).unwrap();
    assert_eq!(b_tasks.len(), 1);
    assert_eq!(b_tasks[0].id, task.id);
    assert_eq!(b_tasks[0].priority, TaskPriority::High);

    // Concurrent edit conflict: A edits at T0 + 10s, B edits at T0 + 20s (B wins LWW!).
    clock_a.set_fake(T0 + 10_000);
    server.lock().unwrap().now_s = T0 / 1000 + 10;
    notes_a
        .save_note(NoteSaveInput {
            id: &note.id,
            title: "Edited on A",
            body: "Older edit",
            pinned: true,
        })
        .unwrap();
    run_cycle(&local_a, &transport, &api_origin, "tok", "test");

    clock_b.set_fake(T0 + 20_000);
    server.lock().unwrap().now_s = T0 / 1000 + 20;
    notes_b
        .save_note(NoteSaveInput {
            id: &note.id,
            title: "Edited on B",
            body: "Newer winner",
            pinned: false,
        })
        .unwrap();
    run_cycle(&local_b, &transport, &api_origin, "tok", "test");

    // Device A pulls and converges on B's newer edit; server retains losing A copy in conflicts.
    run_cycle(&local_a, &transport, &api_origin, "tok", "test");
    let a_after = notes_a.list_notes().unwrap();
    assert_eq!(a_after[0].title, "Edited on B");
    assert_eq!(a_after[0].body, "Newer winner");
    assert!(!a_after[0].pinned);

    run_conflicts_fetch(&local_a, &transport, &api_origin, "tok");
    let conflicts = local_a.shared.conflicts();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind, ItemKind::Note);
    assert_eq!(conflicts[0].title, "Edited on A");

    // Tombstone sync: A deletes the note and task; B pulls and deletes both locally.
    clock_a.set_fake(T0 + 30_000);
    server.lock().unwrap().now_s = T0 / 1000 + 30;
    notes_a.delete_note(&note.id).unwrap();
    notes_a.delete_task(&task.id).unwrap();
    run_cycle(&local_a, &transport, &api_origin, "tok", "test");
    run_cycle(&local_b, &transport, &api_origin, "tok", "test");
    assert_eq!(notes_b.list_notes().unwrap(), Vec::new());
    assert_eq!(notes_b.list_tasks(true).unwrap(), Vec::new());
}

#[test]
fn civil_date_validator_rejects_plus_signs_and_non_calendar_dates() {
    assert!(!is_valid_civil_date("2026-+1-+1"));
    assert!(!is_valid_civil_date("+026-01-01"));
    assert!(!is_valid_civil_date("+999-12-31"));
    assert!(!is_valid_civil_date("-026-01-01"));
    assert!(!is_valid_civil_date("2026-02-31"));
    assert!(!is_valid_civil_date("2025-02-29"));
    assert!(!is_valid_civil_date("2100-02-29"));
    assert!(!is_valid_civil_date("1969-12-31"));
    assert!(is_valid_civil_date("1970-01-01"));
    assert!(is_valid_civil_date("2024-02-29"));
    assert!(is_valid_civil_date("2000-02-29"));

    let today = CivilDate {
        year: 2026,
        month: 12,
        day: 6,
    };
    let rejected = parse_quick_task("Review budget 2026-+1-+1", today);
    assert_eq!(rejected.title, "Review budget 2026-+1-+1");
    assert_eq!(rejected.due_date, "");
}

#[test]
fn export_note_markdown_escapes_yaml_tabs_controls_and_line_separators() {
    let note = FlashNote {
        id: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
        title: "a\tb\nc\rd\u{2028}e\u{2029}f\x00g\x1fh\x7fi\\\"".to_owned(),
        body: "Body\n".to_owned(),
        pinned: false,
        created_at: T0,
        updated_at: T0,
    };
    let md = export_note_markdown(&note);
    assert_eq!(
        md,
        "---\ntitle: \"a\\tb c d\\u2028e\\u2029f\\u0000g\\u001fh\\u007fi\\\\\\\"\"\ncreated: 2026-12-06\nupdated: 2026-12-06\npinned: false\n---\n\nBody\n"
    );
}

#[test]
fn public_note_and_task_inputs_redact_debug_output() {
    let title_marker = "SECRET_NOTE_TITLE_MARKER";
    let body_marker = "SECRET_NOTE_BODY_MARKER";
    let task_title_marker = "SECRET_TASK_TITLE_MARKER";
    let task_notes_marker = "SECRET_TASK_NOTES_MARKER";
    let parsed_marker = "SECRET_PARSED_TITLE_MARKER";

    let note_in = NoteSaveInput {
        id: "cccccccccccccccccccccccccccccccc",
        title: title_marker,
        body: body_marker,
        pinned: true,
    };
    let note_dbg = format!("{note_in:?}");
    assert!(!note_dbg.contains(title_marker));
    assert!(!note_dbg.contains(body_marker));
    assert!(note_dbg.contains("title_len"));
    assert!(note_dbg.contains("body_len"));
    assert!(note_dbg.contains("pinned: true"));

    let task_in = TaskSaveInput {
        id: "dddddddddddddddddddddddddddddddd",
        title: task_title_marker,
        notes: task_notes_marker,
        priority: TaskPriority::High,
        due_date: "2026-12-10",
        completed: false,
    };
    let task_dbg = format!("{task_in:?}");
    assert!(!task_dbg.contains(task_title_marker));
    assert!(!task_dbg.contains(task_notes_marker));
    assert!(task_dbg.contains("title_len"));
    assert!(task_dbg.contains("notes_len"));
    assert!(task_dbg.contains("priority: High"));
    assert!(task_dbg.contains("2026-12-10"));
    assert!(task_dbg.contains("completed: false"));

    let parsed = ParsedQuickTask {
        title: parsed_marker.to_owned(),
        priority: TaskPriority::Medium,
        due_date: "2026-12-11".to_owned(),
    };
    let parsed_dbg = format!("{parsed:?}");
    assert!(!parsed_dbg.contains(parsed_marker));
    assert!(parsed_dbg.contains("title_len"));
    assert!(parsed_dbg.contains("priority: Medium"));
    assert!(parsed_dbg.contains("2026-12-11"));
}

fn sample_note_row(id: &str, title: &str, body: &str, updated_at: i64) -> FlashNoteRow {
    FlashNoteRow {
        id: id.to_owned(),
        title: title.to_owned(),
        body: body.to_owned(),
        pinned: false,
        created_at: T0,
        updated_at,
        deleted_at: None,
    }
}

fn sample_task_row(id: &str, title: &str, due_date: &str, updated_at: i64) -> FlashTaskRow {
    FlashTaskRow {
        id: id.to_owned(),
        title: title.to_owned(),
        notes: String::new(),
        priority: 1,
        due_date: due_date.to_owned(),
        completed: false,
        completed_at: None,
        created_at: T0,
        updated_at,
        deleted_at: None,
    }
}

#[test]
fn sync_apply_direct_rejects_invalid_id_and_priority_without_commit() {
    let clock = Arc::new(CoreClock::fixed(T0));
    let (_local, notes_svc, _writer) = sync_device("sync-reject-direct", 7, Arc::clone(&clock));

    let bad_id_tombstone = FlashNoteRow {
        deleted_at: Some(T0),
        ..sample_note_row("", "", "", T0)
    };
    let mut committed = false;
    let err = notes_svc
        .sync_apply_note(bad_id_tombstone, |_| {
            committed = true;
            Ok(())
        })
        .unwrap_err();
    assert!(matches!(err, Error::InvalidArgument { .. }));
    assert!(!committed);

    let bad_prio_task = FlashTaskRow {
        priority: 99,
        ..sample_task_row("11111111111111111111111111111111", "Valid", "", T0)
    };
    let err = notes_svc
        .sync_apply_task(bad_prio_task, |_| {
            committed = true;
            Ok(())
        })
        .unwrap_err();
    assert!(matches!(err, Error::InvalidArgument { .. }));
    assert!(!committed);
}

#[test]
fn apply_remote_holds_malformed_note_and_task_payloads() {
    let clock = Arc::new(CoreClock::fixed(T0));
    let (local, _notes_svc, _writer) = sync_device("sync-reject-apply", 8, Arc::clone(&clock));

    let bad_due_json = encode_task(
        &sample_task_row(
            "22222222222222222222222222222222",
            "Bad due",
            "2026-02-31",
            T0,
        ),
        "{}",
    );
    let task_outcome = apply_remote_task(
        &local,
        &ItemState::new(
            "task/22222222222222222222222222222222".to_owned(),
            1,
            T0 / 1000,
            false,
            Some(bad_due_json),
        ),
    );
    assert!(matches!(
        task_outcome,
        ApplyOutcome::Held(HeldReason::RejectedValue)
    ));

    let bad_note_json = encode_note(
        &sample_note_row("12121212121212121212121212121212", "Bad\x07Note", "ok", T0),
        "{}",
    );
    let note_outcome = apply_remote_note(
        &local,
        &ItemState::new(
            "note/12121212121212121212121212121212".to_owned(),
            1,
            T0 / 1000,
            false,
            Some(bad_note_json),
        ),
    );
    assert!(matches!(
        note_outcome,
        ApplyOutcome::Held(HeldReason::RejectedValue)
    ));
}

fn seed_malformed_remote_items(
    srv: &mut FakeSyncServerState,
    existing_note_id: &str,
    existing_task_id: &str,
    ts: i64,
) {
    let tasks = [
        ("22222222222222222222222222222222", "Bad due", "2026-02-31"),
        ("33333333333333333333333333333333", "   ", ""),
        ("44444444444444444444444444444444", "Bad\x01Title", ""),
        (existing_task_id, "Poisoned", "+026-01-01"),
    ];
    for (id, title, due) in tasks {
        let row = sample_task_row(id, title, due, T0 + 10_000);
        srv.put_item(&format!("task/{id}"), ts, Some(encode_task(&row, "{}")));
    }
    let notes = [
        ("55555555555555555555555555555555", "   ", ""),
        (existing_note_id, "Poison\x07Title", "bad"),
    ];
    for (id, title, body) in notes {
        let row = sample_note_row(id, title, body, T0 + 10_000);
        srv.put_item(&format!("note/{id}"), ts, Some(encode_note(&row, "{}")));
    }
}

#[test]
fn sync_cycle_holds_malformed_remote_notes_and_tasks_without_poisoning_state() {
    let clock = Arc::new(CoreClock::fixed(T0));
    let (local, notes_svc, _writer) = sync_device("sync-reject-cycle", 9, Arc::clone(&clock));

    let valid_note = notes_svc
        .save_note(NoteSaveInput {
            id: "",
            title: "Clean Note",
            body: "Safe body",
            pinned: false,
        })
        .unwrap();
    let valid_task = notes_svc
        .save_task(TaskSaveInput {
            id: "",
            title: "Clean Task",
            notes: "Safe notes",
            priority: TaskPriority::Low,
            due_date: "2026-12-20",
            completed: false,
        })
        .unwrap();

    // Complete an initial clean sync cycle so steady-state pull handles incoming items.
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct_malformed")));
    server.lock().unwrap().now_s = T0 / 1000;
    let transport = FakeSyncTransport::new(Arc::clone(&server));
    let api_origin = parse_development_origin("http://127.0.0.1:8080").unwrap();
    assert!(!run_cycle(&local, &transport, &api_origin, "tok", "init").failed);

    {
        let mut srv = server.lock().unwrap();
        srv.now_s = T0 / 1000 + 10;
        let ts = srv.now_s;
        seed_malformed_remote_items(&mut srv, &valid_note.id, &valid_task.id, ts);
    }

    assert!(!run_cycle(&local, &transport, &api_origin, "tok", "pull").failed);

    let reader = open_reader(&local.db_dir).unwrap();
    let held = reader.load_sync_held().unwrap();
    assert_eq!(held.len(), 6);
    assert!(
        held.iter()
            .all(|h| h.reason == HeldReason::RejectedValue as u32)
    );

    assert_eq!(notes_svc.list_notes().unwrap(), vec![valid_note.clone()]);
    assert_eq!(
        notes_svc.list_tasks(true).unwrap(),
        vec![valid_task.clone()]
    );
    let db_notes = reader.load_flash_notes(true).unwrap();
    assert_eq!(db_notes.len(), 1);
    assert_eq!(db_notes[0].title, valid_note.title);
    let db_tasks = reader.load_flash_tasks(true).unwrap();
    assert_eq!(db_tasks.len(), 1);
    assert_eq!(db_tasks[0].due_date, valid_task.due_date);
}

#[test]
fn pinned_notes_surface_in_root_search_only_when_enabled_and_keep_cold_start_lazy() {
    let clock = Arc::new(CoreClock::fixed(T0));
    let (core, rx) = notes_core("notes-pinned-root", &clock);
    // Empty root search must NOT eagerly load the SQLite notes mirror.
    let q0 = core.search(&req("", Scope::Root)).unwrap();
    let _ = next_results(&rx, q0);
    assert!(
        !core.personal.notes.as_ref().unwrap().is_loaded(),
        "empty root search must keep notes lazy"
    );

    let pinned = core
        .notes_save(NoteSaveInput {
            id: "",
            title: "Release Checklist",
            body: "Tag and verify signed build",
            pinned: true,
        })
        .unwrap();
    let _unpinned = core
        .notes_save(NoteSaveInput {
            id: "",
            title: "Release Scratchpad",
            body: "Temporary draft",
            pinned: false,
        })
        .unwrap();

    let q1 = core.search(&req("Release", Scope::Root)).unwrap();
    let (b1, rows1) = next_results(&rx, q1);
    let note_rows: Vec<(u32, _)> = rows1
        .iter()
        .enumerate()
        .filter(|(_, r)| r.plugin == PluginId::FLASH_NOTES)
        .map(|(i, r)| (u32::try_from(i).unwrap(), r))
        .collect();
    assert_eq!(
        note_rows.len(),
        1,
        "only pinned note appears in root search"
    );
    assert_eq!(note_rows[0].1.title, "Release Checklist");
    assert_eq!(note_rows[0].1.accessory, "Pinned");
    let open = core
        .activate(q1, b1, note_rows[0].0, Pick::Primary)
        .unwrap();
    assert_eq!(open.kind(), ActionKind::OpenFlashNotesWindow);
    assert_eq!(open.into_arg(), pinned.id);

    core.setting_set("notes.show_pinned_in_root", "false")
        .unwrap();
    let q2 = core.search(&req("Release", Scope::Root)).unwrap();
    let (_, rows2) = next_results(&rx, q2);
    assert!(
        !rows2.iter().any(|r| r.plugin == PluginId::FLASH_NOTES),
        "turning off notes.show_pinned_in_root hides pinned notes from root search"
    );
}
