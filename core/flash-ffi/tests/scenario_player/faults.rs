//! Fault steps: Rust only, through `rusqlite` and `std::fs`.
//! Offline kinds need the core of that data dir freed; `snapshot_copy` and `chmod` under
//! `${root}` are the two live kinds. Every assertion after a fault goes through the bridge, except
//! the on-disk checks of the `inspect` kind.
#![expect(
    clippy::unwrap_used,
    reason = "player helpers fail the scenario loudly on bad library output"
)]

use std::path::{Path, PathBuf};

use flash_index::build::{BASE_FILE, TEMP_FILE};
use flash_index::format::{CHECKSUMMED_LEN as CHECKSUMMED, HEADER_LEN as IDX_HEADER_LEN};
use flash_index::journal::{BATCH_HEAD_LEN, HEADER_LEN as JOURNAL_HEADER_LEN, JOURNAL_FILE};
use rusqlite::Connection;

use super::format::{Expect, Step, Text};
use super::player::{Out, Player, lock_access, restore_access};

/// Default SQLite page size, used when overwriting database pages to trigger corruption recovery.
const SQLITE_PAGE_BYTES: usize = 4096;
/// First database page overwritten by `damage_pages`, well past the SQLite header.
const DAMAGE_START_PAGE: usize = 10;
/// Exclusive end page overwritten by `damage_pages`.
const DAMAGE_END_PAGE: usize = 20;
/// Number of filler rows inserted so `flash.db` spans more than [`DAMAGE_END_PAGE`] pages.
const DAMAGE_ROWS: usize = 20_000;
/// Repeats of `"not a database\n"` (> 4 KiB) so the file is larger than one SQLite page.
const NOT_A_DB_REPEATS: usize = 274;
/// Number of oldest seeded clips tagged with the unique search word in `seed_clips`.
const SEED_UNIQUE_CLIPS: u32 = 5;

fn db(data: &Path) -> PathBuf {
    data.join("db").join("flash.db")
}

fn index(data: &Path) -> PathBuf {
    data.join("index")
}

fn io<T>(r: std::io::Result<T>, what: &Path) -> Result<T, String> {
    r.map_err(|e| format!("{}: {e}", what.display()))
}

fn sq<T>(r: rusqlite::Result<T>) -> Result<T, String> {
    r.map_err(|e| format!("sqlite: {e}"))
}

/// Byte offsets of every batch in a journal: header, then `len u32, cursor u64, sum u64` and `len`
/// body bytes per batch.
fn batches(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = JOURNAL_HEADER_LEN;
    while at + BATCH_HEAD_LEN <= bytes.len() {
        let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        if at + BATCH_HEAD_LEN + len > bytes.len() {
            break;
        }
        out.push((at, BATCH_HEAD_LEN + len));
        at += BATCH_HEAD_LEN + len;
    }
    out
}

fn step_path_utf8<'a>(step: &'a Step, what: &str) -> Result<&'a str, String> {
    match &step.path {
        Some(Text::Utf8(s)) => Ok(s),
        _ => Err(format!("{what} needs a path")),
    }
}

pub fn run(p: &mut Player<'_>, step: &Step, label: usize) -> Out {
    let kind = step.kind.as_deref().ok_or("fault needs kind")?;
    let is_live = matches!(kind, "snapshot_copy")
        || (kind == "chmod"
            && step
                .path
                .as_ref()
                .is_some_and(|t| matches!(t, Text::Utf8(s) if s.starts_with("${root}"))));
    if !is_live && p.core_running(label) {
        return Err(format!("offline fault {kind:?} needs the core freed first"));
    }
    let data = p.data_dir(label).to_path_buf();
    let e = step.expect.clone().unwrap_or_default();
    match kind {
        "sql" | "seed_clips" | "damage_pages" | "not_a_database" | "remember_db" => {
            run_db(p, step, &data, kind)
        }
        "index_flip_byte"
        | "index_truncate"
        | "index_old_format"
        | "journal_garbage"
        | "journal_other_generation"
        | "journal_corrupt_middle"
        | "index_tmp_leftover"
        | "index_as_dir" => run_index(&data, kind),
        "snapshot_copy" | "chmod" | "touch" | "remove" => run_fs(p, step, label, kind),
        "inspect" => run_inspect(p, &data, &e),
        other => Err(format!("unknown fault kind {other:?}")),
    }
}

