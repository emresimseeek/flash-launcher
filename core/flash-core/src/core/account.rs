//! Account and host-services entry points on [`Core`].

use std::sync::Arc;

use super::Core;
use crate::cloud::{AccountSnapshot, roundtrip_host_services};
use crate::error::Error;
use crate::sync_engine::{SyncConflictAction, SyncConflictEntry, SyncRequestKind, SyncSnapshot};

impl Core {
    /// Lock-free read of the current sync snapshot (`NotFound` without the sync flag or host services).
    pub fn sync_snapshot(&self) -> Result<Arc<SyncSnapshot>, Error> {
        self.refuse_when_closing()?;
        if !self.sync_enabled_flag {
            return Err(Error::NotFound {
                what: "sync is not enabled on this core",
            });
        }
        let sync = self.sync.as_ref().ok_or(Error::NotFound {
            what: "this app has no host services",
        })?;
        Ok(sync.snapshot())
    }

    /// Lock-free read of the RAM-only conflict list (`NotFound` without the sync flag or host services).
    pub fn sync_conflicts(&self) -> Result<Arc<Vec<SyncConflictEntry>>, Error> {
        self.refuse_when_closing()?;
        if !self.sync_enabled_flag {
            return Err(Error::NotFound {
                what: "sync is not enabled on this core",
            });
        }
        let sync = self.sync.as_ref().ok_or(Error::NotFound {
            what: "this app has no host services",
        })?;
        Ok(sync.conflicts())
    }

