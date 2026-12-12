use std::path::Path;

use super::{ClipClear, ClipPut, RemovedClip, START_CLIPS, SetClipPinned};
use crate::migrations::STEPS;
use crate::open::{DB_FILE, WriterConn, open, open_reader, start};
use crate::test_support::{DAY, damage_pages, temp_dir, text_clip};
use crate::write::WriteOp;

fn hash(n: u8) -> [u8; 32] {
    [n; 32]
}

fn image(n: u8, at_ms: i64) -> ClipPut {
    ClipPut {
        hash: hash(n),
        kind: 2,
        text: String::new(),
        fts_body: None,
        formats: 0,
        source_app: String::new(),
        at_ms,
        width: 0,
        height: 0,
        image_text_wanted: false,
        tags: String::new(),
    }
}

fn writer(dir: &Path) -> WriterConn {
    open(dir, DAY).unwrap().writer
}

fn fts_ids(dir: &Path, query: &str) -> Vec<i64> {
    let reader = open_reader(dir).unwrap();
    let mut ids = Vec::new();
    reader
        .clip_fts_each(query, 0, |id, _, _| {
            ids.push(id);
            true
        })
        .unwrap();
    ids
}

#[test]
fn a_put_inserts_and_a_repeat_only_raises_last_used() {
    let dir = temp_dir("clip-put");
    let mut w = writer(&dir);
    w.apply(&[WriteOp::ClipPut(text_clip(1, "Invoice March", 100))])
        .unwrap();
    let mut repeat = text_clip(1, "different text", 50);
    repeat.formats = 3;
    repeat.source_app = "com.other".to_owned();
    w.apply(&[WriteOp::ClipPut(repeat)]).unwrap();
    let reader = open_reader(&dir).unwrap();
    let full = reader.clip_by_hash(&hash(1)).unwrap().unwrap();
    assert_eq!(
        (full.copied_at, full.last_used_at),
        (100, 100),
        "max, never back"
    );
    w.apply(&[WriteOp::ClipPut(text_clip(1, "again", 300))])
        .unwrap();
    let full = reader.clip_by_hash(&hash(1)).unwrap().unwrap();
    assert_eq!(full.text, "Invoice March");
    assert_eq!(full.formats, 0);
    assert_eq!(full.source_app, "com.example.editor");
    assert_eq!((full.copied_at, full.last_used_at), (100, 300));
    assert_eq!(fts_ids(&dir, "\"invoice\""), [full.id]);
    assert_eq!(fts_ids(&dir, "\"different\""), Vec::<i64>::new());
}

#[test]
fn a_touch_raises_last_used_and_a_missing_row_is_a_no_op() {
    let dir = temp_dir("clip-touch");
    let mut w = writer(&dir);
    w.apply(&[
        WriteOp::ClipPut(text_clip(1, "alpha", 100)),
        WriteOp::ClipTouch {
            hash: hash(1),
            at_ms: 500,
        },
        WriteOp::ClipTouch {
            hash: hash(1),
            at_ms: 200,
        },
        WriteOp::ClipTouch {
            hash: hash(9),
            at_ms: 900,
        },
    ])
    .unwrap();
    let reader = open_reader(&dir).unwrap();
    let full = reader.clip_by_hash(&hash(1)).unwrap().unwrap();
    assert_eq!((full.copied_at, full.last_used_at), (100, 500));
    assert!(reader.clip_by_hash(&hash(9)).unwrap().is_none());
}

#[test]
fn fts_rows_exist_only_for_text_and_files() {
    let dir = temp_dir("clip-fts-kinds");
    let mut w = writer(&dir);
    let mut files = text_clip(3, "/tmp/report.pdf\n/tmp/notes.txt", 30);
    files.kind = 3;
    w.put_clips(&[text_clip(1, "hello", 10), image(2, 20), files])
        .unwrap();
    let count: i64 = w
        .conn
        .query_row("SELECT count(*) FROM clip_fts_docsize", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 2);
    assert_eq!(fts_ids(&dir, "\"notes\"").len(), 1);
    let row = open_reader(&dir)
        .unwrap()
        .clip_head_by_hash(&hash(3))
        .unwrap()
        .unwrap();
    assert_eq!(row.line_breaks, 1);
}

