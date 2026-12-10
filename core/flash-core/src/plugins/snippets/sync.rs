//! Sync helpers on [`SnippetsPlugin`]: record id lookup, bulk assignment, and sync-origin
//! upsert/remove.

use std::sync::Arc;

use flash_store::{SnippetRow, WriteOp};

use super::view::{Item, SnippetsView};
use super::{
    KEY_PREFIX, MAX_SNIPPETS, NO_ID_LEFT, SnippetsPlugin, check_keyword_field, check_text, put_op,
};
use crate::error::Error;
use crate::plugins::user_items;
use crate::tags::normalize_tags;

impl SnippetsPlugin {
    /// Snapshot of all snippets as [`SnippetRow`]s including their `sync_id`.
    #[must_use]
    pub(crate) fn sync_rows(&self) -> Vec<SnippetRow> {
        self.current
            .load()
            .items()
            .map(|item| SnippetRow {
                id: item.id,
                name: item.name,
                keyword: item.keyword,
                text: item.text.to_string(),
                tags: item.tags,
                sync_id: item.sync_id,
            })
            .collect()
    }

    /// Returns the `sync_id` of snippet `id`, if assigned.
    #[must_use]
    pub(crate) fn sync_id_of(&self, id: i64) -> Option<String> {
        let view = self.current.load();
        let index = view.index_of(id)?;
        view.entries[index].item.sync_id.clone()
    }

    /// Assigns a `sync_id` to every snippet currently missing one in one writer commit.
    pub(crate) fn assign_missing_sync_ids(
        &self,
        mut make_id: impl FnMut() -> String,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<Vec<(i64, String)>, Error> {
        let _next = self.ids.lock();
        let current = self.current.load_full();
        let mut ops = Vec::new();
        let mut assigned = Vec::new();
        let mut items: Vec<Item> = current.items().collect();
        for item in &mut items {
            if item.sync_id.is_none() {
                let id = make_id();
                ops.push(WriteOp::SnippetSetSyncId {
                    id: item.id,
                    sync_id: id.clone(),
                });
                assigned.push((item.id, id.clone()));
                item.sync_id = Some(id);
            }
        }
        if ops.is_empty() {
            return Ok(assigned);
        }
        let mode = self.current_expansion_mode();
        let candidate = SnippetsView::build_with(items, mode, self.features.arguments);
        commit(ops)?;
        self.current.store(Arc::new(candidate));
        Ok(assigned)
    }

    /// Replaces the `sync_id` of an existing local snippet (used during first-sync deduplication).
    pub(crate) fn set_sync_id(
        &self,
        local_id: i64,
        sync_id: String,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let _next = self.ids.lock();
        let current = self.current.load_full();
        let mut found = false;
        let mut items: Vec<Item> = current.items().collect();
        for item in &mut items {
            if item.id == local_id {
                item.sync_id = Some(sync_id.clone());
                found = true;
            }
        }
        if !found {
            return Err(Error::NotFound { what: "snippet" });
        }
        let mode = self.current_expansion_mode();
        let candidate = SnippetsView::build_with(items, mode, self.features.arguments);
        commit(vec![WriteOp::SnippetSetSyncId {
            id: local_id,
            sync_id,
        }])?;
        self.current.store(Arc::new(candidate));
        Ok(())
    }

    /// Applies a remote snippet upsert by `sync_id`. Conflicting keywords are stored and disabled
    /// per the load rule rather than refused.
    pub(crate) fn sync_upsert<'k>(
        &self,
        sync_id: &str,
        input: super::SnippetInput<'_>,
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<i64, Error> {
        let name = user_items::check_name(input.name, "snippet name")?;
        if !input.keyword.is_empty() {
            check_keyword_field(input.keyword)?;
        }
        check_text(input.text)?;
        let tags = normalize_tags(input.tags, "snippet tags")?;
        let mut next = self.ids.lock();
        let current = self.current.load_full();
        let mode = self.current_expansion_mode();
        if let Some(existing) = current
            .entries
            .iter()
            .find(|e| e.item.sync_id.as_deref() == Some(sync_id))
        {
            let id = existing.item.id;
            let updated = Item {
                id,
                name: name.to_owned(),
                keyword: input.keyword.to_owned(),
                text: Arc::from(input.text),
                tags,
                sync_id: Some(sync_id.to_owned()),
            };
            let op = put_op(&updated);
            let items = current
                .items()
                .map(|i| if i.id == id { updated.clone() } else { i })
                .collect();
            let candidate = SnippetsView::build_with(items, mode, self.features.arguments);
            commit(vec![op])?;
            self.current.store(Arc::new(candidate));
            return Ok(id);
        }
        if current.entries.len() >= MAX_SNIPPETS {
            return Err(Error::InvalidArgument {
                what: "too many snippets",
            });
        }
        let id = (*next).max(user_items::id_floor(named, KEY_PREFIX, NO_ID_LEFT)?);
        let after = user_items::next_after(id, NO_ID_LEFT)?;
        let item = Item {
            id,
            name: name.to_owned(),
            keyword: input.keyword.to_owned(),
            text: Arc::from(input.text),
            tags,
            sync_id: Some(sync_id.to_owned()),
        };
        let op = put_op(&item);
        let mut items: Vec<Item> = current.items().collect();
        items.push(item);
        let candidate = SnippetsView::build_with(items, mode, self.features.arguments);
        commit(vec![op])?;
        self.current.store(Arc::new(candidate));
        *next = after;
        Ok(id)
    }

    /// Removes the snippet matching `sync_id` if present, returning its local id.
    pub(crate) fn sync_remove(
        &self,
        sync_id: &str,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<Option<i64>, Error> {
        let _next = self.ids.lock();
        let current = self.current.load_full();
        let Some(existing) = current
            .entries
            .iter()
            .find(|e| e.item.sync_id.as_deref() == Some(sync_id))
        else {
            return Ok(None);
        };
        let id = existing.item.id;
        let items: Vec<Item> = current.items().filter(|i| i.id != id).collect();
        let mode = self.current_expansion_mode();
        let candidate = SnippetsView::build_with(items, mode, self.features.arguments);
        commit(vec![WriteOp::SnippetDelete { id }])?;
        self.current.store(Arc::new(candidate));
        Ok(Some(id))
    }
}
