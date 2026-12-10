//! Per-provider calendar sync routines executed on the `flash.calendar` worker thread.
//!
//! Covers Google Calendar v3, Microsoft Graph `calendarView`, and Apple iCloud `CalDAV`.

use std::collections::HashMap;

use flash_store::{CalendarAccountRow, CalendarSourceRow};
use tracing::{info, warn};

use crate::cloud::SecretReadResult;
use crate::plugins::calculator::zones::Zone;

use super::caldav::{self, CalDavError, CalDavSourceContext, RemoteCalDavCalendar};
use super::google::{self, GoogleApiError, GoogleSourceContext, RemoteGoogleCalendar};
use super::graph::{self, GraphApiError, GraphSourceContext, RemoteGraphCalendar};
use super::model::{CalendarAccountState, CalendarProvider, CalendarReason};
use super::service::CalendarService;
use super::state_ops::RemoteSourceMeta;
use super::transport::CalendarTransport;
use super::window::{SyncWindow, event_to_store_row};
use super::worker::icloud_secret_key;

impl CalendarService {
    pub(super) fn sync_google_account(
        &self,
        acc: &CalendarAccountRow,
        transport: &dyn CalendarTransport,
        window: &SyncWindow,
        zone: Option<&Zone>,
    ) {
        let Some((token, remote_cals, detected_address)) =
            self.fetch_google_calendars_with_retry(acc, transport)
        else {
            return;
        };

        let mut updated_acc = acc.clone();
        if !detected_address.is_empty() {
            updated_acc.address = detected_address;
        }
        let synced_sources = self.reconcile_sources(
            updated_acc.id,
            remote_cals
                .into_iter()
                .map(|c| RemoteSourceMeta {
                    remote_id: c.remote_id,
                    name: c.name,
                    color_hex: c.color_hex,
                    writable: c.writable,
                    is_primary: c.is_primary,
                    default_shown: c.default_shown,
                    readable: !c.is_free_busy_only,
                    supports_video: c.supports_meet,
                    ctag: String::new(),
                })
                .collect(),
        );

        let now_s = self.now_secs();
        let Some(total_events) = self.sync_google_sources(
            &updated_acc,
            &token,
            &synced_sources,
            transport,
            window,
            now_s,
        ) else {
            return;
        };
        self.finish_account_sync(updated_acc, now_s, zone, "google", total_events);
    }

    fn fetch_google_calendars_with_retry(
        &self,
        acc: &CalendarAccountRow,
        transport: &dyn CalendarTransport,
    ) -> Option<(String, Vec<RemoteGoogleCalendar>, String)> {
        let mut token = match self.obtain_oauth_token(acc, CalendarProvider::Google, false) {
            Ok(t) => t,
            Err((state, reason, host_status)) => {
                self.update_account_failure(acc.id, state, reason, host_status);
                return None;
            }
        };
        match google::fetch_calendar_list(transport, &token) {
            Ok((cals, addr)) => Some((token, cals, addr)),
            Err(GoogleApiError::Unauthorized) => {
                token = match self.obtain_oauth_token(acc, CalendarProvider::Google, true) {
                    Ok(t) => t,
                    Err((state, reason, host_status)) => {
                        self.update_account_failure(acc.id, state, reason, host_status);
                        return None;
                    }
                };
                match google::fetch_calendar_list(transport, &token) {
                    Ok((cals, addr)) => Some((token, cals, addr)),
                    Err(err) => {
                        self.apply_google_error(acc.id, &err);
                        None
                    }
                }
            }
            Err(err) => {
                self.apply_google_error(acc.id, &err);
                None
            }
        }
    }

