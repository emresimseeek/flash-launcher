//! Unit tests for text tools 2, arguments, clipboard tools, QR codes, and import/export/backup.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use flash_search::Key;

use crate::abi::{Pick, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, KeyDecision};
use crate::error::ErrorKind;
use crate::export::ExportKind;
use crate::import::{ImportFile, ImportSource, ImportStatus};
use crate::plugins::clipboard::{ClipItem, ClipKind};
use crate::plugins::quicklinks::QuicklinkInput;
use crate::plugins::quicklinks_link::{QUICKLINK_LINK_KIND_PATH, QUICKLINK_LINK_KIND_URL};
use crate::plugins::snippets::{SnippetInput, SnippetRenderRequest};
use crate::row_actions::{ROW_ACTION_FLAG_IN_SUBLIST, RowActionKind};
use crate::search::SearchRequest;
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::records::app;
use crate::test_support::start::{T0, config, temp_dir_in};
use crate::test_support::wait::wait_for;

fn full_config(dir: &Path, clock: &Arc<CoreClock>, sink: Option<crate::EventSink>) -> CoreConfig {
    let mut cfg = config(dir, sink, clock);
    cfg.home_dir = Some(dir.to_path_buf());
    cfg.snippet_templates = true;
    cfg.text_records = true;
    cfg.snippet_expansion_modes = true;
    cfg.arguments = true;
    cfg.clip_actions = true;
    cfg.clip_tools = true;
    cfg.qr_decode = true;
    cfg.qr_codes = true;
    cfg.selected_text = true;
    cfg.fallbacks = true;
    cfg.random_key = Some([0x7A; 32]);
    cfg
}

fn core_full(name: &str) -> (Core, Receiver<Got>, Arc<CoreClock>, std::path::PathBuf) {
    let dir = temp_dir_in("text-tools", name);
    let clock = Arc::new(CoreClock::fixed(T0));
    let (sink, rx) = channel_sink();
    let core = Core::new(full_config(&dir, &clock, Some(sink))).unwrap();
    core.apps_sync(&[
        app("com.apple.Safari", "Safari"),
        app("com.microsoft.VSCode", "Visual Studio Code"),
    ])
    .unwrap();
    (core, rx, clock, dir)
}

fn search_scope(
    core: &Core,
    rx: &Receiver<Got>,
    scope: Scope,
    text: &str,
    tag: &str,
) -> (u64, u64, Vec<Row>) {
    let qno = core
        .search(&SearchRequest {
            text,
            scope,
            plugin: "",
            clip_kinds: 0,
            limit: 50,
            offset: 0,
            tag,
        })
        .unwrap();
    match wait_for(
        rx,
        |g| matches!(g, Got::Results { query_no, .. } if *query_no == qno),
    ) {
        Got::Results {
            query_no,
            block_no,
            rows,
            ..
        } => (query_no, block_no, rows),
        other => panic!("unexpected event {other:?}"),
    }
}

