//! Persisted live command subtitle overrides (`plugin_command_meta`) set via
//! `ctx.updateCommandMetadata` (`api >= 1.11`).

use rusqlite::Transaction;

use crate::error::StoreError;
use crate::open::ReaderConn;

/// One persisted command metadata override row from `plugin_command_meta`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCommandMetaRow {
    /// Plugin identifier (`author/name`).
    pub plugin_id: String,
    /// Command identifier inside the plugin (or empty string for the plugin root row).
    pub command_id: String,
    /// Dynamic subtitle text shown in the root launcher list.
    pub subtitle: String,
    /// Last update timestamp in Unix milliseconds.
    pub updated_at: i64,
}

const UPSERT_SQL: &str =
    "INSERT INTO plugin_command_meta (plugin_id, command_id, subtitle, updated_at)
VALUES (?1, ?2, ?3, ?4)
ON CONFLICT(plugin_id, command_id) DO UPDATE SET
    subtitle = excluded.subtitle,
    updated_at = excluded.updated_at";

const DELETE_ONE_SQL: &str =
    "DELETE FROM plugin_command_meta WHERE plugin_id = ?1 AND command_id = ?2";

const DELETE_PLUGIN_SQL: &str = "DELETE FROM plugin_command_meta WHERE plugin_id = ?1";

pub(crate) fn put_plugin_command_meta(
    tx: &Transaction<'_>,
    plugin_id: &str,
    command_id: &str,
    subtitle: &str,
    updated_at: i64,
) -> Result<(), rusqlite::Error> {
    tx.prepare_cached(UPSERT_SQL)?
        .execute((plugin_id, command_id, subtitle, updated_at))?;
    Ok(())
}

pub(crate) fn delete_plugin_command_meta(
    tx: &Transaction<'_>,
    plugin_id: &str,
    command_id: &str,
) -> Result<(), rusqlite::Error> {
    tx.prepare_cached(DELETE_ONE_SQL)?
        .execute((plugin_id, command_id))?;
    Ok(())
}

pub(crate) fn clear_plugin_command_meta_for_plugin(
    tx: &Transaction<'_>,
    plugin_id: &str,
) -> Result<(), rusqlite::Error> {
    tx.prepare_cached(DELETE_PLUGIN_SQL)?.execute([plugin_id])?;
    Ok(())
}

impl ReaderConn {
    /// Loads every persisted plugin command metadata override row.
    pub fn load_plugin_command_meta(&self) -> Result<Vec<PluginCommandMetaRow>, StoreError> {
        let map_err = |e| StoreError::sqlite("loading plugin command metadata", e);
        let mut stmt = self
            .db()
            .prepare(
                "SELECT plugin_id, command_id, subtitle, updated_at
                 FROM plugin_command_meta
                 ORDER BY plugin_id, command_id",
            )
            .map_err(map_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(PluginCommandMetaRow {
                    plugin_id: row.get(0)?,
                    command_id: row.get(1)?,
                    subtitle: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            })
            .map_err(map_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(map_err)?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use crate::open::{open, open_reader};
    use crate::test_support::{DAY, temp_dir};
    use crate::write::WriteOp;

    #[test]
    fn plugin_command_meta_round_trips_and_clears() {
        let dir = temp_dir("plugin_command_meta");
        let mut opened = open(&dir, DAY).unwrap();
        opened
            .writer
            .apply(&[
                WriteOp::PluginCommandMetaPut {
                    plugin_id: "acme/gh".to_owned(),
                    command_id: "prs".to_owned(),
                    subtitle: "3 open PRs".to_owned(),
                    updated_at: 100,
                },
                WriteOp::PluginCommandMetaPut {
                    plugin_id: "acme/gh".to_owned(),
                    command_id: "issues".to_owned(),
                    subtitle: "5 issues".to_owned(),
                    updated_at: 101,
                },
            ])
            .unwrap();
        let reader = open_reader(&dir).unwrap();
        let rows = reader.load_plugin_command_meta().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].command_id, "issues");
        assert_eq!(rows[1].subtitle, "3 open PRs");

        opened
            .writer
            .apply(&[WriteOp::PluginCommandMetaDelete {
                plugin_id: "acme/gh".to_owned(),
                command_id: "issues".to_owned(),
            }])
            .unwrap();
        assert_eq!(reader.load_plugin_command_meta().unwrap().len(), 1);

        opened
            .writer
            .apply(&[WriteOp::PluginCommandMetaClearPlugin {
                plugin_id: "acme/gh".to_owned(),
            }])
            .unwrap();
        assert_eq!(reader.load_plugin_command_meta().unwrap(), Vec::new());
    }
}