    pub(super) fn sync_google_sources(
        &self,
        acc: &CalendarAccountRow,
        initial_token: &str,
        synced_sources: &[(CalendarSourceRow, bool)],
        transport: &dyn CalendarTransport,
        window: &SyncWindow,
        now_s: i64,
    ) -> Option<usize> {
        let account_id_u64 = u64::try_from(acc.id).unwrap_or(0);
        let mut token = initial_token.to_owned();
        let mut refreshed_token = false;
        let mut total_events = 0_usize;
        for (src, readable) in synced_sources {
            if !src.shown || !*readable {
                continue;
            }
            let ctx = GoogleSourceContext {
                account_id: account_id_u64,
                account_address: &acc.address,
                calendar_id: u64::try_from(src.id).unwrap_or(0),
                remote_id: &src.remote_id,
                calendar_name: &src.name,
                color_hex: &src.color_hex,
                writable: src.writable,
            };
            let existing_sync_token =
                if src.window_start == window.start_date_ymd && !src.sync_token.is_empty() {
                    Some(src.sync_token.as_str())
                } else {
                    None
                };
            let fetch_res = match google::fetch_calendar_events(
                transport,
                &token,
                &ctx,
                &window.start_rfc3339,
                &window.end_rfc3339,
                existing_sync_token,
            ) {
                Err(GoogleApiError::Unauthorized) if !refreshed_token => {
                    refreshed_token = true;
                    match self.obtain_oauth_token(acc, CalendarProvider::Google, true) {
                        Ok(new_tok) => {
                            token = new_tok;
                            google::fetch_calendar_events(
                                transport,
                                &token,
                                &ctx,
                                &window.start_rfc3339,
                                &window.end_rfc3339,
                                existing_sync_token,
                            )
                        }
                        Err((state, reason, host_status)) => {
                            self.update_account_failure(acc.id, state, reason, host_status);
                            return None;
                        }
                    }
                }
                other => other,
            };
            match fetch_res {
                Ok(res) => {
                    if res.truncated {
                        warn!(provider = "google", "calendar_source_truncated");
                    }
                    let final_rows = if res.is_incremental {
                        self.merge_incremental_events(
                            src.id,
                            res.events.iter().map(event_to_store_row).collect(),
                            &res.deleted_instance_ids,
                            window,
                        )
                    } else {
                        res.events.iter().map(event_to_store_row).collect()
                    };
                    total_events += final_rows.len();
                    self.commit_source_events(
                        src.id,
                        String::new(),
                        res.next_sync_token,
                        now_s,
                        window.start_date_ymd.clone(),
                        final_rows,
                    );
                }
                Err(err) => {
                    self.apply_google_error(acc.id, &err);
                    return None;
                }
            }
        }
        Some(total_events)
    }

    pub(super) fn sync_microsoft_account(
        &self,
        acc: &CalendarAccountRow,
        transport: &dyn CalendarTransport,
        window: &SyncWindow,
        zone: Option<&Zone>,
    ) {
        let Some((token, remote_cals, detected_address)) =
            self.fetch_graph_calendars_with_retry(acc, transport)
        else {
            return;
        };

        let mut updated_acc = acc.clone();
        if !detected_address.is_empty() {
            updated_acc.address = detected_address;
        }
        let synced_sources = self.reconcile_sources(
            updated_acc.id,
            remote_cals
                .into_iter()
                .map(|c| RemoteSourceMeta {
                    remote_id: c.remote_id,
                    name: c.name,
                    color_hex: c.color_hex,
                    writable: c.writable,
                    is_primary: c.is_primary,
                    default_shown: true,
                    readable: true,
                    supports_video: c.supports_teams,
                    ctag: String::new(),
                })
                .collect(),
        );

        let now_s = self.now_secs();
        let Some(total_events) = self.sync_graph_sources(
            &updated_acc,
            &token,
            &synced_sources,
            transport,
            window,
            now_s,
        ) else {
            return;
        };
        self.finish_account_sync(updated_acc, now_s, zone, "microsoft", total_events);
    }