fn render_req<'a>(args: Option<&'a [&'a str]>) -> SnippetRenderRequest<'a> {
    SnippetRenderRequest {
        utc_offset_s: 0,
        date_words: "",
        flags: 0,
        argument_values: args,
    }
}

#[test]
fn snippet_and_quicklink_tags_empty_keyword_and_scopes() {
    let (core, rx, _clock, _dir) = core_full("records-scopes");
    let sid1 = core
        .snippet_put(&SnippetInput {
            id: 0,
            name: "Signature",
            keyword: "",
            text: "Best regards",
            tags: "Work\nwork\nEmail",
        })
        .unwrap();
    let sid2 = core
        .snippet_put(&SnippetInput {
            id: 0,
            name: "Personal",
            keyword: ";me",
            text: "Hello",
            tags: "Home",
        })
        .unwrap();
    let list = core.snippets().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, sid1);
    assert_eq!(list[0].keyword, "");
    assert_eq!(list[0].tags, "Work\nEmail");
    assert!(!list[0].is_disabled);
    assert_eq!(list[1].id, sid2);

    let (_, _, rows) = search_scope(&core, &rx, Scope::Snippets, "", "WORK");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Signature");

    let qid = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "Notes Dir",
            link: "~/notes/{argument name=\"Topic\"}",
            open_with: "com.microsoft.VSCode",
            tags: "Dev",
            opens_in: 0,
            prefer_existing_tab: false,
        })
        .unwrap();
    let qlist = core.quicklinks().unwrap();
    assert_eq!(qlist.len(), 1);
    assert_eq!(qlist[0].id, qid);
    assert_eq!(qlist[0].open_with, "com.microsoft.VSCode");
    assert!(!qlist[0].is_app_missing);

    let target = core
        .link_target("~/notes/{argument name=\"Topic\"}")
        .unwrap();
    assert_eq!(target.kind, QUICKLINK_LINK_KIND_PATH);
    assert!(target.target.ends_with("/notes"));
    let url_target = core
        .link_target("https://example.com/search?q={query}")
        .unwrap();
    assert_eq!(url_target.kind, QUICKLINK_LINK_KIND_URL);
    assert_eq!(url_target.target, "https:");

    let (_, _, qrows) = search_scope(&core, &rx, Scope::Quicklinks, "", "dev");
    assert_eq!(qrows.len(), 1);
}

#[test]
fn delimiter_expansion_within_words_and_arguments() {
    let (core, _rx, _clock, _dir) = core_full("expansion-args");
    core.setting_set("snippets.expansion", "\"after_delimiter_keep\"")
        .unwrap();
    core.setting_set("snippets.within_words", "false").unwrap();
    let sid = core
        .snippet_put(&SnippetInput {
            id: 0,
            name: "Greet",
            keyword: "hi",
            text: "Hello {argument name=\"Who\" default=\"World\"}!",
            tags: "",
        })
        .unwrap();
    // Mid-word "chi " must NOT fire when within_words = false.
    for c in "chi ".chars() {
        assert_eq!(core.key_typed(Key::Char(c)).unwrap(), KeyDecision::None);
    }
    // After space delimiter, "hi " fires ExpandArgumentsThenKey.
    assert_eq!(core.key_typed(Key::Char('h')).unwrap(), KeyDecision::None);
    assert_eq!(core.key_typed(Key::Char('i')).unwrap(), KeyDecision::None);
    match core.key_typed(Key::Char(' ')).unwrap() {
        KeyDecision::ExpandArgumentsThenKey { erase, snippet_id } => {
            assert_eq!(erase, 3);
            assert_eq!(snippet_id.as_ref(), sid.to_string());
        }
        other => panic!("expected ExpandArgumentsThenKey, got {other:?}"),
    }

    let args = core.item_arguments(&format!("snippets:{sid}")).unwrap();
    assert_eq!(args.len(), 1);
    assert_eq!(args[0].name, "Who");
    assert_eq!(args[0].default_value, "World");
    assert!(!args[0].is_required);

    let rendered = core
        .snippet_render(
            "Hello {argument name=\"Who\" default=\"World\"}!",
            &render_req(Some(&["Ada"])),
        )
        .unwrap();
    assert_eq!(rendered.text, "Hello Ada!");

    let qr_args = core.item_arguments("commands:text.qr_code").unwrap();
    assert_eq!(qr_args.len(), 1);
    assert_eq!(qr_args[0].name, "Text");
    assert!(qr_args[0].is_required);

    let qid = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "Search",
            link: "https://example.com/{argument name=\"Repo\"}/{argument name=\"Issue\"}",
            open_with: "com.apple.Safari",
            tags: "",
            opens_in: 0,
            prefer_existing_tab: false,
        })
        .unwrap();
    let rq = core
        .quicklink_render(qid, &render_req(Some(&["flash", "42"])))
        .unwrap();
    assert_eq!(rq.link, "https://example.com/flash/42");
    assert_eq!(rq.kind, QUICKLINK_LINK_KIND_URL);
    assert_ne!(rq.launch, "");
}

