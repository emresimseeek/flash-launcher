//! Rows whose TEXT column is not UTF-8: skipped and counted, never
//! fatal, never deleted; the next id is above them; a repeat copy heals a clip.

use rusqlite::Connection;

use crate::open::{DB_FILE, open, open_reader, start};
use crate::test_support::{DAY, temp_dir, text_clip};
use crate::write::WriteOp;

const NOW_DAYS: f64 = 20_417.0;

fn tamper(dir: &std::path::Path, sql: &str) {
    Connection::open(dir.join(DB_FILE))
        .unwrap()
        .execute_batch(sql)
        .unwrap();
}

fn count(dir: &std::path::Path, table: &str) -> i64 {
    Connection::open(dir.join(DB_FILE))
        .unwrap()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn an_unreadable_snippet_is_skipped_counted_and_its_id_never_reused() {
    let dir = temp_dir("unreadable-snippets");
    let mut w = open(&dir, DAY).unwrap().writer;
    let ops: Vec<WriteOp> = (1..=4)
        .map(|id| WriteOp::SnippetPut {
            id,
            name: format!("n{id}"),
            keyword: format!("@@k{id};"),
            text: "t".into(),
            tags: String::new(),
            sync_id: None,
        })
        .collect();
    w.apply(&ops).unwrap();
    drop(w);
    tamper(
        &dir,
        "UPDATE snippet SET text = CAST(x'ff' AS TEXT) WHERE id = 2; \
         UPDATE snippet SET keyword = CAST(x'c3' AS TEXT) WHERE id = 3; \
         UPDATE snippet SET name = CAST(x'ff' AS TEXT) WHERE id = 4;",
    );
    let (rows, next, skipped) = open_reader(&dir).unwrap().load_snippets().unwrap();
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![1]);
    assert_eq!(skipped, 3);
    assert_eq!(next, 5, "above the skipped id 4");
    let started = start(&dir, DAY, NOW_DAYS, 300.0).unwrap();
    assert_eq!(started.skipped.snippets, 3);
    assert_eq!(started.next_snippet_id, 5);
    drop(started);
    assert_eq!(count(&dir, "snippet"), 4, "skipped rows stay on disk");
}

#[test]
fn an_unreadable_quicklink_is_skipped_and_counted() {
    let dir = temp_dir("unreadable-quicklinks");
    let mut w = open(&dir, DAY).unwrap().writer;
    let ops: Vec<WriteOp> = (1..=3)
        .map(|id| WriteOp::QuicklinkPut {
            id,
            name: format!("q{id}"),
            url_template: "https://x/{query}".into(),
            open_with: String::new(),
            tags: String::new(),
            sync_id: None,
            opens_in: 0,
            prefer_existing_tab: false,
        })
        .collect();
    w.apply(&ops).unwrap();
    drop(w);
    tamper(
        &dir,
        "UPDATE quicklink SET name = CAST(x'ff' AS TEXT) WHERE id = 1; \
         UPDATE quicklink SET url_template = CAST(x'c3' AS TEXT) WHERE id = 3;",
    );
    let (rows, next, skipped) = open_reader(&dir).unwrap().load_quicklinks().unwrap();
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2]);
    assert_eq!((skipped, next), (2, 4));
}

#[test]
fn unreadable_ranking_rows_are_skipped_and_counted() {
    let dir = temp_dir("unreadable-ranking");
    drop(open(&dir, DAY).unwrap());
    tamper(
        &dir,
        "INSERT INTO frecency VALUES ('apps:a', 30000.0), (CAST(x'ff' AS TEXT), 30000.0); \
         INSERT INTO query_picks VALUES (CAST(x'ff' AS TEXT), 'apps:a', 30000.0), \
         ('s', 'apps:a', 30000.0);",
    );
    let rows = open_reader(&dir).unwrap().load_ranking().unwrap();
    assert_eq!(rows.frecency.len(), 1);
    assert_eq!(rows.picks.len(), 1);
    assert_eq!(rows.unreadable, 2);
    assert_eq!(
        start(&dir, DAY, NOW_DAYS, 300.0).unwrap().skipped.ranking,
        2
    );
}

#[test]
fn unreadable_clips_are_skipped_at_load_and_none_at_run_time() {
    let dir = temp_dir("unreadable-clips");
    let mut w = open(&dir, DAY).unwrap().writer;
    w.put_clips(&[
        text_clip(1, "one", 1),
        text_clip(2, "two", 2),
        text_clip(3, "three", 3),
    ])
    .unwrap();
    drop(w);
    tamper(
        &dir,
        "UPDATE clip SET text = CAST(x'ff' AS TEXT) WHERE id = 1; \
         UPDATE clip SET source_app = CAST(x'c3' AS TEXT) WHERE id = 2;",
    );
    let reader = open_reader(&dir).unwrap();
    let (rows, skipped) = reader.load_recent_clips(10).unwrap();
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![3]);
    assert_eq!(skipped, 2);
    assert!(reader.clip_by_hash(&[1; 32]).unwrap().is_none());
    assert!(reader.clip_head_by_hash(&[2; 32]).unwrap().is_none());
    assert!(reader.clip_row_by_id(1).unwrap().is_none());
    assert!(reader.clip_row_by_id(3).unwrap().is_some());
    assert_eq!(start(&dir, DAY, NOW_DAYS, 300.0).unwrap().skipped.clips, 2);
}

