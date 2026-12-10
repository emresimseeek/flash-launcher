//! Custom window commands and window layouts, owned by the windows plugin.
//! Nothing here logs names, app identities or geometry; counts only.

use std::collections::HashMap;

use rusqlite::Transaction;

use crate::error::StoreError;
use crate::open::{ReaderConn, load_rows, text_of};

const UPSERT_WINDOW_COMMAND: &str = "INSERT INTO window_command \
    (id, name, anchor, width, width_unit, height, height_unit, offset_x, offset_x_unit, offset_y, offset_y_unit) \
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) \
    ON CONFLICT (id) DO UPDATE SET \
    name = excluded.name, anchor = excluded.anchor, \
    width = excluded.width, width_unit = excluded.width_unit, \
    height = excluded.height, height_unit = excluded.height_unit, \
    offset_x = excluded.offset_x, offset_x_unit = excluded.offset_x_unit, \
    offset_y = excluded.offset_y, offset_y_unit = excluded.offset_y_unit";
const DELETE_WINDOW_COMMAND: &str = "DELETE FROM window_command WHERE id = ?1";

const UPSERT_WINDOW_LAYOUT: &str = "INSERT INTO window_layout (id, name, others) VALUES (?1, ?2, ?3) \
    ON CONFLICT (id) DO UPDATE SET name = excluded.name, others = excluded.others";
const RENAME_WINDOW_LAYOUT: &str = "UPDATE window_layout SET name = ?2 WHERE id = ?1";
const DELETE_WINDOW_LAYOUT_ENTRIES: &str = "DELETE FROM window_layout_entry WHERE layout_id = ?1";
const INSERT_WINDOW_LAYOUT_ENTRY: &str = "INSERT INTO window_layout_entry \
    (layout_id, position, app, display, x, y, width, height, opens_app) \
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";
const DELETE_WINDOW_LAYOUT: &str = "DELETE FROM window_layout WHERE id = ?1";

/// Longest custom window command or layout name in Unicode scalars.
const MAX_NAME_CHARS: usize = 64;
/// Longest app identity in a layout entry, in UTF-8 bytes.
const MAX_APP_BYTES: usize = 1024;
/// Largest valid anchor index (`BOTTOM_RIGHT`).
const MAX_ANCHOR: i64 = 8;
/// Largest valid length unit (`POINTS`).
const MAX_UNIT: i64 = 1;
/// Largest valid percent value for a size or offset.
const MAX_PERCENT: f64 = 100.0;
/// Largest valid point value for a size or offset.
const MAX_POINTS: f64 = 100_000.0;
/// Largest valid layout `others` mode (`MINIMIZE`).
const MAX_OTHERS: i64 = 1;

/// One stored custom window command.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowCommandRow {
    /// Never reused, even after the row is deleted (`AUTOINCREMENT`).
    pub id: i64,
    /// Trimmed display name.
    pub name: String,
    /// Anchor index (`0..=8`).
    pub anchor: u32,
    /// Width value.
    pub width: f64,
    /// Width unit (`0` percent, `1` points).
    pub width_unit: u32,
    /// Height value.
    pub height: f64,
    /// Height unit (`0` percent, `1` points).
    pub height_unit: u32,
    /// Horizontal offset value.
    pub offset_x: f64,
    /// Horizontal offset unit (`0` percent, `1` points).
    pub offset_x_unit: u32,
    /// Vertical offset value.
    pub offset_y: f64,
    /// Vertical offset unit (`0` percent, `1` points).
    pub offset_y_unit: u32,
}

/// One stored window layout entry.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowLayoutEntryRow {
    /// Zero-based order within the layout.
    pub position: u32,
    /// App identity (bundle id on macOS, AUMID or path on Windows).
    pub app: String,
    /// Display slot index in left-to-right, top-to-bottom order.
    pub display: u32,
    /// Fractional left edge of the visible frame.
    pub x: f64,
    /// Fractional top edge of the visible frame.
    pub y: f64,
    /// Fractional width of the visible frame.
    pub width: f64,
    /// Fractional height of the visible frame.
    pub height: f64,
    /// Whether applying the layout opens the app when it is not running.
    pub opens_app: bool,
}

/// One stored window layout with its ordered entries.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowLayoutRow {
    /// Never reused, even after the row is deleted (`AUTOINCREMENT`).
    pub id: i64,
    /// Trimmed display name.
    pub name: String,
    /// What to do with other windows (`0` leave alone, `1` minimize).
    pub others: u32,
    /// Ordered entries.
    pub entries: Vec<WindowLayoutEntryRow>,
}

fn valid_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= MAX_NAME_CHARS
        && !trimmed.chars().any(char::is_control)
}

fn valid_size(value: f64, unit: i64) -> bool {
    value.is_finite()
        && value > 0.0
        && match unit {
            0 => value <= MAX_PERCENT,
            1 => value <= MAX_POINTS,
            _ => false,
        }
}

fn valid_offset(value: f64, unit: i64) -> bool {
    value.is_finite()
        && match unit {
            0 => (-MAX_PERCENT..=MAX_PERCENT).contains(&value),
            1 => (-MAX_POINTS..=MAX_POINTS).contains(&value),
            _ => false,
        }
}

