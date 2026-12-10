//! Records, database handles and small stubs the tests feed the core.

use std::path::Path;

use flash_store::rusqlite::{Connection, OpenFlags};
use flash_store::{CivilDate, DB_FILE, WriteOp, WriterConn};

use crate::core::db_dir;
use crate::dangling::DanglingShortcuts;
use crate::error::{Error, ErrorKind};
use crate::plugins::apps::AppRecord;

/// A fixed civil date for seeding test databases before opening a core.
const SEED_DATE: CivilDate = CivilDate {
    year: 2026,
    month: 11,
    day: 25,
};

pub(crate) fn app(id: &str, name: &str) -> AppRecord {
    AppRecord {
        stable_id: id.to_owned(),
        name: name.to_owned(),
        alt_names: Vec::new(),
        launch: format!("/Applications/{name}.app"),
        icon_key: String::new(),
        modified_ms: 0,
        reveal_path: format!("/Applications/{name}.app"),
    }
}

pub(crate) fn apps() -> Vec<crate::AppRecord> {
    vec![
        app("com.apple.Safari", "Safari"),
        app("com.tinyspeck.slackmacgap", "Slack"),
    ]
}

pub(crate) fn pair(aliases: u32, hotkeys: u32) -> DanglingShortcuts {
    DanglingShortcuts { aliases, hotkeys }
}

pub(crate) fn kind<T>(result: Result<T, Error>) -> Result<T, ErrorKind> {
    result.map_err(|e| e.kind())
}

/// A no-op commit callback for plugin unit tests that exercise RAM state without a writer.
#[expect(
    clippy::unnecessary_wraps,
    reason = "stands in for the writer's commit, which can fail"
)]
pub(crate) fn ok(_ops: Vec<WriteOp>) -> Result<(), Error> {
    Ok(())
}

/// Opens a `flash-store` writer on `dir/db` with a fixed date, for seeding rows before `Core::new`.
pub(crate) fn seed_writer(dir: &Path) -> WriterConn {
    let db = db_dir(dir);
    std::fs::create_dir_all(&db).unwrap();
    flash_store::open(&db, SEED_DATE).unwrap().writer
}

/// Opens `dir/db/flash.db` read-only for inspecting persisted rows.
pub(crate) fn db_reader(dir: &Path) -> Connection {
    Connection::open_with_flags(db_dir(dir).join(DB_FILE), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
}

/// Opens `dir/db/flash.db` read-write for tampering or lock-contention tests.
pub(crate) fn db_writer(dir: &Path) -> Connection {
    Connection::open(db_dir(dir).join(DB_FILE)).unwrap()
}