    fn fetch_graph_calendars_with_retry(
        &self,
        acc: &CalendarAccountRow,
        transport: &dyn CalendarTransport,
    ) -> Option<(String, Vec<RemoteGraphCalendar>, String)> {
        let mut token = match self.obtain_oauth_token(acc, CalendarProvider::Microsoft, false) {
            Ok(t) => t,
            Err((state, reason, host_status)) => {
                self.update_account_failure(acc.id, state, reason, host_status);
                return None;
            }
        };
        match graph::fetch_calendars(transport, &token) {
            Ok((cals, addr)) => Some((token, cals, addr)),
            Err(GraphApiError::Unauthorized) => {
                token = match self.obtain_oauth_token(acc, CalendarProvider::Microsoft, true) {
                    Ok(t) => t,
                    Err((state, reason, host_status)) => {
                        self.update_account_failure(acc.id, state, reason, host_status);
                        return None;
                    }
                };
                match graph::fetch_calendars(transport, &token) {
                    Ok((cals, addr)) => Some((token, cals, addr)),
                    Err(err) => {
                        self.apply_graph_error(acc.id, &err);
                        None
                    }
                }
            }
            Err(err) => {
                self.apply_graph_error(acc.id, &err);
                None
            }
        }
    }

    pub(super) fn sync_graph_sources(
        &self,
        acc: &CalendarAccountRow,
        initial_token: &str,
        synced_sources: &[(CalendarSourceRow, bool)],
        transport: &dyn CalendarTransport,
        window: &SyncWindow,
        now_s: i64,
    ) -> Option<usize> {
        let account_id_u64 = u64::try_from(acc.id).unwrap_or(0);
        let mut token = initial_token.to_owned();
        let mut refreshed_token = false;
        let mut total_events = 0_usize;
        for (src, _) in synced_sources {
            if !src.shown {
                continue;
            }
            let ctx = GraphSourceContext {
                account_id: account_id_u64,
                account_address: &acc.address,
                calendar_id: u64::try_from(src.id).unwrap_or(0),
                remote_id: &src.remote_id,
                calendar_name: &src.name,
                color_hex: &src.color_hex,
                writable: src.writable,
            };
            let fetch_res = match graph::fetch_calendar_view(
                transport,
                &token,
                &ctx,
                &window.start_rfc3339,
                &window.end_rfc3339,
            ) {
                Err(GraphApiError::Unauthorized) if !refreshed_token => {
                    refreshed_token = true;
                    match self.obtain_oauth_token(acc, CalendarProvider::Microsoft, true) {
                        Ok(new_tok) => {
                            token = new_tok;
                            graph::fetch_calendar_view(
                                transport,
                                &token,
                                &ctx,
                                &window.start_rfc3339,
                                &window.end_rfc3339,
                            )
                        }
                        Err((state, reason, host_status)) => {
                            self.update_account_failure(acc.id, state, reason, host_status);
                            return None;
                        }
                    }
                }
                other => other,
            };
            match fetch_res {
                Ok((events, truncated)) => {
                    if truncated {
                        warn!(provider = "microsoft", "calendar_source_truncated");
                    }
                    let rows: Vec<_> = events.iter().map(event_to_store_row).collect();
                    total_events += rows.len();
                    self.commit_source_events(
                        src.id,
                        String::new(),
                        String::new(),
                        now_s,
                        window.start_date_ymd.clone(),
                        rows,
                    );
                }
                Err(err) => {
                    self.apply_graph_error(acc.id, &err);
                    return None;
                }
            }
        }
        Some(total_events)
    }

    pub(super) fn sync_icloud_account(
        &self,
        acc: &CalendarAccountRow,
        transport: &dyn CalendarTransport,
        window: &SyncWindow,
        zone: Option<&Zone>,
    ) {
        let Some(password) = self.read_icloud_password(acc.id) else {
            return;
        };
        let mut updated_acc = acc.clone();
        let Some(remote_cals) =
            self.fetch_icloud_calendars_with_rediscover(&mut updated_acc, &password, transport)
        else {
            return;
        };

        let metas: Vec<RemoteSourceMeta> = remote_cals
            .into_iter()
            .enumerate()
            .map(|(idx, c)| RemoteSourceMeta {
                remote_id: c.href_url,
                name: c.name,
                color_hex: c.color_hex,
                writable: c.writable,
                is_primary: idx == 0,
                default_shown: true,
                readable: true,
                supports_video: false,
                ctag: c.ctag,
            })
            .collect();
        let remote_ctags: HashMap<String, String> = metas
            .iter()
            .map(|m| (m.remote_id.clone(), m.ctag.clone()))
            .collect();
        let synced_sources = self.reconcile_sources(updated_acc.id, metas);

        let now_s = self.now_secs();
        let Some(total_events) = self.sync_icloud_sources(
            &updated_acc,
            &password,
            &synced_sources,
            &remote_ctags,
            transport,
            window,
            now_s,
        ) else {
            return;
        };
        self.finish_account_sync(updated_acc, now_s, zone, "icloud", total_events);
    }

