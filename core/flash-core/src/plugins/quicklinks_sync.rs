//! Sync helpers on [`QuicklinksPlugin`]: record id lookup, bulk assignment, and sync-origin
//! upsert/remove.

use std::sync::Arc;

use flash_store::{QuicklinkRow, WriteOp};

use super::quicklinks::{
    KEY_PREFIX, MAX_QUICKLINKS, NO_ID_LEFT, Quicklink, QuicklinksPlugin, QuicklinksView,
    check_open_with, put_op_with_sync_id,
};
use super::quicklinks_link::check_link;
use super::user_items;
use crate::error::Error;
use crate::sync::lock;
use crate::tags::normalize_tags;

impl QuicklinksPlugin {
    /// Appends multiple pre-validated quicklinks in one writer commit (used by import apply).
    pub(crate) fn add_batch<'k>(
        &self,
        batch: Vec<(String, String, String, String)>,
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if batch.is_empty() {
            return Ok(());
        }
        let mut next = self.ids.lock();
        let current = self.current.load_full();
        let floor = user_items::id_floor(named, KEY_PREFIX, NO_ID_LEFT)?;
        let mut id = (*next).max(floor);
        let mut ops = Vec::with_capacity(batch.len());
        let mut links: Vec<Quicklink> = current.links().cloned().collect();
        let mut new_sync_ids = Vec::new();
        for (name, url_template, open_with, tags) in batch {
            let after = user_items::next_after(id, NO_ID_LEFT)?;
            let link = Quicklink {
                id,
                name,
                url_template,
                open_with,
                tags,
                is_app_missing: false,
                opens_in: 0,
                prefer_existing_tab: false,
            };
            let sync_id = self.next_sync_id();
            if let Some(sid) = &sync_id {
                new_sync_ids.push((id, sid.clone()));
            }
            ops.push(put_op_with_sync_id(&link, sync_id));
            links.push(link);
            id = after;
        }
        commit(ops)?;
        self.current.store(Arc::new(QuicklinksView::build(
            links,
            self.features.arguments,
        )));
        if !new_sync_ids.is_empty() {
            let mut map = lock(&self.sync_ids);
            for (local_id, sid) in new_sync_ids {
                map.insert(local_id, sid);
            }
        }
        *next = id;
        Ok(())
    }

    /// Adds the `links` whose template no quicklink has byte for byte, and the seed mark `seed`,
    /// in one commit, so a set is added once per database even if only part of it was new.
    pub(crate) fn seed<'k>(
        &self,
        seed: &str,
        links: &[(&str, &str)],
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<usize, Error> {
        let mut next = self.ids.lock();
        let current = self.current.load_full();
        let mut id = (*next).max(user_items::id_floor(named, KEY_PREFIX, NO_ID_LEFT)?);
        let mut links_now: Vec<Quicklink> = current.links().cloned().collect();
        let mut ops = Vec::new();
        let mut seed_sync_ids = Vec::new();
        for &(name, url_template) in links {
            if links_now.iter().any(|l| l.url_template == url_template)
                || links_now.len() >= MAX_QUICKLINKS
            {
                continue;
            }
            let link = Quicklink {
                id,
                name: name.to_owned(),
                url_template: url_template.to_owned(),
                open_with: String::new(),
                tags: String::new(),
                is_app_missing: false,
                opens_in: 0,
                prefer_existing_tab: false,
            };
            let sid = crate::sync_engine::ids::seed_quicklink_id(name);
            seed_sync_ids.push((id, sid.clone()));
            ops.push(put_op_with_sync_id(&link, Some(sid)));
            links_now.push(link);
            id = user_items::next_after(id, NO_ID_LEFT)?;
        }
        let added = ops.len();
        ops.push(WriteOp::QuicklinkSeedMark {
            name: seed.to_owned(),
        });
        commit(ops)?;
        if added > 0 {
            self.current.store(Arc::new(QuicklinksView::build(
                links_now,
                self.features.arguments,
            )));
            let mut map = lock(&self.sync_ids);
            for (local_id, sid) in seed_sync_ids {
                map.insert(local_id, sid);
            }
            *next = id;
        }
        Ok(added)
    }

    /// Snapshot of all quicklinks as [`QuicklinkRow`]s including their `sync_id`.
    #[must_use]
    pub(crate) fn sync_rows(&self) -> Vec<QuicklinkRow> {
        let map = lock(&self.sync_ids);
        self.current
            .load()
            .links()
            .map(|link| QuicklinkRow {
                id: link.id,
                name: link.name.clone(),
                url_template: link.url_template.clone(),
                open_with: link.open_with.clone(),
                tags: link.tags.clone(),
                sync_id: map.get(&link.id).cloned(),
                opens_in: link.opens_in,
                prefer_existing_tab: link.prefer_existing_tab,
            })
            .collect()
    }

    /// Returns the `sync_id` of quicklink `id`, if assigned.
    #[must_use]
    pub(crate) fn sync_id_of(&self, id: i64) -> Option<String> {
        lock(&self.sync_ids).get(&id).cloned()
    }

    /// Assigns a `sync_id` to every quicklink currently missing one in one writer commit.
    pub(crate) fn assign_missing_sync_ids(
        &self,
        mut make_id: impl FnMut(&str) -> String,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<Vec<(i64, String)>, Error> {
        let _next = self.ids.lock();
        let current = self.current.load_full();
        let existing = lock(&self.sync_ids).clone();
        let mut ops = Vec::new();
        let mut assigned = Vec::new();
        for link in current.links() {
            if !existing.contains_key(&link.id) {
                let id = make_id(&link.name);
                ops.push(WriteOp::QuicklinkSetSyncId {
                    id: link.id,
                    sync_id: id.clone(),
                });
                assigned.push((link.id, id));
            }
        }
        if ops.is_empty() {
            return Ok(assigned);
        }
        commit(ops)?;
        let mut map = lock(&self.sync_ids);
        for (local_id, sync_id) in &assigned {
            map.insert(*local_id, sync_id.clone());
        }
        Ok(assigned)
    }

    /// Replaces the `sync_id` of an existing local quicklink (used during first-sync dedup).
    pub(crate) fn set_sync_id(
        &self,
        local_id: i64,
        sync_id: String,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let _next = self.ids.lock();
        if self.current.load().by_id(local_id).is_none() {
            return Err(Error::NotFound { what: "quicklink" });
        }
        commit(vec![WriteOp::QuicklinkSetSyncId {
            id: local_id,
            sync_id: sync_id.clone(),
        }])?;
        lock(&self.sync_ids).insert(local_id, sync_id);
        Ok(())
    }

    /// Applies a remote quicklink upsert by `sync_id`.
    pub(crate) fn sync_upsert<'k>(
        &self,
        sync_id: &str,
        input: super::quicklinks::QuicklinkInput<'_>,
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<i64, Error> {
        let name = user_items::check_name(input.name, "quicklink name")?;
        check_link(input.link)?;
        check_open_with(input.open_with)?;
        let tags = normalize_tags(input.tags, "quicklink tags")?;
        let mut next = self.ids.lock();
        let current = self.current.load_full();
        let existing_id = lock(&self.sync_ids)
            .iter()
            .find_map(|(&id, sid)| (sid == sync_id).then_some(id));
        if let Some(id) = existing_id
            && current.by_id(id).is_some()
        {
            let updated = Quicklink {
                id,
                name: name.to_owned(),
                url_template: input.link.to_owned(),
                open_with: input.open_with.to_owned(),
                tags,
                is_app_missing: false,
                opens_in: input.opens_in,
                prefer_existing_tab: input.prefer_existing_tab,
            };
            commit(vec![put_op_with_sync_id(
                &updated,
                Some(sync_id.to_owned()),
            )])?;
            let links = current
                .links()
                .map(|l| {
                    if l.id == id {
                        updated.clone()
                    } else {
                        l.clone()
                    }
                })
                .collect();
            self.current.store(Arc::new(QuicklinksView::build(
                links,
                self.features.arguments,
            )));
            return Ok(id);
        }
        if current.links().count() >= MAX_QUICKLINKS {
            return Err(Error::InvalidArgument {
                what: "too many quicklinks",
            });
        }
        let id = (*next).max(user_items::id_floor(named, KEY_PREFIX, NO_ID_LEFT)?);
        let after = user_items::next_after(id, NO_ID_LEFT)?;
        let item = Quicklink {
            id,
            name: name.to_owned(),
            url_template: input.link.to_owned(),
            open_with: input.open_with.to_owned(),
            tags,
            is_app_missing: false,
            opens_in: input.opens_in,
            prefer_existing_tab: input.prefer_existing_tab,
        };
        commit(vec![put_op_with_sync_id(&item, Some(sync_id.to_owned()))])?;
        let mut links: Vec<Quicklink> = current.links().cloned().collect();
        links.push(item);
        self.current.store(Arc::new(QuicklinksView::build(
            links,
            self.features.arguments,
        )));
        lock(&self.sync_ids).insert(id, sync_id.to_owned());
        *next = after;
        Ok(id)
    }

    /// Removes the quicklink matching `sync_id` if present, returning its local id.
    pub(crate) fn sync_remove(
        &self,
        sync_id: &str,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<Option<i64>, Error> {
        let _next = self.ids.lock();
        let current = self.current.load_full();
        let existing_id = lock(&self.sync_ids)
            .iter()
            .find_map(|(&id, sid)| (sid == sync_id).then_some(id));
        let Some(id) = existing_id else {
            return Ok(None);
        };
        if current.by_id(id).is_none() {
            lock(&self.sync_ids).remove(&id);
            return Ok(None);
        }
        commit(vec![WriteOp::QuicklinkDelete { id }])?;
        let links = current.links().filter(|l| l.id != id).cloned().collect();
        self.current.store(Arc::new(QuicklinksView::build(
            links,
            self.features.arguments,
        )));
        lock(&self.sync_ids).remove(&id);
        Ok(Some(id))
    }
}
