//! Worker-side state mutation and source reconciliation helpers for [`CalendarService`].

use std::collections::{HashMap, HashSet};

use flash_store::{CalendarAccountRow, CalendarEventRow, CalendarSourceRow, WriteOp};

use crate::oauth::{GrantError, OAuthReason};
use crate::sync::lock;

use super::model::{
    CALENDAR_FLAG_DEFAULT, CALENDAR_FLAG_SHOWN, CalendarAccountState, CalendarReason,
};
use super::service::CalendarService;
use super::window::{SyncWindow, event_row_overlaps_window};

/// Normalized metadata for one remote calendar during source reconciliation.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors distinct remote calendar capability and default-visibility flags"
)]
pub(crate) struct RemoteSourceMeta {
    pub remote_id: String,
    pub name: String,
    pub color_hex: String,
    pub writable: bool,
    pub is_primary: bool,
    pub default_shown: bool,
    pub readable: bool,
    pub supports_video: bool,
    pub ctag: String,
}

/// Maps an `OAuthService` [`GrantError`] to `(CalendarReason, host_status)`.
#[must_use]
pub(crate) fn map_grant_error(err: &GrantError) -> (CalendarReason, i32) {
    match err {
        GrantError::Declined => (CalendarReason::Declined, 0),
        GrantError::TimedOut | GrantError::CodeExpired => (CalendarReason::Timeout, 0),
        GrantError::Offline => (CalendarReason::Offline, 0),
        GrantError::Proxy => (CalendarReason::Proxy, 0),
        GrantError::ProxyAutoUnsupported => (CalendarReason::ProxyAutoUnsupported, 0),
        GrantError::Tls => (CalendarReason::Tls, 0),
        GrantError::AdminConsent => (CalendarReason::AdminConsent, 0),
        GrantError::RateLimited => (CalendarReason::RateLimited, 0),
        GrantError::SecretStore(code) => (CalendarReason::SecretStore, *code),
        GrantError::Expired
        | GrantError::Provider(_)
        | GrantError::Relay
        | GrantError::ClientIdMissing
        | GrantError::ClientIdChanged
        | GrantError::PortInUse
        | GrantError::ScopesChanged
        | GrantError::Unavailable => (CalendarReason::Server, 0),
    }
}

/// Maps an `OAuthReason` from an `AuthorizationProgress` snapshot to [`CalendarReason`].
#[must_use]
pub(crate) fn map_oauth_reason(reason: OAuthReason) -> CalendarReason {
    match reason {
        OAuthReason::None => CalendarReason::None,
        OAuthReason::Declined => CalendarReason::Declined,
        OAuthReason::TimedOut | OAuthReason::CodeExpired => CalendarReason::Timeout,
        OAuthReason::Offline => CalendarReason::Offline,
        OAuthReason::Proxy => CalendarReason::Proxy,
        OAuthReason::ProxyAutoUnsupported => CalendarReason::ProxyAutoUnsupported,
        OAuthReason::Tls => CalendarReason::Tls,
        OAuthReason::AdminConsent => CalendarReason::AdminConsent,
        OAuthReason::RateLimited => CalendarReason::RateLimited,
        OAuthReason::SecretStore => CalendarReason::SecretStore,
        OAuthReason::Expired
        | OAuthReason::Provider
        | OAuthReason::Server
        | OAuthReason::ClientIdMissing
        | OAuthReason::ClientIdChanged
        | OAuthReason::PortInUse
        | OAuthReason::Unavailable
        | OAuthReason::ScopesChanged => CalendarReason::Server,
    }
}

impl CalendarService {
    pub(super) fn commit_account_row(&self, row: CalendarAccountRow) {
        {
            let mut st = lock(&self.state);
            st.persisted_accounts.insert(row.id);
            if let Some(existing) = st.accounts.iter_mut().find(|a| a.id == row.id) {
                *existing = row.clone();
            } else {
                st.accounts.push(row.clone());
            }
        }
        self.send_write(WriteOp::CalendarAccountPut(row));
        self.sync_public_accounts();
        self.publish_and_notify(0, false);
    }

    pub(super) fn update_account_in_memory(&self, row: CalendarAccountRow) {
        {
            let mut st = lock(&self.state);
            if let Some(existing) = st.accounts.iter_mut().find(|a| a.id == row.id) {
                *existing = row;
            } else {
                st.accounts.push(row);
            }
        }
        self.sync_public_accounts();
        self.publish_and_notify(0, false);
    }