#[test]
fn clipboard_tools_title_recent_delete_paste_as_and_sequence() {
    let (core, rx, clock, _dir) = core_full("clip-tools");
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Text,
        text: "first clip",
        source_app: "Notes",
        rtf: b"{\\rtf1 first}",
        html: b"<b>first</b>",
        png: &[],
        paths: &[],
    })
    .unwrap();
    clock.set_fake(T0 + 600_000); // +10 minutes
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Text,
        text: "second clip",
        source_app: "Notes",
        rtf: &[],
        html: &[],
        png: &[],
        paths: &[],
    })
    .unwrap();
    core.flush(std::time::Duration::from_secs(2)).unwrap();

    let (qno, bno, rows) = search_scope(&core, &rx, Scope::Clipboard, "", "");
    assert_eq!(rows.len(), 2);
    let newest_key = core.row_item_key(qno, bno, 0).unwrap();
    let newest_id = newest_key.strip_prefix("clipboard:").unwrap();
    let older_key = core.row_item_key(qno, bno, 1).unwrap();

    // Rename newest clip and search by custom title.
    core.clip_set_title(newest_id, "Meeting Notes").unwrap();
    let (_, _, titled_rows) = search_scope(&core, &rx, Scope::Clipboard, "meeting", "");
    assert_eq!(titled_rows.len(), 1);
    assert_eq!(titled_rows[0].title, "Meeting Notes");

    // Check Paste as... sublist actions on older (rich) clip.
    let (qno2, bno2, _) = search_scope(&core, &rx, Scope::Clipboard, "", "");
    let actions = core.row_actions(qno2, bno2, 1).unwrap();
    assert!(actions.iter().any(|a| a.kind == RowActionKind::RenameClip));
    assert!(actions.iter().any(|a| a.kind == RowActionKind::PasteAs));
    assert!(actions.iter().any(|a| a.kind == RowActionKind::ShowQrCode));
    assert!(
        actions
            .iter()
            .any(|a| { a.flags & ROW_ACTION_FLAG_IN_SUBLIST != 0 && a.pick == Pick::PasteRtf })
    );
    let paste_rtf = core.activate(qno2, bno2, 1, Pick::PasteRtf).unwrap();
    assert!(matches!(paste_rtf, Action::PasteClipAs(ref s) if s.ends_with("\nrtf")));

    // Advance clock 10 minutes and add one fresh clip so only the fresh clip is within 5 minutes.
    clock.set_fake(T0 + 1_200_000);
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Text,
        text: "third fresh clip",
        source_app: "Notes",
        rtf: &[],
        html: &[],
        png: &[],
        paths: &[],
    })
    .unwrap();
    core.flush(std::time::Duration::from_secs(2)).unwrap();
    assert_eq!(core.clip_recent_windows().unwrap().len(), 5);
    let removed = core.clip_delete_recent(5 * 60 * 1000).unwrap();
    assert_eq!(removed, 1);
    let (_, _, after_rows) = search_scope(&core, &rx, Scope::Clipboard, "", "");
    assert_eq!(after_rows.len(), 2);
    let _ = older_key;
}

