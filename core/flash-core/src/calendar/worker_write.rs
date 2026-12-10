//! Background execution of calendar write jobs (`Create`, `Edit`, `Delete`, `Respond`) on the
//! `flash.calendar` worker thread.
//!
//! Handles OAuth 401 refresh-once retries, iCloud Basic keychain reads, single-calendar post-write
//! resyncs, form error feedback via `PageState`, and status messages via `ShowMessage`.

use std::collections::BTreeMap;

use flash_store::{CalendarAccountRow, CalendarSourceRow};
use ring::rand::{SecureRandom, SystemRandom};
use tracing::{info, warn};

use crate::sync::lock;

use super::caldav_write;
use super::google_write;
use super::graph_write;
use super::model::{
    AttendeeResponse, CalendarAccountState, CalendarEvent, CalendarProvider, CalendarReason,
};
use super::service::CalendarService;
use super::transport::CalendarTransport;
use super::window::compute_sync_window;
use super::write_types::{CalendarWriteJob, EventDraft, EventPatch, WriteError, WriteScope};

impl CalendarService {
    /// Executes one queued [`CalendarWriteJob`] on the `flash.calendar` worker thread.
    pub(super) fn handle_write_job(&self, job: CalendarWriteJob) {
        if self.is_closing() || !self.is_enabled() {
            return;
        }
        match job {
            CalendarWriteJob::Create { page_no, draft } => {
                self.execute_create(page_no, &draft);
            }
            CalendarWriteJob::Edit {
                page_no,
                item_key,
                scope,
                patch,
            } => {
                self.execute_edit(page_no, &item_key, scope, &patch);
            }
            CalendarWriteJob::Delete {
                page_no,
                item_key,
                scope,
                is_meeting_cancel,
            } => {
                self.execute_delete(page_no, &item_key, scope, is_meeting_cancel);
            }
            CalendarWriteJob::Respond { item_key, response } => {
                self.execute_respond(&item_key, response);
            }
        }
    }

    fn execute_create(&self, page_no: u32, draft: &EventDraft) {
        let Some((acc, src, provider)) = self.find_account_and_source(draft.calendar_id) else {
            self.fail_form(page_no, None, "Calendar is no longer connected.");
            return;
        };
        let transport = self.build_transport(provider);
        let id_hex = self.fresh_write_id();
        let req_id = self.fresh_write_id();
        let now_s = self.now_secs();

        let result = match provider {
            CalendarProvider::Google => self.run_oauth_write(&acc, provider, |tok| {
                google_write::create_event(
                    transport.as_ref(),
                    tok,
                    &src.remote_id,
                    &id_hex,
                    &req_id,
                    draft,
                )
            }),
            CalendarProvider::Microsoft => self.run_oauth_write(&acc, provider, |tok| {
                graph_write::create_event(transport.as_ref(), tok, &src.remote_id, &id_hex, draft)
            }),
            CalendarProvider::Icloud => {
                let Some(password) = self.read_icloud_password(acc.id) else {
                    self.fail_form(
                        page_no,
                        None,
                        "Your iCloud app-specific password is unavailable.",
                    );
                    return;
                };
                caldav_write::create_event(
                    transport.as_ref(),
                    &acc.address,
                    &password,
                    &src.remote_id,
                    &id_hex,
                    now_s,
                    draft,
                )
            }
        };

        match result {
            Ok(()) => {
                info!(
                    op = "create",
                    provider = provider.display_name(),
                    "calendar_write_ok"
                );
                self.sync_single_source_after_write(&acc, &src, provider, transport.as_ref());
                let top = self.pages.page_close(page_no);
                self.post_show_page(top);
                self.post_message("Event created");
            }
            Err(err) => {
                self.handle_write_failure(&acc, provider, page_no, &err, None, transport.as_ref());
            }
        }
    }