fn run_db(p: &mut Player<'_>, step: &Step, data: &Path, kind: &str) -> Out {
    match kind {
        "sql" => {
            let sql = p.expand(step.sql.as_deref().ok_or("sql fault needs sql")?)?;
            let conn = sq(Connection::open(db(data)))?;
            sq(conn.execute_batch(&sql))?;
        }
        "seed_clips" => seed_clips(p, step, data)?,
        "damage_pages" => {
            {
                let conn = sq(Connection::open(db(data)))?;
                sq(conn.execute_batch(&format!(
                    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {DAMAGE_ROWS}) \
                     INSERT OR IGNORE INTO frecency SELECT 'apps:filler' || i, 30000.0 FROM n; \
                     PRAGMA wal_checkpoint(TRUNCATE);"
                )))?;
            }
            let path = db(data);
            let mut bytes = io(std::fs::read(&path), &path)?;
            if bytes.len() <= DAMAGE_END_PAGE * SQLITE_PAGE_BYTES {
                return Err(format!("flash.db has only {} bytes", bytes.len()));
            }
            bytes[DAMAGE_START_PAGE * SQLITE_PAGE_BYTES..DAMAGE_END_PAGE * SQLITE_PAGE_BYTES]
                .fill(0xa5);
            io(std::fs::write(&path, &bytes), &path)?;
        }
        "not_a_database" => {
            let path = db(data);
            for side in ["-wal", "-shm"] {
                let _ = std::fs::remove_file(path.with_file_name(format!("flash.db{side}")));
            }
            io(
                std::fs::write(&path, "not a database\n".repeat(NOT_A_DB_REPEATS)),
                &path,
            )?;
        }
        "remember_db" => {
            let path = db(data);
            p.remembered = Some(io(std::fs::read(&path), &path)?);
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn seed_clips(p: &Player<'_>, step: &Step, data: &Path) -> Out {
    // `rows` good text clips with FTS rows, newer than anything stored: the start-up load
    // (newest 2000) then never reaches older rows.
    let rows = step.rows.ok_or("seed_clips needs rows")?;
    let word = p.expand(match &step.text {
        Some(Text::Utf8(s)) => s,
        _ => return Err("seed_clips needs text (the unique word of the oldest 5)".into()),
    })?;
    let mut conn = sq(Connection::open(db(data)))?;
    let tx = sq(conn.transaction())?;
    let base: i64 = sq(
        tx.query_row("SELECT coalesce(max(last_used_at), 0) FROM clip", [], |r| {
            r.get(0)
        }),
    )?;
    for i in 0..rows {
        let body = if i < SEED_UNIQUE_CLIPS {
            format!("seed {i} {word}")
        } else {
            format!("seed {i} filler")
        };
        let mut hash = [0_u8; 32];
        hash[..4].copy_from_slice(&i.to_le_bytes());
        hash[31] = 0x5e;
        let at = base + 1000 + i64::from(i);
        sq(tx.execute(
            "INSERT INTO clip (kind, text, hash, formats, source_app, copied_at, last_used_at) VALUES (1, ?1, ?2, 0, '', ?3, ?3)",
            rusqlite::params![body, &hash[..], at],
        ))?;
        let id = tx.last_insert_rowid();
        sq(tx.execute(
            "INSERT INTO clip_fts (rowid, body) VALUES (?1, ?2)",
            rusqlite::params![id, body],
        ))?;
    }
    sq(tx.commit())
}

fn run_index(data: &Path, kind: &str) -> Out {
    match kind {
        "index_flip_byte" => {
            let path = index(data).join(BASE_FILE);
            let mut bytes = io(std::fs::read(&path), &path)?;
            bytes[20] ^= 0x01;
            io(std::fs::write(&path, &bytes), &path)?;
        }
        "index_truncate" => {
            let path = index(data).join(BASE_FILE);
            let bytes = io(std::fs::read(&path), &path)?;
            io(std::fs::write(&path, &bytes[..bytes.len() / 2]), &path)?;
        }
        "index_old_format" => {
            let path = index(data).join(BASE_FILE);
            let mut bytes = io(std::fs::read(&path), &path)?;
            bytes[8..12].copy_from_slice(&0_u32.to_le_bytes());
            let sum = flash_index::hash::hash(&bytes[..CHECKSUMMED]);
            bytes[CHECKSUMMED..IDX_HEADER_LEN].copy_from_slice(&sum.to_le_bytes());
            io(std::fs::write(&path, &bytes), &path)?;
        }
        "journal_garbage" => {
            let path = index(data).join(JOURNAL_FILE);
            let mut bytes = io(std::fs::read(&path), &path)?;
            bytes.extend_from_slice(&[0x5a; 7]);
            io(std::fs::write(&path, &bytes), &path)?;
        }
        "journal_other_generation" => {
            let path = index(data).join(JOURNAL_FILE);
            let mut bytes = io(std::fs::read(&path), &path)?;
            let generation = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
            bytes[16..24].copy_from_slice(&(generation + 7).to_le_bytes());
            let sum = flash_index::hash::hash(&bytes[..24]);
            bytes[24..JOURNAL_HEADER_LEN].copy_from_slice(&sum.to_le_bytes());
            io(std::fs::write(&path, &bytes), &path)?;
        }
        "journal_corrupt_middle" => {
            let path = index(data).join(JOURNAL_FILE);
            let mut bytes = io(std::fs::read(&path), &path)?;
            let b = batches(&bytes);
            if b.len() < 3 {
                return Err(format!("the journal holds {} batches, not 3", b.len()));
            }
            let (at, len) = b[1];
            bytes[at + len - 1] ^= 0xff;
            io(std::fs::write(&path, &bytes), &path)?;
        }
        "index_tmp_leftover" => {
            let path = index(data).join(TEMP_FILE);
            io(std::fs::write(&path, b"FLASHIDX half written"), &path)?;
        }
        "index_as_dir" => {
            let path = index(data).join(BASE_FILE);
            let _ = std::fs::remove_file(&path);
            io(std::fs::create_dir_all(path.join("inside")), &path)?;
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn run_fs(p: &mut Player<'_>, step: &Step, label: usize, kind: &str) -> Out {
    match kind {
        "snapshot_copy" => {
            let from = p.path(step.from.as_deref().ok_or("snapshot_copy needs from")?)?;
            let to = p.path(step.to.as_deref().ok_or("snapshot_copy needs to")?)?;
            let to_label = usize::from(to == p.data_dir(1));
            if p.core_running(to_label) && to_label != label {
                return Err("snapshot_copy: the target core must not run".into());
            }
            io(std::fs::create_dir_all(to.join("db")), &to)?;
            for file in ["flash.db", "flash.db-wal", "flash.db-shm"] {
                let src = from.join("db").join(file);
                if src.exists() {
                    io(std::fs::copy(&src, to.join("db").join(file)), &src)?;
                }
            }
        }
        "chmod" => {
            let path = p.path(step_path_utf8(step, "chmod")?)?;
            match step.mode.as_deref() {
                // Undoes this path's latest lock; the player undoes any left at the end anyway.
                Some("restore") => {
                    if let Some(at) = p.chmods.iter().rposition(|(q, _)| *q == path) {
                        let (q, saved) = p.chmods.remove(at);
                        restore_access(&q, saved);
                    }
                }
                Some(mode) => {
                    let saved = lock_access(&path, mode)?;
                    p.chmods.push((path, saved));
                }
                None => return Err("chmod needs a mode".into()),
            }
        }
        "touch" | "remove" => {
            let path = p.path(step_path_utf8(step, kind)?)?;
            if kind == "touch" {
                if let Some(parent) = path.parent() {
                    io(std::fs::create_dir_all(parent), parent)?;
                }
                io(std::fs::write(&path, b""), &path)?;
            } else {
                io(std::fs::remove_file(&path), &path)?;
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn run_inspect(p: &Player<'_>, data: &Path, e: &Expect) -> Out {
    for f in e.exists.iter().flatten() {
        let path = p.path(f)?;
        if !path.exists() {
            return Err(format!("{} does not exist", path.display()));
        }
    }
    for f in e.missing.iter().flatten() {
        let path = p.path(f)?;
        if path.exists() {
            return Err(format!("{} exists", path.display()));
        }
    }
    if let Some(m) = &e.matching_files {
        let dir = p.path(&m.dir)?;
        let n = io(std::fs::read_dir(&dir), &dir)?
            .flatten()
            .filter(|d| d.file_name().to_string_lossy().starts_with(&m.prefix))
            .count();
        if n != m.count as usize {
            return Err(format!(
                "{n} files start with {:?} in {}, expected {}",
                m.prefix,
                dir.display(),
                m.count
            ));
        }
    }
    if let Some(r) = &e.rows_on_disk {
        let conn = sq(Connection::open(db(data)))?;
        let n: i64 = sq(
            conn.query_row(&format!("SELECT count(*) FROM {}", r.table), [], |row| {
                row.get(0)
            }),
        )?;
        if n != r.count {
            return Err(format!(
                "{n} rows in {} on disk, expected {}",
                r.table, r.count
            ));
        }
    }
    if e.unchanged == Some(true) {
        let path = db(data);
        let now = io(std::fs::read(&path), &path)?;
        if p.remembered.as_deref() != Some(now.as_slice()) {
            return Err("flash.db changed".into());
        }
    }
    Ok(())
}