#[test]
fn import_export_and_backup_restore_round_trip() {
    let (core, _rx, _clock, dir) = core_full("import-export");
    let raycast_json = br#"[
        {"name": "Addr", "keyword": ";addr", "text": "123 Main St"},
        {"name": "Addr", "keyword": ";addr", "text": "123 Main St"},
        {"name": "Conflict", "keyword": ";addr", "text": "Other text"}
    ]"#;
    let preview = core
        .import_preview(
            ImportSource::File,
            &[ImportFile {
                name: "snippets.json",
                bytes: raycast_json,
            }],
        )
        .unwrap();
    assert_eq!(preview.counts.added, 1);
    assert_eq!(preview.counts.duplicates, 1);
    assert_eq!(preview.counts.without_keyword, 1);
    assert_eq!(preview.items[2].status, ImportStatus::WithoutKeyword);
    assert_eq!(preview.items[0].kind, RecordKind::Snippet);
    // Preview wrote nothing.
    assert_eq!(core.snippets().unwrap().len(), 0);

    let applied = core
        .import_apply(
            ImportSource::File,
            &[ImportFile {
                name: "snippets.json",
                bytes: raycast_json,
            }],
        )
        .unwrap();
    assert_eq!(applied.counts.added, 1);
    assert_eq!(applied.counts.without_keyword, 1);
    assert_eq!(core.snippets().unwrap().len(), 2);

    // Export snippets JSON & backup JSON.
    let exported_sn = core.export(ExportKind::SnippetsJson).unwrap();
    assert_eq!(exported_sn.file_name, "Flash Snippets.json");
    assert!(exported_sn.bytes.contains("123 Main St"));

    let backup = core.export(ExportKind::Backup).unwrap();
    assert!(backup.file_name.starts_with("Flash Backup "));

    // Mutate state, then restore backup and verify state + safety copy.
    let extra_id = core
        .snippet_put(&SnippetInput {
            id: 0,
            name: "Extra",
            keyword: ";extra",
            text: "Extra text",
            tags: "",
        })
        .unwrap();
    assert_eq!(core.snippets().unwrap().len(), 3);
    assert!(extra_id > 0);

    let counts = core.backup_restore(backup.bytes.as_bytes()).unwrap();
    assert_eq!(counts.added, 2);
    assert_eq!(counts.config_skipped, 0);
    assert_eq!(core.snippets().unwrap().len(), 2);
    assert!(dir.join("backups").exists());

    // Invalid config_toml inside backup is rejected before touching anything.
    let bad_backup = backup.bytes.replace(
        "\"config_toml\": \"",
        "\"config_toml\": \"[core]\\nlearning = 123\\n",
    );
    let err = core.backup_restore(bad_backup.as_bytes()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::ConfigInvalid);
    assert_eq!(core.snippets().unwrap().len(), 2);
}

#[test]
fn privacy_logs_never_leak_user_content_or_qr_payloads() {
    let capture = crate::test_log::capture();
    let (core, _rx, _clock, _dir) = core_full("privacy-logs");
    let secret_name = "SECRET_SNIPPET_NAME_991";
    let secret_kw = ";secretkw991";
    let secret_text = "SECRET_BODY_VALUE_991";
    let secret_tag = "SECRETTAG991";
    let secret_title = "SECRET_CLIP_TITLE_991";
    let secret_qr = "SECRET_QR_PAYLOAD_991";

    let _ = core
        .snippet_put(&SnippetInput {
            id: 0,
            name: secret_name,
            keyword: secret_kw,
            text: secret_text,
            tags: secret_tag,
        })
        .unwrap();
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Text,
        text: "clip body 991",
        source_app: "Notes",
        rtf: &[],
        html: &[],
        png: &[],
        paths: &[],
    })
    .unwrap();
    core.flush(std::time::Duration::from_secs(2)).unwrap();
    let _ = crate::qr::encode(secret_qr).unwrap();
    let backup = core.export(ExportKind::Backup).unwrap();
    let _ = core.backup_restore(backup.bytes.as_bytes()).unwrap();

    let logs = capture.all_lines().join("\n");
    for forbidden in [
        secret_name,
        secret_kw,
        secret_text,
        secret_tag,
        secret_title,
        secret_qr,
    ] {
        assert!(
            !logs.contains(forbidden),
            "log leaked sensitive value: {forbidden}\nlogs:\n{logs}"
        );
    }
}