#[test]
fn the_fts_index_matches_quoted_prefix_queries_and_stores_no_text() {
    let dir = temp_dir("clip-probes");
    let mut w = writer(&dir);
    w.put_clips(&[
        text_clip(1, "invoice march 2026", 1),
        text_clip(2, "foo-bar baz", 2),
        text_clip(3, "and then", 3),
        text_clip(4, "say \"hello\" there", 4),
        text_clip(5, "body:foo here", 5),
        text_clip(6, "c sharp", 6),
        text_clip(7, "ice cream", 7),
    ])
    .unwrap();
    let ids = |q: &str| fts_ids(&dir, q);
    assert_eq!(ids("\"inv\"*"), [1], "prefix after a quoted string");
    assert_eq!(
        ids("\"invoice\" \"mar\"*"),
        [1],
        "AND of a token and a prefix"
    );
    assert_eq!(ids("\"foo-ba\"*"), [2], "a phrase prefix across the hyphen");
    assert_eq!(ids("\"and\"*"), [3], "AND inside quotes is a word");
    assert_eq!(
        ids("\"say \"\"hello\"\"\"*"),
        [4],
        "a doubled quote is literal"
    );
    assert_eq!(
        ids("\"body:foo\"*"),
        [5],
        "':' inside quotes is a separator"
    );
    assert_eq!(
        ids("\"inv*\""),
        Vec::<i64>::new(),
        "'*' inside quotes is no prefix"
    );
    assert_eq!(ids("\"-foo\"*"), [5, 2], "'-' is a separator");
    assert_eq!(
        ids("\"++\"*"),
        Vec::<i64>::new(),
        "an empty phrase matches nothing"
    );
    assert_eq!(
        ids("\"++\" \"c\"*"),
        ids("\"c\"*"),
        "and is ignored next to others"
    );
    assert_eq!(
        ids("\"i\"*"),
        [7, 1],
        "one-char prefixes work, newest first"
    );
    let reader = open_reader(&dir).unwrap();
    let mut bodies = reader.conn.prepare("SELECT body FROM clip_fts").unwrap();
    let all_null = bodies
        .query_map([], |r| r.get::<_, Option<String>>(0))
        .unwrap()
        .all(|b| b.unwrap().is_none());
    assert!(all_null, "contentless: no text is stored twice");
}

#[test]
fn deletes_and_delete_all_empty_the_index() {
    let dir = temp_dir("clip-fts-delete");
    let mut w = writer(&dir);
    w.put_clips(&[text_clip(1, "alpha", 1), text_clip(2, "alpha beta", 2)])
        .unwrap();
    w.conn
        .execute("DELETE FROM clip_fts WHERE rowid = 1", [])
        .unwrap();
    assert_eq!(fts_ids(&dir, "\"alpha\""), [2]);
    w.conn
        .execute("INSERT INTO clip_fts (clip_fts) VALUES ('delete-all')", [])
        .unwrap();
    assert_eq!(fts_ids(&dir, "\"alpha\""), Vec::<i64>::new());
    w.put_clips(&[text_clip(3, "alpha gamma", 3)]).unwrap();
    w.conn.execute("DELETE FROM clip_fts", []).unwrap();
    assert_eq!(fts_ids(&dir, "\"gamma\""), Vec::<i64>::new());
}

#[test]
fn the_fts_plan_streams_without_a_temp_b_tree() {
    let dir = temp_dir("clip-plan");
    let mut w = writer(&dir);
    let puts: Vec<ClipPut> = (0..200_u8)
        .map(|n| text_clip(n, "alpha beta", i64::from(n)))
        .collect();
    w.put_clips(&puts).unwrap();
    let plan = open_reader(&dir)
        .unwrap()
        .clip_fts_plan("\"alpha\"*", 1)
        .unwrap();
    assert!(
        plan.iter().all(|line| !line.contains("TEMP B-TREE")),
        "{plan:?}"
    );
    assert!(
        plan.iter().any(|line| line.contains("clip_fts")),
        "{plan:?}"
    );
}