    pub(super) fn dedup_and_commit_account(&self, row: CalendarAccountRow) {
        let duplicates: Vec<CalendarAccountRow> = {
            let st = lock(&self.state);
            if row.address.is_empty() {
                Vec::new()
            } else {
                st.accounts
                    .iter()
                    .filter(|a| {
                        !a.removing
                            && a.id != row.id
                            && a.provider == row.provider
                            && a.address.eq_ignore_ascii_case(&row.address)
                    })
                    .cloned()
                    .collect()
            }
        };
        for dup in duplicates {
            self.send_write(WriteOp::CalendarAccountMarkRemoving { id: dup.id });
            self.finish_one_removal(&dup);
        }
        self.commit_account_row(row);
    }

    pub(super) fn update_account_failure(
        &self,
        account_id: i64,
        state: CalendarAccountState,
        reason: CalendarReason,
        host_status: i32,
    ) {
        // A task that outlives the shutdown wait sees its host calls refused; that is not the
        // account's fault, so nothing is recorded or persisted for it.
        if self.is_closing() {
            return;
        }
        let persisted_row = {
            let mut st = lock(&self.state);
            let is_persisted = st.persisted_accounts.contains(&account_id);
            let Some(acc) = st.accounts.iter_mut().find(|a| a.id == account_id) else {
                return;
            };
            acc.state = state as u32;
            acc.reason = reason as u32;
            acc.host_status = host_status;
            is_persisted.then(|| acc.clone())
        };
        if let Some(updated) = persisted_row {
            self.send_write(WriteOp::CalendarAccountPut(updated));
        }
        self.sync_public_accounts();
        self.publish_and_notify(0, true);
    }

    pub(super) fn fail_and_remove_checking_account(
        &self,
        account_id: i64,
        reason: CalendarReason,
        host_status: i32,
    ) {
        self.update_account_failure(
            account_id,
            CalendarAccountState::NeedsPassword,
            reason,
            host_status,
        );
    }

    pub(super) fn upsert_source_from_remote(
        &self,
        account_id: i64,
        meta: &RemoteSourceMeta,
    ) -> CalendarSourceRow {
        let row = {
            let mut st = lock(&self.state);
            let row = if let Some(existing) = st
                .sources
                .iter_mut()
                .find(|s| s.account_id == account_id && s.remote_id == meta.remote_id)
            {
                existing.name.clone_from(&meta.name);
                existing.color_hex.clone_from(&meta.color_hex);
                existing.writable = meta.writable;
                existing.is_primary = meta.is_primary;
                if !meta.writable {
                    existing.is_default = false;
                }
                existing.clone()
            } else {
                let id = st.next_source_id;
                st.next_source_id = st.next_source_id.saturating_add(1);
                let has_default = st.sources.iter().any(|s| s.is_default && s.writable);
                let is_default = !has_default && meta.writable && meta.is_primary;
                let created = CalendarSourceRow {
                    id,
                    account_id,
                    remote_id: meta.remote_id.clone(),
                    name: meta.name.clone(),
                    color_hex: meta.color_hex.clone(),
                    writable: meta.writable,
                    is_primary: meta.is_primary,
                    shown: meta.default_shown,
                    is_default,
                    ctag: String::new(),
                    sync_token: String::new(),
                    synced_at: 0,
                    window_start: String::new(),
                };
                st.sources.push(created.clone());
                created
            };
            st.source_video_support.insert(row.id, meta.supports_video);
            row
        };
        self.send_write(WriteOp::CalendarSourcePut(row.clone()));
        row
    }

    pub(super) fn prune_removed_sources(&self, account_id: i64, keep_ids: &[i64]) {
        let removed: Vec<i64> = {
            let mut st = lock(&self.state);
            let removed: Vec<i64> = st
                .sources
                .iter()
                .filter(|s| s.account_id == account_id && !keep_ids.contains(&s.id))
                .map(|s| s.id)
                .collect();
            if !removed.is_empty() {
                st.sources.retain(|s| !removed.contains(&s.id));
                st.events.retain(|e| !removed.contains(&e.source_id));
            }
            removed
        };
        for id in removed {
            self.send_write(WriteOp::CalendarSourceDelete { id });
        }
    }

    pub(super) fn merge_incremental_events(
        &self,
        source_id: i64,
        updated: Vec<CalendarEventRow>,
        deleted_instance_ids: &[String],
        window: &SyncWindow,
    ) -> Vec<CalendarEventRow> {
        let deleted: HashSet<&str> = deleted_instance_ids.iter().map(String::as_str).collect();
        let st = lock(&self.state);
        let mut by_id: HashMap<String, CalendarEventRow> = st
            .events
            .iter()
            .filter(|e| {
                e.source_id == source_id
                    && !deleted.contains(e.instance_id.as_str())
                    && (e.series_id.is_empty() || !deleted.contains(e.series_id.as_str()))
            })
            .map(|e| (e.instance_id.clone(), e.clone()))
            .collect();
        drop(st);
        for ev in updated {
            by_id.insert(ev.instance_id.clone(), ev);
        }
        by_id
            .into_values()
            .filter(|ev| event_row_overlaps_window(ev, window))
            .collect()
    }