    fn execute_edit(&self, page_no: u32, item_key: &str, scope: WriteScope, patch: &EventPatch) {
        let Some(event) = self.find_snapshot_event(item_key) else {
            self.fail_form(page_no, None, "This event no longer exists.");
            return;
        };
        let Some((acc, src, provider)) = self.find_account_and_source(event.calendar_id) else {
            self.fail_form(page_no, None, "Calendar is no longer connected.");
            return;
        };
        let transport = self.build_transport(provider);
        let req_id = self.fresh_write_id();
        let now_s = self.now_secs();
        let (_, local_tz_id) = self.locale_zone_and_id();

        let result = match provider {
            CalendarProvider::Google => self.run_oauth_write(&acc, provider, |tok| {
                google_write::patch_event(
                    transport.as_ref(),
                    tok,
                    &src.remote_id,
                    &event,
                    scope,
                    &req_id,
                    patch,
                )
            }),
            CalendarProvider::Microsoft => self.run_oauth_write(&acc, provider, |tok| {
                graph_write::patch_event(
                    transport.as_ref(),
                    tok,
                    &event,
                    scope,
                    patch,
                    &local_tz_id,
                )
            }),
            CalendarProvider::Icloud => {
                let Some(password) = self.read_icloud_password(acc.id) else {
                    self.fail_form(
                        page_no,
                        None,
                        "Your iCloud app-specific password is unavailable.",
                    );
                    return;
                };
                caldav_write::edit_event(
                    transport.as_ref(),
                    &acc.address,
                    &password,
                    &event,
                    scope,
                    patch,
                    now_s,
                )
            }
        };

        match result {
            Ok(()) => {
                info!(
                    op = "edit",
                    provider = provider.display_name(),
                    "calendar_write_ok"
                );
                self.sync_single_source_after_write(&acc, &src, provider, transport.as_ref());
                let top = self.pages.page_close(page_no);
                self.post_show_page(top);
                self.post_message("Event saved");
            }
            Err(err) => {
                self.handle_write_failure(
                    &acc,
                    provider,
                    page_no,
                    &err,
                    Some(&src),
                    transport.as_ref(),
                );
            }
        }
    }

    fn execute_delete(
        &self,
        page_no: u32,
        item_key: &str,
        scope: WriteScope,
        is_meeting_cancel: bool,
    ) {
        let Some(event) = self.find_snapshot_event(item_key) else {
            if page_no != 0 {
                let top = self.pages.page_close(page_no);
                self.post_show_page(top);
            }
            self.post_message("This event no longer exists.");
            return;
        };
        let Some((acc, src, provider)) = self.find_account_and_source(event.calendar_id) else {
            self.fail_or_message(page_no, "Calendar is no longer connected.");
            return;
        };
        let transport = self.build_transport(provider);
        let now_s = self.now_secs();
        let notify = is_meeting_cancel || event.has_other_attendees();

        let result = match provider {
            CalendarProvider::Google => self.run_oauth_write(&acc, provider, |tok| {
                google_write::delete_event(
                    transport.as_ref(),
                    tok,
                    &src.remote_id,
                    &event,
                    scope,
                    notify,
                )
            }),
            CalendarProvider::Microsoft => self.run_oauth_write(&acc, provider, |tok| {
                graph_write::delete_event(transport.as_ref(), tok, &event, scope)
            }),
            CalendarProvider::Icloud => {
                let Some(password) = self.read_icloud_password(acc.id) else {
                    self.fail_or_message(
                        page_no,
                        "Your iCloud app-specific password is unavailable.",
                    );
                    return;
                };
                caldav_write::delete_event(
                    transport.as_ref(),
                    &acc.address,
                    &password,
                    &event,
                    scope,
                    now_s,
                )
            }
        };

        match result {
            Ok(()) => {
                info!(
                    op = "delete",
                    provider = provider.display_name(),
                    "calendar_write_ok"
                );
                self.sync_single_source_after_write(&acc, &src, provider, transport.as_ref());
                if page_no != 0 {
                    let top = self.pages.page_close(page_no);
                    self.post_show_page(top);
                }
                let msg = if is_meeting_cancel {
                    "Meeting cancelled"
                } else {
                    "Event deleted"
                };
                self.post_message(msg);
            }
            Err(err) => {
                self.handle_write_failure(
                    &acc,
                    provider,
                    page_no,
                    &err,
                    Some(&src),
                    transport.as_ref(),
                );
            }
        }
    }