#[test]
fn fts_each_visits_newest_first_with_hashes_and_stops_on_false() {
    let dir = temp_dir("clip-each");
    let mut w = writer(&dir);
    w.put_clips(&[
        text_clip(1, "alpha", 10),
        text_clip(2, "alpha", 5),
        text_clip(3, "beta", 7),
    ])
    .unwrap();
    let reader = open_reader(&dir).unwrap();
    let mut seen = Vec::new();
    reader
        .clip_fts_each("\"alpha\"", 0, |id, last, h| {
            seen.push((id, last, h.to_vec()));
            true
        })
        .unwrap();
    assert_eq!(
        seen,
        [(2, 5, hash(2).to_vec()), (1, 10, hash(1).to_vec())],
        "rowid desc, not last use"
    );
    let mut visits = 0;
    reader
        .clip_fts_each("\"alpha\"", 0, |_, _, _| {
            visits += 1;
            false
        })
        .unwrap();
    assert_eq!(visits, 1);
}

#[test]
fn recent_clips_are_ordered_limited_and_report_whole_heads() {
    let dir = temp_dir("clip-recent");
    let mut w = writer(&dir);
    let long = "x".repeat(5000);
    let exact = "ş".repeat(4096);
    w.put_clips(&[
        text_clip(1, "old", 10),
        text_clip(2, &long, 30),
        text_clip(3, &exact, 20),
        text_clip(4, "tie newer id", 30),
    ])
    .unwrap();
    let reader = open_reader(&dir).unwrap();
    let (rows, _) = reader.load_recent_clips(10).unwrap();
    let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    assert_eq!(ids, [4, 2, 3, 1], "last use desc, then id desc");
    assert_eq!(rows[1].text_head.chars().count(), 4096);
    assert!(!rows[1].head_is_whole);
    assert_eq!(rows[2].text_head, exact, "4096 chars are a whole head");
    assert!(rows[2].head_is_whole);
    assert!(rows[0].head_is_whole);
    assert_eq!(rows[0].hash, hash(4));
    assert_eq!(reader.load_recent_clips(2).unwrap().0.len(), 2);
    let row = reader.clip_row_by_id(2).unwrap().unwrap();
    assert_eq!(row, rows[1]);
    assert_eq!(
        reader.clip_head_by_hash(&hash(2)).unwrap().unwrap(),
        rows[1]
    );
    assert_eq!(reader.clip_hash_formats(&hash(3)).unwrap(), Some((1, 0)));
    assert_eq!(rows[0].line_breaks, 0, "only files clips count their paths");
    assert_eq!(reader.clip_hash_formats(&hash(9)).unwrap(), None);
    assert!(reader.clip_row_by_id(99).unwrap().is_none());
}

/// A writer over a store holding a rich text clip (1, used at 10), an image (2, 20) and two text
/// clips (3 and 4, used at 30 and 40).
fn four_clips(dir: &Path) -> WriterConn {
    let mut w = writer(dir);
    let mut rich = text_clip(1, "rich alpha", 10);
    rich.formats = 3;
    w.put_clips(&[
        rich,
        image(2, 20),
        text_clip(3, "alpha three", 30),
        text_clip(4, "alpha four", 40),
    ])
    .unwrap();
    w
}

#[test]
fn remove_returns_what_it_removed_once() {
    let dir = temp_dir("clip-remove");
    let mut w = four_clips(&dir);
    assert_eq!(
        w.remove_clip(&hash(1)).unwrap(),
        Some(RemovedClip {
            hash: hash(1),
            kind: 1,
            formats: 3
        })
    );
    assert_eq!(w.remove_clip(&hash(1)).unwrap(), None);
    assert_eq!(fts_ids(&dir, "\"rich\""), Vec::<i64>::new());
}