    /// Queues a sync request (`Shown`, `Now`, `Conflicts`, `Erase`). For `Shown`, checks the
    /// cooldown atomically on the caller's thread before sending anything.
    pub fn sync_request(&self, request: SyncRequestKind) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !self.sync_enabled_flag {
            return Err(Error::NotFound {
                what: "sync is not enabled on this core",
            });
        }
        let sync = self.sync.as_ref().ok_or(Error::NotFound {
            what: "this app has no host services",
        })?;
        if matches!(request, SyncRequestKind::Shown) {
            let now_s = self.clock.now_ms() / 1000;
            if !sync.shown_pull_due(now_s) {
                return Ok(());
            }
        }
        let cloud = self.cloud.as_ref().ok_or(Error::NotFound {
            what: "this app has no host services",
        })?;
        cloud.sync_request(request)
    }

    /// Queues restoring or deleting one conflict copy by id.
    pub fn sync_resolve_conflict(
        &self,
        conflict_id: i64,
        action: SyncConflictAction,
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !self.sync_enabled_flag {
            return Err(Error::NotFound {
                what: "sync is not enabled on this core",
            });
        }
        let cloud = self.cloud.as_ref().ok_or(Error::NotFound {
            what: "this app has no host services",
        })?;
        cloud.sync_resolve_conflict(conflict_id, action)
    }
    /// Lock-free read of the current account snapshot (`NotFound` without host services).
    pub fn account_snapshot(&self) -> Result<Arc<AccountSnapshot>, Error> {
        self.refuse_when_closing()?;
        let cloud = self.cloud.as_ref().ok_or(Error::NotFound {
            what: "this app has no host services",
        })?;
        Ok(cloud.snapshot())
    }

    /// Starts a device-code sign-in (`NotFound` without host services or an active origin).
    pub fn account_sign_in(&self) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let cloud = self.cloud.as_ref().ok_or(Error::NotFound {
            what: "this app has no host services",
        })?;
        cloud.sign_in()
    }

    /// Cancels an in-progress sign-in or signs out (`NotFound` without host services; no-op when
    /// already signed out).
    pub fn account_sign_out(&self) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let cloud = self.cloud.as_ref().ok_or(Error::NotFound {
            what: "this app has no host services",
        })?;
        cloud.sign_out()
    }

    /// Requests an account read now (`NotFound` without host services; rate-limited in the cloud
    /// worker; no-op when signed out).
    pub fn account_refresh(&self) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let cloud = self.cloud.as_ref().ok_or(Error::NotFound {
            what: "this app has no host services",
        })?;
        cloud.refresh()
    }

    /// Test hook: runs `secret_write`, `secret_read`, `secret_delete`, and `proxy_read` through
    /// the app's host callbacks on the calling thread. Never call on the UI thread.
    pub fn test_host_services_roundtrip(&self) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let host = self.host_services.as_ref().ok_or(Error::NotFound {
            what: "this app has no host services",
        })?;
        roundtrip_host_services(host.as_ref()).map_err(|message| Error::Internal { message })
    }

    /// Wires `SyncLocal` into `CloudService`, attaches the settings change hook, and gives
    /// snippets/quicklinks the random stream for record ids.
    pub(super) fn attach_sync(&self, writer: crate::writer::WriterHandle) {
        if let Some(notes) = &self.personal.notes {
            notes.set_writer(writer.clone());
        }
        if let Some(random) = &self.random
            && self.sync_enabled_flag
        {
            if let Some(snippets) = &self.snippets {
                snippets.set_sync_random(Arc::clone(random));
            }
            if let Some(quicklinks) = &self.quicklinks {
                quicklinks.set_sync_random(Arc::clone(random));
            }
        }
        let (Some(sync_shared), Some(cloud), Some(random)) =
            (&self.sync, &self.cloud, &self.random)
        else {
            return;
        };
        let local = Arc::new(crate::sync_engine::SyncLocal {
            db_dir: crate::core::db_dir(&self.data_dir),
            writer: Arc::new(writer.clone()),
            settings: Arc::clone(&self.settings),
            snippets: self.snippets.clone(),
            quicklinks: self.quicklinks.clone(),
            notes: self.personal.notes.clone(),
            shortcuts: Arc::clone(&self.shortcuts),
            dangling: Arc::clone(&self.dangling),
            search: Arc::clone(&self.search),
            random: Arc::clone(random),
            clock: Arc::clone(&self.clock),
            shared: Arc::clone(sync_shared),
            host: self.host_services.clone(),
        });
        cloud.attach_sync(local);
        self.attach_notes_sync_hook(sync_shared, cloud, &writer);

        let shared_for_hook = Arc::clone(sync_shared);
        let cloud_for_hook = Arc::clone(cloud);
        let clock_for_hook = Arc::clone(&self.clock);
        let schemas: Vec<&'static crate::settings::Schema> = self.settings.schemas().to_vec();
        self.settings
            .set_sync_hook(Arc::new(move |prev, curr, origin| {
                let prev_sync = crate::settings::SyncSettings::from_snapshot(prev);
                let curr_sync = crate::settings::SyncSettings::from_snapshot(curr);
                if prev_sync != curr_sync {
                    shared_for_hook.update_settings(curr_sync);
                    cloud_for_hook.sync_settings_changed();
                }
                if origin != crate::settings::SettingsOrigin::Local {
                    return;
                }
                if !shared_for_hook.is_kind_enabled(crate::sync_engine::SYNC_FLAG_SETTINGS) {
                    return;
                }
                let now_s = clock_for_hook.now_ms() / 1000;
                let mut marked = false;
                for schema in &schemas {
                    let prev_sec = prev.section(schema.section);
                    let curr_sec = curr.section(schema.section);
                    if prev_sec == curr_sec {
                        continue;
                    }
                    for desc in schema.settings {
                        if matches!(desc.sync, crate::settings::SyncRule::Never) {
                            continue;
                        }
                        let old_v = prev_sec.and_then(|t| t.get(desc.key));
                        let new_v = curr_sec.and_then(|t| t.get(desc.key));
                        if old_v != new_v {
                            let item_key =
                                crate::sync_engine::ids::setting_item_key(schema.section, desc.key);
                            writer.send(flash_store::WriteOp::SyncPendingMark {
                                item_key,
                                changed_at: now_s,
                            });
                            marked = true;
                        }
                    }
                }
                if marked {
                    cloud_for_hook.sync_marked();
                }
            }));
    }

    /// Commits `ops`, appending a `SyncPendingMark` in the same SQLite transaction when sync and
    /// `kind_flag` are enabled (single relaxed atomic load when off).
    pub(super) fn commit_with_sync_mark(
        &self,
        mut ops: Vec<flash_store::WriteOp>,
        kind_flag: u32,
        item_key: Option<String>,
    ) -> Result<(), Error> {
        let should_mark = self
            .sync
            .as_ref()
            .is_some_and(|s| s.is_kind_enabled(kind_flag));
        let mut marked = false;
        if should_mark && let Some(key) = item_key {
            let now_s = self.clock.now_ms() / 1000;
            ops.push(flash_store::WriteOp::SyncPendingMark {
                item_key: key,
                changed_at: now_s,
            });
            marked = true;
        }
        self.commit(ops)?;
        if marked && let Some(cloud) = &self.cloud {
            cloud.sync_marked();
        }
        Ok(())
    }

    fn attach_notes_sync_hook(
        &self,
        sync_shared: &Arc<crate::sync_engine::SyncShared>,
        cloud: &Arc<crate::cloud::CloudService>,
        writer: &crate::writer::WriterHandle,
    ) {
        let Some(notes) = &self.personal.notes else {
            return;
        };
        let sync_shared_for_notes = Arc::clone(sync_shared);
        let cloud_for_notes = Arc::clone(cloud);
        let clock_for_notes = Arc::clone(&self.clock);
        let writer_for_notes = writer.clone();
        notes.set_sync_commit_hook(Arc::new(move |mut ops, item_key| {
            let should_mark = sync_shared_for_notes.is_enabled();
            if should_mark {
                let now_s = clock_for_notes.now_ms() / 1000;
                ops.push(flash_store::WriteOp::SyncPendingMark {
                    item_key,
                    changed_at: now_s,
                });
            }
            writer_for_notes.commit(ops)?;
            if should_mark {
                cloud_for_notes.sync_marked();
            }
            Ok(())
        }));
    }
}