    pub(super) fn read_icloud_password(&self, account_id: i64) -> Option<String> {
        let Some(host) = &self.host else {
            self.update_account_failure(
                account_id,
                CalendarAccountState::Connected,
                CalendarReason::SecretStore,
                0,
            );
            return None;
        };
        let key = icloud_secret_key(account_id);
        match host.secret_read(&key) {
            SecretReadResult::Found(bytes) => match String::from_utf8(bytes) {
                Ok(s) if !s.is_empty() => Some(s),
                _ => {
                    self.update_account_failure(
                        account_id,
                        CalendarAccountState::NeedsPassword,
                        CalendarReason::None,
                        0,
                    );
                    None
                }
            },
            SecretReadResult::NotFound => {
                self.update_account_failure(
                    account_id,
                    CalendarAccountState::NeedsPassword,
                    CalendarReason::None,
                    0,
                );
                None
            }
            SecretReadResult::Denied(code)
            | SecretReadResult::TooLarge(code)
            | SecretReadResult::Failed(code) => {
                self.update_account_failure(
                    account_id,
                    CalendarAccountState::Connected,
                    CalendarReason::SecretStore,
                    code,
                );
                None
            }
        }
    }

    fn fetch_icloud_calendars_with_rediscover(
        &self,
        acc: &mut CalendarAccountRow,
        password: &str,
        transport: &dyn CalendarTransport,
    ) -> Option<Vec<RemoteCalDavCalendar>> {
        if acc.home_url.is_empty() {
            match caldav::discover_home(transport, &acc.address, password) {
                Ok((p, h)) => {
                    acc.principal = p;
                    acc.home_url = h;
                }
                Err(err) => {
                    self.apply_caldav_error(acc.id, &err);
                    return None;
                }
            }
        }
        match caldav::fetch_calendars(transport, &acc.address, password, &acc.home_url) {
            Ok(list) => Some(list),
            Err(CalDavError::StaleHome) => {
                match caldav::discover_home(transport, &acc.address, password) {
                    Ok((p, h)) => {
                        acc.principal = p;
                        acc.home_url = h;
                        match caldav::fetch_calendars(
                            transport,
                            &acc.address,
                            password,
                            &acc.home_url,
                        ) {
                            Ok(list) => Some(list),
                            Err(err) => {
                                self.apply_caldav_error(acc.id, &err);
                                None
                            }
                        }
                    }
                    Err(err) => {
                        self.apply_caldav_error(acc.id, &err);
                        None
                    }
                }
            }
            Err(err) => {
                self.apply_caldav_error(acc.id, &err);
                None
            }
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal iCloud per-source sync loop receives already-fetched state directly"
    )]
    pub(super) fn sync_icloud_sources(
        &self,
        acc: &CalendarAccountRow,
        password: &str,
        synced_sources: &[(CalendarSourceRow, bool)],
        remote_ctags: &HashMap<String, String>,
        transport: &dyn CalendarTransport,
        window: &SyncWindow,
        now_s: i64,
    ) -> Option<usize> {
        let account_id_u64 = u64::try_from(acc.id).unwrap_or(0);
        let mut total_events = 0_usize;
        for (src, _) in synced_sources {
            if !src.shown {
                continue;
            }
            let new_ctag = remote_ctags
                .get(&src.remote_id)
                .cloned()
                .unwrap_or_default();
            if !new_ctag.is_empty()
                && new_ctag == src.ctag
                && src.window_start == window.start_date_ymd
            {
                self.touch_source_synced_at(src.id, now_s);
                continue;
            }
            let ctx = CalDavSourceContext {
                account_id: account_id_u64,
                account_address: &acc.address,
                calendar_id: u64::try_from(src.id).unwrap_or(0),
                calendar_url: &src.remote_id,
                calendar_name: &src.name,
                color_hex: &src.color_hex,
                writable: src.writable,
            };
            match caldav::fetch_calendar_events(
                transport,
                &acc.address,
                password,
                &ctx,
                window.start_s,
                window.end_s,
            ) {
                Ok(res) => {
                    if res.expand_ignored {
                        warn!(provider = "icloud", "caldav_expand_ignored");
                    }
                    if res.truncated {
                        warn!(provider = "icloud", "calendar_source_truncated");
                    }
                    if res.skipped_resources > 0 {
                        warn!(
                            provider = "icloud",
                            skipped = res.skipped_resources,
                            "caldav_skipped_resources"
                        );
                    }
                    let rows: Vec<_> = res.events.iter().map(event_to_store_row).collect();
                    total_events += rows.len();
                    self.commit_source_events(
                        src.id,
                        new_ctag,
                        String::new(),
                        now_s,
                        window.start_date_ymd.clone(),
                        rows,
                    );
                }
                Err(err) => {
                    self.apply_caldav_error(acc.id, &err);
                    return None;
                }
            }
        }
        Some(total_events)
    }