pub(crate) fn put_window_command(
    tx: &Transaction<'_>,
    row: &WindowCommandRow,
) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_WINDOW_COMMAND)?.execute((
        row.id,
        &row.name,
        i64::from(row.anchor),
        row.width,
        i64::from(row.width_unit),
        row.height,
        i64::from(row.height_unit),
        row.offset_x,
        i64::from(row.offset_x_unit),
        row.offset_y,
        i64::from(row.offset_y_unit),
    ))?;
    Ok(())
}

pub(crate) fn delete_window_command(tx: &Transaction<'_>, id: i64) -> rusqlite::Result<()> {
    tx.prepare_cached(DELETE_WINDOW_COMMAND)?.execute([id])?;
    Ok(())
}

pub(crate) fn put_window_layout(
    tx: &Transaction<'_>,
    row: &WindowLayoutRow,
) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_WINDOW_LAYOUT)?
        .execute((row.id, &row.name, i64::from(row.others)))?;
    tx.prepare_cached(DELETE_WINDOW_LAYOUT_ENTRIES)?
        .execute([row.id])?;
    let mut insert = tx.prepare_cached(INSERT_WINDOW_LAYOUT_ENTRY)?;
    for entry in &row.entries {
        insert.execute((
            row.id,
            i64::from(entry.position),
            &entry.app,
            i64::from(entry.display),
            entry.x,
            entry.y,
            entry.width,
            entry.height,
            i64::from(entry.opens_app),
        ))?;
    }
    Ok(())
}

pub(crate) fn rename_window_layout(
    tx: &Transaction<'_>,
    id: i64,
    name: &str,
) -> rusqlite::Result<()> {
    tx.prepare_cached(RENAME_WINDOW_LAYOUT)?
        .execute((id, name))?;
    Ok(())
}

pub(crate) fn delete_window_layout(tx: &Transaction<'_>, id: i64) -> rusqlite::Result<()> {
    tx.prepare_cached(DELETE_WINDOW_LAYOUT_ENTRIES)?
        .execute([id])?;
    tx.prepare_cached(DELETE_WINDOW_LAYOUT)?.execute([id])?;
    Ok(())
}

impl ReaderConn {
    /// Every readable custom window command by id, the next id and how many rows were skipped
    /// because a text is not UTF-8 or a field is out of range.
    pub fn load_window_commands(&self) -> Result<(Vec<WindowCommandRow>, i64, u64), StoreError> {
        load_rows(
            self.db(),
            "loading window commands",
            "SELECT id, name, anchor, width, width_unit, height, height_unit, \
             offset_x, offset_x_unit, offset_y, offset_y_unit \
             FROM window_command ORDER BY id",
            "window_command",
            |row| {
                let Some(name) = text_of(row.get_ref(1)?) else {
                    return Ok(None);
                };
                let anchor: i64 = row.get(2)?;
                let width: f64 = row.get(3)?;
                let width_unit: i64 = row.get(4)?;
                let height: f64 = row.get(5)?;
                let height_unit: i64 = row.get(6)?;
                let offset_x: f64 = row.get(7)?;
                let horiz_unit: i64 = row.get(8)?;
                let offset_y: f64 = row.get(9)?;
                let vert_unit: i64 = row.get(10)?;
                if !valid_name(&name)
                    || !(0..=MAX_ANCHOR).contains(&anchor)
                    || !(0..=MAX_UNIT).contains(&width_unit)
                    || !(0..=MAX_UNIT).contains(&height_unit)
                    || !(0..=MAX_UNIT).contains(&horiz_unit)
                    || !(0..=MAX_UNIT).contains(&vert_unit)
                    || !valid_size(width, width_unit)
                    || !valid_size(height, height_unit)
                    || !valid_offset(offset_x, horiz_unit)
                    || !valid_offset(offset_y, vert_unit)
                {
                    return Ok(None);
                }
                Ok(Some(WindowCommandRow {
                    id: row.get(0)?,
                    name: name.trim().to_owned(),
                    anchor: u32::try_from(anchor).unwrap_or(0),
                    width,
                    width_unit: u32::try_from(width_unit).unwrap_or(0),
                    height,
                    height_unit: u32::try_from(height_unit).unwrap_or(0),
                    offset_x,
                    offset_x_unit: u32::try_from(horiz_unit).unwrap_or(0),
                    offset_y,
                    offset_y_unit: u32::try_from(vert_unit).unwrap_or(0),
                }))
            },
        )
    }