    fn execute_respond(&self, item_key: &str, response: AttendeeResponse) {
        let Some(event) = self.find_snapshot_event(item_key) else {
            self.post_message("This event no longer exists.");
            return;
        };
        let Some((acc, src, provider)) = self.find_account_and_source(event.calendar_id) else {
            self.post_message("Calendar is no longer connected.");
            return;
        };
        let transport = self.build_transport(provider);
        let now_s = self.now_secs();

        let result = match provider {
            CalendarProvider::Google => self.run_oauth_write(&acc, provider, |tok| {
                google_write::respond_event(
                    transport.as_ref(),
                    tok,
                    &src.remote_id,
                    &event,
                    response,
                )
            }),
            CalendarProvider::Microsoft => self.run_oauth_write(&acc, provider, |tok| {
                graph_write::respond_event(transport.as_ref(), tok, &event, response)
            }),
            CalendarProvider::Icloud => {
                let Some(password) = self.read_icloud_password(acc.id) else {
                    self.post_message("Your iCloud app-specific password is unavailable.");
                    return;
                };
                caldav_write::respond_event(
                    transport.as_ref(),
                    &acc.address,
                    &password,
                    &event,
                    response,
                    now_s,
                )
            }
        };

        match result {
            Ok(()) => {
                info!(
                    op = "respond",
                    provider = provider.display_name(),
                    "calendar_write_ok"
                );
                self.sync_single_source_after_write(&acc, &src, provider, transport.as_ref());
                let msg = match response {
                    AttendeeResponse::Accepted => "Invitation accepted",
                    AttendeeResponse::Tentative => "Marked as maybe",
                    AttendeeResponse::Declined => "Invitation declined",
                    AttendeeResponse::NeedsAction => "Response updated",
                };
                self.post_message(msg);
            }
            Err(err) => {
                self.handle_write_failure(&acc, provider, 0, &err, Some(&src), transport.as_ref());
            }
        }
    }

    fn run_oauth_write<F>(
        &self,
        acc: &CalendarAccountRow,
        provider: CalendarProvider,
        op: F,
    ) -> Result<(), WriteError>
    where
        F: Fn(&str) -> Result<(), WriteError>,
    {
        self.run_oauth_write_with(
            acc.id,
            |force_refresh| self.obtain_oauth_token(acc, provider, force_refresh),
            op,
        )
    }

    pub(super) fn run_oauth_write_with<T, F>(
        &self,
        account_id: i64,
        fetch_token: T,
        op: F,
    ) -> Result<(), WriteError>
    where
        T: Fn(bool) -> Result<String, (CalendarAccountState, CalendarReason, i32)>,
        F: Fn(&str) -> Result<(), WriteError>,
    {
        let map_token_err = |(state, reason, host_status)| {
            self.update_account_failure(account_id, state, reason, host_status);
            if state == CalendarAccountState::NeedsSignIn {
                WriteError::Unauthorized
            } else {
                WriteError::Network(reason)
            }
        };
        let token = fetch_token(false).map_err(map_token_err)?;
        match op(&token) {
            Err(WriteError::Unauthorized) => {
                let fresh = fetch_token(true).map_err(map_token_err)?;
                op(&fresh)
            }
            other => other,
        }
    }

    pub(super) fn handle_write_failure(
        &self,
        acc: &CalendarAccountRow,
        provider: CalendarProvider,
        page_no: u32,
        err: &WriteError,
        source_for_resync: Option<&CalendarSourceRow>,
        transport: &dyn CalendarTransport,
    ) {
        warn!(provider = provider.display_name(), "calendar_write_failed");
        match err {
            WriteError::Unauthorized => {
                let state = match provider {
                    CalendarProvider::Icloud => CalendarAccountState::NeedsPassword,
                    CalendarProvider::Google | CalendarProvider::Microsoft => {
                        CalendarAccountState::NeedsSignIn
                    }
                };
                self.update_account_failure(acc.id, state, CalendarReason::None, 0);
            }
            WriteError::NotFound => {
                if let Some(src) = source_for_resync {
                    self.sync_single_source_after_write(acc, src, provider, transport);
                }
            }
            _ => {}
        }
        match err {
            WriteError::FieldError { field, message } if page_no != 0 => {
                self.fail_form(page_no, Some(field), message);
            }
            other => {
                self.fail_or_message(page_no, &other.user_message(provider));
            }
        }
    }