#[test]
fn clear_by_time_returns_what_it_removed() {
    let dir = temp_dir("clip-clear-time");
    let mut w = four_clips(&dir);
    w.remove_clip(&hash(1)).unwrap();
    let removed = w.clear_clips(ClipClear::LastUsedBefore(31)).unwrap();
    let mut kinds: Vec<(u8, [u8; 32])> = removed.iter().map(|r| (r.kind, r.hash)).collect();
    kinds.sort_unstable();
    assert_eq!(kinds, [(1, hash(3)), (2, hash(2))]);
    assert_eq!(fts_ids(&dir, "\"alpha\""), [4]);
}

#[test]
fn clear_all_returns_what_was_left_and_empties_the_store() {
    let dir = temp_dir("clip-clear-all");
    let mut w = four_clips(&dir);
    w.remove_clip(&hash(1)).unwrap();
    w.clear_clips(ClipClear::LastUsedBefore(31)).unwrap();
    let removed = w.clear_clips(ClipClear::All).unwrap();
    assert_eq!(
        removed.iter().map(|r| r.hash).collect::<Vec<_>>(),
        [hash(4)]
    );
    assert_eq!(fts_ids(&dir, "\"alpha\""), Vec::<i64>::new());
    assert_eq!(
        open_reader(&dir)
            .unwrap()
            .load_recent_clips(10)
            .unwrap()
            .0
            .len(),
        0
    );
}

#[test]
fn start_loads_at_most_the_mirror_count_of_recent_clips() {
    let dir = temp_dir("clip-start");
    {
        let mut w = writer(&dir);
        let puts: Vec<ClipPut> = (0..2100_u32)
            .map(|n| {
                let mut put = text_clip(0, &format!("clip {n}"), i64::from(n));
                put.hash[..4].copy_from_slice(&n.to_le_bytes());
                put
            })
            .collect();
        w.put_clips(&puts).unwrap();
    }
    let started = start(&dir, DAY, 20_001.0, 300.0).unwrap();
    assert_eq!(started.clips.len(), START_CLIPS);
    assert_eq!(started.clips[0].text_head, "clip 2099");
    assert_eq!(started.clips[START_CLIPS - 1].text_head, "clip 100");
}

#[test]
fn a_version_two_database_migrates_and_keeps_its_rows() {
    let dir = temp_dir("clip-from-v2");
    {
        let conn = rusqlite::Connection::open(dir.join(DB_FILE)).unwrap();
        conn.execute_batch(STEPS[0].sql).unwrap();
        conn.execute_batch(STEPS[1].sql).unwrap();
        conn.execute_batch(
            "INSERT INTO frecency VALUES ('apps:a', 20000.0);
             INSERT INTO quicklink (id, name, url_template) VALUES (4, 'gh', 'https://github.com/{query}');
             PRAGMA user_version = 2;",
        )
        .unwrap();
    }
    let started = start(&dir, DAY, 20_001.0, 300.0).unwrap();
    assert!(started.moved_aside.is_none());
    assert_eq!(started.rows.frecency, vec![("apps:a".into(), 20_000.0)]);
    assert_eq!(started.quicklinks.len(), 1);
    assert_eq!(started.next_quicklink_id, 5);
    assert_eq!(started.clips.len(), 0);
    let mut w = started.writer;
    w.put_clips(&[text_clip(1, "after the upgrade", 1)])
        .unwrap();
    assert_eq!(fts_ids(&dir, "\"upgrade\"").len(), 1);
}