    pub(super) fn touch_source_synced_at(&self, source_id: i64, synced_at: i64) {
        let updated = {
            let mut st = lock(&self.state);
            let Some(src) = st.sources.iter_mut().find(|s| s.id == source_id) else {
                return;
            };
            src.synced_at = synced_at;
            src.clone()
        };
        self.send_write(WriteOp::CalendarSourcePut(updated));
    }

    pub(super) fn commit_source_events(
        &self,
        source_id: i64,
        ctag: String,
        sync_token: String,
        synced_at: i64,
        window_start: String,
        events: Vec<CalendarEventRow>,
    ) {
        {
            let mut st = lock(&self.state);
            st.events.retain(|e| e.source_id != source_id);
            st.events.extend(events.iter().cloned());
            if let Some(src) = st.sources.iter_mut().find(|s| s.id == source_id) {
                src.ctag.clone_from(&ctag);
                src.sync_token.clone_from(&sync_token);
                src.synced_at = synced_at;
                src.window_start.clone_from(&window_start);
            }
        }
        self.send_write(WriteOp::CalendarSourceReplaceEvents {
            source_id,
            ctag,
            sync_token,
            synced_at,
            window_start,
            events,
        });
    }

    pub(super) fn apply_source_flags(
        &self,
        account_id: u64,
        calendar_id: u64,
        shown: bool,
        set_default: bool,
    ) -> bool {
        let acc_i64 = i64::try_from(account_id).unwrap_or(-1);
        let cal_i64 = i64::try_from(calendar_id).unwrap_or(-1);
        let updated_rows = {
            let mut st = lock(&self.state);
            let Some(pos) = st
                .sources
                .iter()
                .position(|s| s.id == cal_i64 && s.account_id == acc_i64)
            else {
                return false;
            };
            let mut changed_rows = Vec::new();
            let mut changed = false;
            if st.sources[pos].shown != shown {
                st.sources[pos].shown = shown;
                changed = true;
            }
            if set_default && st.sources[pos].writable {
                for (idx, src) in st.sources.iter_mut().enumerate() {
                    let want_def = idx == pos;
                    if src.is_default != want_def {
                        src.is_default = want_def;
                        changed_rows.push(src.clone());
                        changed = true;
                    }
                }
            }
            if changed && !changed_rows.iter().any(|r| r.id == cal_i64) {
                changed_rows.push(st.sources[pos].clone());
            }
            changed_rows
        };
        if updated_rows.is_empty() {
            return false;
        }
        for row in updated_rows {
            self.send_write(WriteOp::CalendarSourcePut(row));
        }
        true
    }

    pub(crate) fn reconcile_sources(
        &self,
        account_id: i64,
        remotes: Vec<RemoteSourceMeta>,
    ) -> Vec<(CalendarSourceRow, bool)> {
        let mut out = Vec::with_capacity(remotes.len());
        let mut seen_ids = Vec::with_capacity(remotes.len());
        for meta in remotes {
            let row = self.upsert_source_from_remote(account_id, &meta);
            seen_ids.push(row.id);
            out.push((row, meta.readable));
        }
        self.prune_removed_sources(account_id, &seen_ids);
        self.ensure_default_writable_source();
        out
    }

    fn ensure_default_writable_source(&self) {
        let updated = {
            let mut st = lock(&self.state);
            if st.sources.iter().any(|s| s.is_default && s.writable) {
                None
            } else if let Some(primary) = st.sources.iter_mut().find(|s| s.writable && s.is_primary)
            {
                primary.is_default = true;
                Some(primary.clone())
            } else if let Some(first) = st.sources.iter_mut().find(|s| s.writable) {
                first.is_default = true;
                Some(first.clone())
            } else {
                None
            }
        };
        if let Some(row) = updated {
            self.send_write(WriteOp::CalendarSourcePut(row));
        }
    }

    pub(crate) fn update_source_flags_work(&self, account_id: u64, calendar_id: u64, flags: u32) {
        let shown = (flags & CALENDAR_FLAG_SHOWN) != 0;
        let is_default = (flags & CALENDAR_FLAG_DEFAULT) != 0;
        if self.apply_source_flags(account_id, calendar_id, shown, is_default) {
            let zone = self.current_zone();
            self.rebuild_snapshot_and_publish(zone.as_ref());
        }
    }
}