#[test]
fn fallback_quicklink_handles_extended_placeholders_and_open_with() {
    let (core, rx, _clock, _dir) = core_full("fallback-ql");
    let id_ext = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "Dated Search",
            link: "https://example.com/?q={query}&d={date}",
            open_with: "",
            tags: "",
            opens_in: 0,
            prefer_existing_tab: false,
        })
        .unwrap();
    let id_app = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "Safari Search",
            link: "https://example.com/?q={query}",
            open_with: "com.apple.Safari",
            tags: "",
            opens_in: 0,
            prefer_existing_tab: false,
        })
        .unwrap();

    let (qno, bno, rows) = search_scope(&core, &rx, Scope::Root, "zzzz_no_match_xyz", "");
    let mut saw_ext = false;
    let mut saw_app = false;
    let key_ext = format!("fallbacks:quicklinks:{id_ext}");
    let key_app = format!("fallbacks:quicklinks:{id_app}");
    for row in 0..rows.len() {
        let row_u32 = u32::try_from(row).unwrap_or(0);
        let key = core.row_item_key(qno, bno, row_u32).ok();
        if key.as_deref() == Some(key_ext.as_str()) {
            let act = core.activate(qno, bno, row_u32, Pick::Primary).unwrap();
            assert_eq!(
                act,
                Action::OpenQuicklink(format!("{id_ext}\nzzzz_no_match_xyz"))
            );
            saw_ext = true;
        }
        if key.as_deref() == Some(key_app.as_str()) {
            let act = core.activate(qno, bno, row_u32, Pick::Primary).unwrap();
            assert_eq!(
                act,
                Action::OpenWith(
                    "/Applications/Safari.app\nhttps://example.com/?q=zzzz_no_match_xyz".into()
                )
            );
            saw_app = true;
        }
    }
    assert!(saw_ext && saw_app);
}

#[test]
fn backup_restore_keeps_id_counters_monotonic() {
    let (core, _rx, _clock, _dir) = core_full("restore-monotonic");
    let s1 = core
        .snippet_put(&SnippetInput {
            id: 0,
            name: "One",
            keyword: "!one",
            text: "first",
            tags: "",
        })
        .unwrap();
    let q1 = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "QOne",
            link: "https://one.example",
            open_with: "",
            tags: "",
            opens_in: 0,
            prefer_existing_tab: false,
        })
        .unwrap();
    let early_backup = core.export(ExportKind::Backup).unwrap();

    // Create higher IDs after the backup was taken.
    let s2 = core
        .snippet_put(&SnippetInput {
            id: 0,
            name: "Two",
            keyword: "!two",
            text: "second",
            tags: "",
        })
        .unwrap();
    let s3 = core
        .snippet_put(&SnippetInput {
            id: 0,
            name: "Three",
            keyword: "!three",
            text: "third",
            tags: "",
        })
        .unwrap();
    let q2 = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "QTwo",
            link: "https://two.example",
            open_with: "",
            tags: "",
            opens_in: 0,
            prefer_existing_tab: false,
        })
        .unwrap();
    assert!(s3 > s2 && s2 > s1 && q2 > q1);

    let _ = core.backup_restore(early_backup.bytes.as_bytes()).unwrap();
    let s_after = core
        .snippet_put(&SnippetInput {
            id: 0,
            name: "After",
            keyword: "!after",
            text: "after",
            tags: "",
        })
        .unwrap();
    let q_after = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "QAfter",
            link: "https://after.example",
            open_with: "",
            tags: "",
            opens_in: 0,
            prefer_existing_tab: false,
        })
        .unwrap();
    assert!(
        s_after > s3,
        "snippet id counter moved backwards: {s_after} <= {s3}"
    );
    assert!(
        q_after > q2,
        "quicklink id counter moved backwards: {q_after} <= {q2}"
    );
}

#[test]
fn item_arguments_rejects_malformed_key_even_when_feature_disabled() {
    let dir = temp_dir_in("text-tools", "item-args-disabled");
    let clock = Arc::new(CoreClock::fixed(T0));
    let mut cfg = config(&dir, None, &clock);
    cfg.arguments = false;
    let core = Core::new(cfg).unwrap();
    let err = core.item_arguments("no_colon_here").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    assert_eq!(core.item_arguments("snippets:1").unwrap().len(), 0);
}