    fn fail_form(&self, page_no: u32, field: Option<&str>, message: &str) {
        let mut errs = BTreeMap::new();
        errs.insert(field.unwrap_or("").to_owned(), message.to_owned());
        let _ = self.pages.finish_errors(&errs);
        self.post_page_state(page_no);
    }

    fn fail_or_message(&self, page_no: u32, message: &str) {
        if page_no != 0 {
            self.fail_form(page_no, None, message);
        } else {
            self.post_message(message);
        }
    }

    /// Triggers an immediate sync of only `src` after a successful write (or 404).
    fn sync_single_source_after_write(
        &self,
        acc: &CalendarAccountRow,
        src: &CalendarSourceRow,
        provider: CalendarProvider,
        transport: &dyn CalendarTransport,
    ) {
        let zone = self.current_zone();
        let now_s = self.now_secs();
        let window = compute_sync_window(now_s, zone.as_ref());
        // Force a fresh window read by clearing cached ctag/sync_token on the copy passed in.
        let mut fresh_src = src.clone();
        fresh_src.ctag.clear();
        fresh_src.sync_token.clear();
        let slice = [(fresh_src, true)];

        match provider {
            CalendarProvider::Google => {
                if let Ok(tok) = self.obtain_oauth_token(acc, provider, false) {
                    let _ = self.sync_google_sources(acc, &tok, &slice, transport, &window, now_s);
                }
            }
            CalendarProvider::Microsoft => {
                if let Ok(tok) = self.obtain_oauth_token(acc, provider, false) {
                    let _ = self.sync_graph_sources(acc, &tok, &slice, transport, &window, now_s);
                }
            }
            CalendarProvider::Icloud => {
                if let Some(pw) = self.read_icloud_password(acc.id) {
                    let mut ctags = std::collections::HashMap::new();
                    ctags.insert(src.remote_id.clone(), String::new());
                    let _ = self
                        .sync_icloud_sources(acc, &pw, &slice, &ctags, transport, &window, now_s);
                }
            }
        }
        self.rebuild_snapshot_and_publish(zone.as_ref());
    }

    fn find_snapshot_event(&self, item_key: &str) -> Option<std::sync::Arc<CalendarEvent>> {
        self.snapshot()
            .events
            .iter()
            .find(|e| e.item_key == item_key)
            .cloned()
    }

    fn find_account_and_source(
        &self,
        calendar_id: u64,
    ) -> Option<(CalendarAccountRow, CalendarSourceRow, CalendarProvider)> {
        let cal_i64 = i64::try_from(calendar_id).ok()?;
        let st = lock(&self.state);
        let src = st.sources.iter().find(|s| s.id == cal_i64)?.clone();
        let acc = st
            .accounts
            .iter()
            .find(|a| a.id == src.account_id && !a.removing)?
            .clone();
        let provider = CalendarProvider::from_u32(acc.provider)?;
        Some((acc, src, provider))
    }

    pub(super) fn fresh_write_id(&self) -> String {
        let seq = self.next_write_seq();
        let now = self.now_secs().unsigned_abs();
        let mut entropy = [0_u8; 16];
        let _ = SystemRandom::new().fill(&mut entropy);
        let mut hasher = blake3::Hasher::new();
        hasher.update(&now.to_le_bytes());
        hasher.update(&seq.to_le_bytes());
        hasher.update(&entropy);
        let hash = hasher.finalize();
        let bytes = hash.as_bytes();
        let mut out = String::with_capacity(32);
        for b in &bytes[..16] {
            use std::fmt::Write;
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    }
}