    fn finish_account_sync(
        &self,
        mut updated_acc: CalendarAccountRow,
        now_s: i64,
        zone: Option<&Zone>,
        provider_label: &'static str,
        total_events: usize,
    ) {
        updated_acc.state = CalendarAccountState::Connected as u32;
        updated_acc.reason = CalendarReason::None as u32;
        updated_acc.host_status = 0;
        updated_acc.synced_at = now_s;
        self.dedup_and_commit_account(updated_acc);
        self.rebuild_snapshot_and_publish(zone);
        info!(
            provider = provider_label,
            events = total_events,
            "calendar_sync_ok"
        );
    }

    fn apply_google_error(&self, account_id: i64, err: &GoogleApiError) {
        match err {
            GoogleApiError::Unauthorized => self.update_account_failure(
                account_id,
                CalendarAccountState::NeedsSignIn,
                CalendarReason::None,
                0,
            ),
            GoogleApiError::RateLimited(_) => self.update_account_failure(
                account_id,
                CalendarAccountState::Connected,
                CalendarReason::RateLimited,
                0,
            ),
            GoogleApiError::Reason(r) => {
                self.update_account_failure(account_id, CalendarAccountState::Connected, *r, 0);
            }
        }
    }

    fn apply_graph_error(&self, account_id: i64, err: &GraphApiError) {
        match err {
            GraphApiError::Unauthorized => self.update_account_failure(
                account_id,
                CalendarAccountState::NeedsSignIn,
                CalendarReason::None,
                0,
            ),
            GraphApiError::RateLimited(_) => self.update_account_failure(
                account_id,
                CalendarAccountState::Connected,
                CalendarReason::RateLimited,
                0,
            ),
            GraphApiError::Reason(r) => {
                self.update_account_failure(account_id, CalendarAccountState::Connected, *r, 0);
            }
        }
    }

    fn apply_caldav_error(&self, account_id: i64, err: &CalDavError) {
        match err {
            CalDavError::Unauthorized => self.update_account_failure(
                account_id,
                CalendarAccountState::NeedsPassword,
                CalendarReason::None,
                0,
            ),
            CalDavError::RateLimited(_) => self.update_account_failure(
                account_id,
                CalendarAccountState::Connected,
                CalendarReason::RateLimited,
                0,
            ),
            CalDavError::StaleHome => self.update_account_failure(
                account_id,
                CalendarAccountState::Connected,
                CalendarReason::Server,
                0,
            ),
            CalDavError::Reason(r) => {
                self.update_account_failure(account_id, CalendarAccountState::Connected, *r, 0);
            }
        }
    }
}