#[test]
fn a_repeat_of_a_readable_clip_only_touches_it() {
    let dir = temp_dir("heal-readable");
    let mut w = open(&dir, DAY).unwrap().writer;
    w.put_clips(&[text_clip(1, "first", 1)]).unwrap();
    let mut again = text_clip(1, "first", 9);
    again.source_app = "com.other".into();
    w.put_clips(&[again]).unwrap();
    drop(w);
    let full = open_reader(&dir)
        .unwrap()
        .clip_by_hash(&[1; 32])
        .unwrap()
        .unwrap();
    assert_eq!(full.source_app, "com.example.editor", "first seen wins");
    assert_eq!((full.copied_at, full.last_used_at), (1, 9));
}

#[test]
fn a_repeat_heals_a_clip_with_bad_text_or_source_app_and_its_fts_row() {
    for column in ["text", "source_app"] {
        let dir = temp_dir(&format!("heal-{column}"));
        let mut w = open(&dir, DAY).unwrap().writer;
        w.put_clips(&[text_clip(1, "kiwi juice", 1)]).unwrap();
        drop(w);
        tamper(
            &dir,
            &format!("UPDATE clip SET {column} = CAST(x'ff' AS TEXT) WHERE id = 1"),
        );
        let mut w = open(&dir, DAY).unwrap().writer;
        w.put_clips(&[text_clip(1, "kiwi juice", 5)]).unwrap();
        drop(w);
        let reader = open_reader(&dir).unwrap();
        let full = reader.clip_by_hash(&[1; 32]).unwrap().unwrap();
        assert_eq!(
            (
                full.text.as_str(),
                full.source_app.as_str(),
                full.last_used_at
            ),
            ("kiwi juice", "com.example.editor", 5),
            "{column}"
        );
        let mut hits = Vec::new();
        reader
            .clip_fts_each("\"kiwi\"", 0, |id, _, _| {
                hits.push(id);
                true
            })
            .unwrap();
        assert_eq!(hits, vec![1], "one FTS row for the healed clip ({column})");
        assert_eq!(count(&dir, "clip"), 1);
    }
}

#[test]
fn a_clip_whose_bad_bytes_lie_past_the_head_is_skipped_at_load() {
    let dir = temp_dir("unreadable-clip-tail");
    let long = "k".repeat(5000);
    let mut w = open(&dir, DAY).unwrap().writer;
    w.put_clips(&[text_clip(1, &long, 1), text_clip(2, "two", 2)])
        .unwrap();
    drop(w);
    tamper(
        &dir,
        "UPDATE clip SET text = CAST(CAST(text AS BLOB) || x'ff' AS TEXT) WHERE id = 1",
    );
    let (kind, head_ok): (String, bool) = Connection::open(dir.join(DB_FILE))
        .unwrap()
        .query_row(
            "SELECT typeof(text), CAST(substr(text, 1, 4096) AS BLOB) = CAST(substr(?1, 1, 4096) AS BLOB) \
             FROM clip WHERE id = 1",
            [&long],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (kind.as_str(), head_ok),
        ("text", true),
        "a TEXT row with a valid head"
    );
    let reader = open_reader(&dir).unwrap();
    let (rows, skipped) = reader.load_recent_clips(10).unwrap();
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2]);
    assert_eq!(skipped, 1);
    assert!(reader.clip_head_by_hash(&[1; 32]).unwrap().is_none());
    assert_eq!(start(&dir, DAY, NOW_DAYS, 300.0).unwrap().skipped.clips, 1);
}

#[test]
fn the_newest_clip_use_counts_unreadable_rows_too() {
    let dir = temp_dir("newest-clip-use");
    let mut w = open(&dir, DAY).unwrap().writer;
    assert_eq!(open_reader(&dir).unwrap().newest_clip_use().unwrap(), None);
    w.put_clips(&[text_clip(1, "one", 1), text_clip(2, "two", 2)])
        .unwrap();
    drop(w);
    tamper(
        &dir,
        "UPDATE clip SET text = CAST(x'ff' AS TEXT), last_used_at = 9 WHERE id = 1",
    );
    assert_eq!(
        open_reader(&dir).unwrap().newest_clip_use().unwrap(),
        Some(9)
    );
}