#[test]
fn import_conflict_resolution_matches_keyword_set_modes() {
    let (core, _rx, _clock, _dir) = core_full("import-conflicts");
    // Immediately mode: `sig` conflicts with `sig2` (prefix), while `xsig` (not a prefix) is allowed.
    let imm_json = br#"[
        {"name":"Base","keyword":"sig","text":"one"},
        {"name":"PrefixClash","keyword":"sig2","text":"two"},
        {"name":"SuffixAllowed","keyword":"xsig","text":"three"}
    ]"#;
    let preview_imm = core
        .import_preview(
            ImportSource::File,
            &[ImportFile {
                name: "imm.json",
                bytes: imm_json,
            }],
        )
        .unwrap();
    assert_eq!(preview_imm.counts.added, 2);
    assert_eq!(preview_imm.counts.without_keyword, 1);
    assert_eq!(preview_imm.items[0].status, ImportStatus::New);
    assert_eq!(preview_imm.items[1].status, ImportStatus::WithoutKeyword);
    assert_eq!(preview_imm.items[2].status, ImportStatus::New);

    // AfterDelimiterKeep mode: `sig` vs `sig.x` conflicts (delimiter-continued pair).
    core.setting_set("snippets.expansion", "\"after_delimiter_keep\"")
        .unwrap();
    let delim_json = br#"[
        {"name":"Base","keyword":"sig","text":"one"},
        {"name":"DelimClash","keyword":"sig.x","text":"two"},
        {"name":"NonDelimOk","keyword":"sig2","text":"three"}
    ]"#;
    let preview_delim = core
        .import_preview(
            ImportSource::File,
            &[ImportFile {
                name: "delim.json",
                bytes: delim_json,
            }],
        )
        .unwrap();
    assert_eq!(preview_delim.counts.added, 2);
    assert_eq!(preview_delim.counts.without_keyword, 1);
    assert_eq!(preview_delim.items[0].status, ImportStatus::New);
    assert_eq!(preview_delim.items[1].status, ImportStatus::WithoutKeyword);
    assert_eq!(preview_delim.items[2].status, ImportStatus::New);
}

#[test]
fn backup_restore_rollback_preserves_sync_ids() {
    let (core, _rx, _clock, dir) = core_full("restore-rollback-sync-id");
    let s1 = core
        .snippet_put(&SnippetInput {
            id: 0,
            name: "Synced Snippet",
            keyword: "!syncs",
            text: "hello sync",
            tags: "work",
        })
        .unwrap();
    let q1 = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "Synced Link",
            link: "https://sync.example/{query}",
            open_with: "",
            tags: "work",
            opens_in: 0,
            prefer_existing_tab: false,
        })
        .unwrap();

    // Assign cloud sync_ids in SQLite directly, as the sync engine does.
    let writer = core.writer_handle().unwrap();
    writer
        .commit(vec![
            flash_store::WriteOp::SnippetSetSyncId {
                id: s1,
                sync_id: "sync-snip-uuid-1".to_owned(),
            },
            flash_store::WriteOp::QuicklinkSetSyncId {
                id: q1,
                sync_id: "sync-ql-uuid-1".to_owned(),
            },
        ])
        .unwrap();

    let backup = core.export(ExportKind::Backup).unwrap();

    // Block config.toml atomic write by placing a directory at config.toml.tmp so
    // `settings.replace_raw` fails after `writer.restore_backup` has already run.
    let blocker = dir.join(crate::settings::CONFIG_TMP);
    std::fs::create_dir_all(&blocker).unwrap();

    let err = core.backup_restore(backup.bytes.as_bytes()).unwrap_err();
    assert!(
        matches!(err, crate::Error::Io { .. }),
        "expected Io error, got {err:?}"
    );

    let _ = std::fs::remove_dir_all(&blocker);

    let reader = flash_store::open_reader(&dir.join("db")).unwrap();
    let (snippets, _, _) = reader.load_snippets().unwrap();
    let (quicklinks, _, _) = reader.load_quicklinks().unwrap();
    let restored_snippet = snippets.iter().find(|r| r.id == s1).unwrap();
    let restored_quicklink = quicklinks.iter().find(|r| r.id == q1).unwrap();
    assert_eq!(
        restored_snippet.sync_id.as_deref(),
        Some("sync-snip-uuid-1"),
        "rollback must preserve snippet sync_id"
    );
    assert_eq!(
        restored_quicklink.sync_id.as_deref(),
        Some("sync-ql-uuid-1"),
        "rollback must preserve quicklink sync_id"
    );
}