#[test]
fn damage_in_clip_rows_takes_the_move_aside_path() {
    let dir = temp_dir("clip-corrupt");
    {
        let mut w = writer(&dir);
        let puts: Vec<ClipPut> = (0..3000_u32)
            .map(|n| {
                let mut put = text_clip(
                    0,
                    &format!("clip number {n} {}", "pad ".repeat(20)),
                    i64::from(n),
                );
                put.hash[..4].copy_from_slice(&n.to_le_bytes());
                put
            })
            .collect();
        w.put_clips(&puts).unwrap();
    }
    damage_pages(&dir, 20..80);
    let started = start(&dir, DAY, 20_001.0, 300.0).unwrap();
    assert!(started.moved_aside.is_some());
    assert_eq!(started.clips.len(), 0);
}

#[test]
fn set_clip_pinned_enforces_cap_and_is_idempotent() {
    let dir = temp_dir("clip-pin");
    let mut w = writer(&dir);
    w.put_clips(&[
        text_clip(1, "alpha", 10),
        text_clip(2, "beta", 20),
        text_clip(3, "gamma", 30),
    ])
    .unwrap();
    assert_eq!(
        w.set_clip_pinned(&hash(9), true, 2).unwrap(),
        SetClipPinned::NotFound
    );
    assert_eq!(
        w.set_clip_pinned(&hash(1), true, 2).unwrap(),
        SetClipPinned::Updated
    );
    assert_eq!(
        w.set_clip_pinned(&hash(1), true, 2).unwrap(),
        SetClipPinned::Unchanged
    );
    assert_eq!(
        w.set_clip_pinned(&hash(2), true, 2).unwrap(),
        SetClipPinned::Updated
    );
    assert_eq!(
        w.set_clip_pinned(&hash(3), true, 2).unwrap(),
        SetClipPinned::CapReached
    );
    assert_eq!(
        w.set_clip_pinned(&hash(1), false, 2).unwrap(),
        SetClipPinned::Updated
    );
    assert_eq!(
        w.set_clip_pinned(&hash(1), false, 2).unwrap(),
        SetClipPinned::Unchanged
    );
    assert_eq!(
        w.set_clip_pinned(&hash(3), true, 2).unwrap(),
        SetClipPinned::Updated
    );
}

#[test]
fn clear_unpinned_keeps_pinned_clips_and_recent_loads_old_pins() {
    let dir = temp_dir("clip-clear-unpinned");
    let mut w = writer(&dir);
    w.put_clips(&[
        text_clip(1, "oldest pinned", 10),
        text_clip(2, "middle unpinned", 20),
        text_clip(3, "newest unpinned", 30),
    ])
    .unwrap();
    assert_eq!(
        w.set_clip_pinned(&hash(1), true, 50).unwrap(),
        SetClipPinned::Updated
    );
    let (recent, _) = open_reader(&dir).unwrap().load_recent_clips(1).unwrap();
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].hash, hash(3));
    assert!(!recent[0].pinned);
    assert_eq!(recent[1].hash, hash(1));
    assert!(recent[1].pinned);

    let removed = w
        .clear_clips(ClipClear::UnpinnedLastUsedBefore(25))
        .unwrap();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].hash, hash(2));

    let removed = w.clear_clips(ClipClear::Unpinned).unwrap();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].hash, hash(3));

    let (remaining, _) = open_reader(&dir).unwrap().load_recent_clips(10).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].hash, hash(1));
    assert!(remaining[0].pinned);
}

#[test]
fn fts_each_filters_by_kind_bitmask() {
    let dir = temp_dir("clip-fts-mask");
    let mut w = writer(&dir);
    let mut files = text_clip(2, "/tmp/alpha.txt", 20);
    files.kind = 3;
    w.put_clips(&[text_clip(1, "alpha text", 10), files])
        .unwrap();
    let reader = open_reader(&dir).unwrap();
    let mut text_only = Vec::new();
    reader
        .clip_fts_each("\"alpha\"", 1, |id, _, _| {
            text_only.push(id);
            true
        })
        .unwrap();
    assert_eq!(text_only, vec![1]);
    let mut files_only = Vec::new();
    reader
        .clip_fts_each("\"alpha\"", 4, |id, _, _| {
            files_only.push(id);
            true
        })
        .unwrap();
    assert_eq!(files_only, vec![2]);
}