    /// Every readable window layout with its valid entries, the next id and how many layout or
    /// entry rows were skipped because a text is not UTF-8 or a field is out of range.
    pub fn load_window_layouts(&self) -> Result<(Vec<WindowLayoutRow>, i64, u64), StoreError> {
        let (mut layouts, next, mut skipped) = load_rows(
            self.db(),
            "loading window layouts",
            "SELECT id, name, others FROM window_layout ORDER BY id",
            "window_layout",
            |row| {
                let Some(name) = text_of(row.get_ref(1)?) else {
                    return Ok(None);
                };
                let others: i64 = row.get(2)?;
                if !valid_name(&name) || !(0..=MAX_OTHERS).contains(&others) {
                    return Ok(None);
                }
                Ok(Some(WindowLayoutRow {
                    id: row.get(0)?,
                    name: name.trim().to_owned(),
                    others: u32::try_from(others).unwrap_or(0),
                    entries: Vec::new(),
                }))
            },
        )?;
        let load = |e| StoreError::sqlite("loading window layout entries", e);
        let mut by_layout: HashMap<i64, Vec<WindowLayoutEntryRow>> = HashMap::new();
        let mut stmt = self
            .db()
            .prepare(
                "SELECT layout_id, position, app, display, x, y, width, height, opens_app \
                 FROM window_layout_entry ORDER BY layout_id, position",
            )
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        while let Some(row) = cursor.next().map_err(load)? {
            let layout_id: i64 = row.get(0).map_err(load)?;
            let position: i64 = row.get(1).map_err(load)?;
            let Some(app) = text_of(row.get_ref(2).map_err(load)?) else {
                skipped += 1;
                continue;
            };
            let display: i64 = row.get(3).map_err(load)?;
            let x: f64 = row.get(4).map_err(load)?;
            let y: f64 = row.get(5).map_err(load)?;
            let width: f64 = row.get(6).map_err(load)?;
            let height: f64 = row.get(7).map_err(load)?;
            let opens_app: i64 = row.get(8).map_err(load)?;
            let valid = (0..=i64::from(u32::MAX)).contains(&position)
                && !app.is_empty()
                && app.len() <= MAX_APP_BYTES
                && (0..=i64::from(u32::MAX)).contains(&display)
                && x.is_finite()
                && y.is_finite()
                && width.is_finite()
                && height.is_finite()
                && width > 0.0
                && height > 0.0
                && (0..=1).contains(&opens_app);
            if !valid {
                skipped += 1;
                continue;
            }
            by_layout
                .entry(layout_id)
                .or_default()
                .push(WindowLayoutEntryRow {
                    position: u32::try_from(position).unwrap_or(0),
                    app,
                    display: u32::try_from(display).unwrap_or(0),
                    x,
                    y,
                    width,
                    height,
                    opens_app: opens_app != 0,
                });
        }
        for layout in &mut layouts {
            if let Some(entries) = by_layout.remove(&layout.id) {
                layout.entries = entries;
            }
        }
        Ok((layouts, next, skipped))
    }
}

#[cfg(test)]
mod tests {
    use super::{WindowCommandRow, WindowLayoutEntryRow, WindowLayoutRow};
    use crate::open::{open, open_reader};
    use crate::test_support::{DAY, temp_dir};
    use crate::write::WriteOp;

    fn sample_command(id: i64, name: &str) -> WindowCommandRow {
        WindowCommandRow {
            id,
            name: name.to_owned(),
            anchor: 3,
            width: 60.0,
            width_unit: 0,
            height: 100.0,
            height_unit: 0,
            offset_x: 0.0,
            offset_x_unit: 0,
            offset_y: 0.0,
            offset_y_unit: 0,
        }
    }

    #[test]
    fn window_commands_round_trip_and_keep_sequence() {
        let dir = temp_dir("win-cmd-rt");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[
            WriteOp::WindowCommandPut(sample_command(1, "Left 60")),
            WriteOp::WindowCommandPut(sample_command(4, "Right 40")),
        ])
        .unwrap();
        w.apply(&[WriteOp::WindowCommandDelete { id: 4 }]).unwrap();
        let (rows, next, skipped) = open_reader(&dir).unwrap().load_window_commands().unwrap();
        assert_eq!(rows, vec![sample_command(1, "Left 60")]);
        assert_eq!(next, 5);
        assert_eq!(skipped, 0);
    }

    #[test]
    fn window_layouts_round_trip_and_replace_entries() {
        let dir = temp_dir("win-layout-rt");
        let mut w = open(&dir, DAY).unwrap().writer;
        let layout = WindowLayoutRow {
            id: 1,
            name: "Coding".into(),
            others: 0,
            entries: vec![WindowLayoutEntryRow {
                position: 0,
                app: "com.apple.Terminal".into(),
                display: 0,
                x: 0.0,
                y: 0.0,
                width: 0.5,
                height: 1.0,
                opens_app: true,
            }],
        };
        w.apply(&[WriteOp::WindowLayoutPut(layout.clone())])
            .unwrap();
        w.apply(&[WriteOp::WindowLayoutRename {
            id: 1,
            name: "Dev".into(),
        }])
        .unwrap();
        let (rows, next, skipped) = open_reader(&dir).unwrap().load_window_layouts().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Dev");
        assert_eq!(rows[0].entries, layout.entries);
        assert_eq!(next, 2);
        assert_eq!(skipped, 0);

        w.apply(&[WriteOp::WindowLayoutDelete { id: 1 }]).unwrap();
        let (rows, next, _) = open_reader(&dir).unwrap().load_window_layouts().unwrap();
        assert_eq!(rows, Vec::new());
        assert_eq!(next, 2);
    }
}
