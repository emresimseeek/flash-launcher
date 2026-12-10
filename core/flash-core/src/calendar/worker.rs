//! Background calendar worker operations: provider sync, OAuth connect, iCloud connect, and
//! crash-safe account removal.
//!
//! Runs exclusively on the lazy `flash.calendar` worker thread (never on UI, search, or keystroke
//! threads) and logs only operation names, provider kinds, status codes, and counts.

use std::path::Path;

use flash_http::{ProxyChoice, ProxySetting, ProxySettings, resolve_proxy_choice};
use flash_store::{CalendarAccountRow, WriteOp, open_reader};
use tracing::{info, warn};

use crate::oauth::{GrantError, GrantSpec, OAuthState};

use super::caldav::{self, CalDavError};
use super::model::{CalendarAccountState, CalendarProvider, CalendarReason};
use super::service::CalendarService;
use super::state_ops::{map_grant_error, map_oauth_reason};
use super::transport::{
    CalendarTransport, FixtureCalendarTransport, GOOGLE_API_HOST, GRAPH_API_HOST,
    ICLOUD_CALDAV_HOST, LiveCalendarTransport,
};
use super::window::compute_sync_window;

/// Google Calendar OAuth scopes (narrowest covering calendar listing and events).
pub const GOOGLE_CALENDAR_SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
    "https://www.googleapis.com/auth/calendar.events",
];
/// Microsoft Graph Calendar OAuth scopes.
pub const MICROSOFT_CALENDAR_SCOPES: &[&str] = &[
    "offline_access",
    "https://graph.microsoft.com/Calendars.ReadWrite",
];

/// Builds the OS keychain key for an iCloud `CalDAV` account's app-specific password.
#[must_use]
pub fn icloud_secret_key(account_id: i64) -> String {
    format!("calendar-caldav {account_id}")
}

/// Builds the `OAuthService` owner key for a Google or Microsoft calendar account.
#[must_use]
pub fn oauth_owner_key(account_id: i64) -> String {
    format!("native:calendar:{account_id}")
}

/// Builds an `OAuthService` [`GrantSpec`] for a Google or Microsoft calendar account.
#[must_use]
pub fn calendar_grant_spec(
    account_id: i64,
    provider: CalendarProvider,
    developer_mode: bool,
) -> Option<GrantSpec> {
    let (reg_id, scopes) = match provider {
        CalendarProvider::Google => ("google-calendar", GOOGLE_CALENDAR_SCOPES),
        CalendarProvider::Microsoft => ("microsoft", MICROSOFT_CALENDAR_SCOPES),
        CalendarProvider::Icloud => return None,
    };
    Some(GrantSpec {
        owner: oauth_owner_key(account_id),
        registration_id: reg_id.to_owned(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
        user_client_id: None,
        custom: None,
        developer_mode,
        api_origin: None,
    })
}

impl CalendarService {
    /// Loads accounts, sources, and cached events from `flash.db` on the worker/loader thread.
    pub(crate) fn load_state_from_disk(&self, load_events: bool) {
        let db_dir = self.db_dir();
        let Ok(reader) = open_reader(db_dir) else {
            return;
        };
        let (accounts, next_acc) = reader.load_calendar_accounts().unwrap_or((Vec::new(), 1));
        let (sources, next_src) = reader.load_calendar_sources().unwrap_or((Vec::new(), 1));
        let (events, skipped) = if load_events {
            reader.load_calendar_events().unwrap_or((Vec::new(), 0))
        } else {
            (Vec::new(), 0)
        };
        if skipped > 0 {
            warn!(skipped, "calendar_load_skipped_unreadable_rows");
        }
        self.replace_loaded_state(accounts, next_acc, sources, next_src, events);
    }

    /// Completes any crash-interrupted account removals (`removing == 1`) before syncing.
    pub(crate) fn finish_pending_removals(&self) {
        let pending = self.removing_accounts();
        for acc in pending {
            self.finish_one_removal(&acc);
        }
    }

    pub(crate) fn finish_one_removal(&self, acc: &CalendarAccountRow) {
        let provider = CalendarProvider::from_u32(acc.provider).unwrap_or(CalendarProvider::Google);
        match provider {
            CalendarProvider::Icloud => {
                if let Some(host) = &self.host {
                    let key = icloud_secret_key(acc.id);
                    // During shutdown the host may refuse the delete; the row keeps `removing`,
                    // so the next start deletes the password before the row.
                    if host.secret_delete(&key).is_err() && self.is_closing() {
                        return;
                    }
                }
            }
            CalendarProvider::Google | CalendarProvider::Microsoft => {
                if let Some(oauth) = self.oauth_service()
                    && let Some(spec) = calendar_grant_spec(acc.id, provider, self.developer_mode())
                {
                    oauth.cancel(&spec.owner);
                    oauth.remove(spec);
                }
            }
        }
        self.send_write(WriteOp::CalendarAccountDelete { id: acc.id });
        self.drop_account_in_memory(acc.id);
        let zone = self.current_zone();
        self.rebuild_snapshot_and_publish(zone.as_ref());
    }

    /// Connects a new iCloud account: probes `PROPFIND current-user-principal`, stores the
    /// password in the OS keychain only on 207 success, then persists the account and syncs.
    pub(crate) fn worker_connect_icloud(&self, account_id: i64, user: String, password: &str) {
        let transport = self.build_transport(CalendarProvider::Icloud);
        let now_s = self.now_secs();
        let discovered = caldav::discover_home(transport.as_ref(), &user, password);
        match discovered {
            Ok((principal, home_url)) => {
                let Some(host) = &self.host else {
                    self.fail_and_remove_checking_account(
                        account_id,
                        CalendarReason::SecretStore,
                        0,
                    );
                    return;
                };
                let key = icloud_secret_key(account_id);
                if let Err((_, os_code)) = host.secret_write(&key, password.as_bytes()) {
                    self.fail_and_remove_checking_account(
                        account_id,
                        CalendarReason::SecretStore,
                        os_code,
                    );
                    return;
                }
                let updated = CalendarAccountRow {
                    id: account_id,
                    provider: CalendarProvider::Icloud as u32,
                    address: user,
                    grant_id: String::new(),
                    principal,
                    home_url,
                    state: CalendarAccountState::Connected as u32,
                    reason: CalendarReason::None as u32,
                    host_status: 0,
                    synced_at: 0,
                    created_at: now_s,
                    removing: false,
                };
                self.dedup_and_commit_account(updated.clone());
                info!(
                    provider = "icloud",
                    op = "connect",
                    "calendar_account_connected"
                );
                self.sync_one_account(updated.id, Some(transport.as_ref()));
            }
            Err(CalDavError::Unauthorized) => {
                self.update_account_failure(
                    account_id,
                    CalendarAccountState::NeedsPassword,
                    CalendarReason::WrongPassword,
                    0,
                );
            }
            Err(CalDavError::RateLimited(_)) => {
                self.update_account_failure(
                    account_id,
                    CalendarAccountState::NeedsPassword,
                    CalendarReason::RateLimited,
                    0,
                );
            }
            Err(CalDavError::StaleHome) => {
                self.update_account_failure(
                    account_id,
                    CalendarAccountState::NeedsPassword,
                    CalendarReason::Server,
                    0,
                );
            }
            Err(CalDavError::Reason(reason)) => {
                self.update_account_failure(
                    account_id,
                    CalendarAccountState::NeedsPassword,
                    reason,
                    0,
                );
            }
        }
    }

    /// Starts an OAuth connect flow for Google or Microsoft (or completes immediately under an
    /// active test fixture source).
    pub(crate) fn worker_connect_oauth(&self, account_id: i64, provider: CalendarProvider) {
        if self.has_fixture_source() {
            let now_s = self.now_secs();
            let row = CalendarAccountRow {
                id: account_id,
                provider: provider as u32,
                address: String::new(),
                grant_id: format!("fixture-{account_id}"),
                principal: String::new(),
                home_url: String::new(),
                state: CalendarAccountState::Connected as u32,
                reason: CalendarReason::None as u32,
                host_status: 0,
                synced_at: 0,
                created_at: now_s,
                removing: false,
            };
            self.commit_account_row(row);
            let transport = self.build_transport(provider);
            self.sync_one_account(account_id, Some(transport.as_ref()));
            return;
        }
        let Some(spec) = calendar_grant_spec(account_id, provider, self.developer_mode()) else {
            return;
        };
        let Some(oauth) = self.oauth_service() else {
            self.update_account_failure(
                account_id,
                CalendarAccountState::NeedsSignIn,
                CalendarReason::Server,
                0,
            );
            return;
        };
        match oauth.begin(spec) {
            Ok(_) => {
                self.worker_handle_oauth_progress(account_id);
            }
            Err(err) => {
                let (reason, host_status) = map_grant_error(&err);
                self.update_account_failure(
                    account_id,
                    CalendarAccountState::NeedsSignIn,
                    reason,
                    host_status,
                );
            }
        }
    }

    /// Applies an `OAuthService` progress update for `account_id`.
    pub(crate) fn worker_handle_oauth_progress(&self, account_id: i64) {
        let Some(mut acc) = self.account_row(account_id) else {
            return;
        };
        let owner = oauth_owner_key(account_id);
        let Some(progress) = self.oauth_service().and_then(|o| o.snapshot(&owner)) else {
            return;
        };
        match progress.state {
            OAuthState::Starting
            | OAuthState::InBrowser
            | OAuthState::CodeShown
            | OAuthState::Finishing => {
                acc.state = CalendarAccountState::Authorizing as u32;
                acc.reason = CalendarReason::None as u32;
                acc.host_status = 0;
                self.set_authorize_url(account_id, progress.open_url.clone());
                self.update_account_in_memory(acc);
            }
            OAuthState::SignedIn => {
                let provider =
                    CalendarProvider::from_u32(acc.provider).unwrap_or(CalendarProvider::Google);
                self.set_authorize_url(account_id, String::new());
                acc.state = CalendarAccountState::Connected as u32;
                acc.reason = CalendarReason::None as u32;
                acc.host_status = 0;
                acc.grant_id = owner;
                self.commit_account_row(acc);
                let transport = self.build_transport(provider);
                self.sync_one_account(account_id, Some(transport.as_ref()));
            }
            OAuthState::SignedOut => {
                self.set_authorize_url(account_id, String::new());
                let reason = map_oauth_reason(progress.reason);
                self.update_account_failure(
                    account_id,
                    CalendarAccountState::NeedsSignIn,
                    reason,
                    progress.host_status,
                );
            }
            OAuthState::SigningOut => {}
        }
    }

    /// Syncs all connected accounts sequentially (one request in flight at a time).
    pub(crate) fn worker_sync_all(&self) {
        self.finish_pending_removals();
        if !self.is_enabled() {
            return;
        }
        let account_ids: Vec<i64> = self
            .active_account_rows()
            .into_iter()
            .filter(|a| a.state == CalendarAccountState::Connected as u32)
            .map(|a| a.id)
            .collect();
        if account_ids.is_empty() {
            return;
        }
        for id in account_ids {
            if self.is_closing() || !self.is_enabled() {
                break;
            }
            self.sync_one_account(id, None);
        }
    }

    fn sync_one_account(&self, account_id: i64, transport: Option<&dyn CalendarTransport>) {
        let Some(acc) = self.account_row(account_id) else {
            return;
        };
        if acc.removing {
            return;
        }
        let Some(provider) = CalendarProvider::from_u32(acc.provider) else {
            return;
        };
        let owned;
        let transport = if let Some(t) = transport {
            t
        } else {
            owned = self.build_transport(provider);
            owned.as_ref()
        };
        let zone = self.current_zone();
        let now_s = self.now_secs();
        let window = compute_sync_window(now_s, zone.as_ref());

        match provider {
            CalendarProvider::Google => {
                self.sync_google_account(&acc, transport, &window, zone.as_ref());
            }
            CalendarProvider::Microsoft => {
                self.sync_microsoft_account(&acc, transport, &window, zone.as_ref());
            }
            CalendarProvider::Icloud => {
                self.sync_icloud_account(&acc, transport, &window, zone.as_ref());
            }
        }
    }

    pub(super) fn obtain_oauth_token(
        &self,
        acc: &CalendarAccountRow,
        provider: CalendarProvider,
        force_refresh: bool,
    ) -> Result<String, (CalendarAccountState, CalendarReason, i32)> {
        if self.has_fixture_source() {
            return Ok("fixture-token".to_owned());
        }
        let spec = calendar_grant_spec(acc.id, provider, self.developer_mode()).ok_or((
            CalendarAccountState::NeedsSignIn,
            CalendarReason::Server,
            0,
        ))?;
        let oauth = self.oauth_service().ok_or((
            CalendarAccountState::NeedsSignIn,
            CalendarReason::Server,
            0,
        ))?;
        match oauth.access_token(&spec, force_refresh) {
            Ok(tok) => Ok(tok.access_token),
            Err(GrantError::Expired) => {
                Err((CalendarAccountState::NeedsSignIn, CalendarReason::None, 0))
            }
            Err(err) => {
                let (reason, host_status) = map_grant_error(&err);
                let state = if matches!(err, GrantError::ClientIdChanged) {
                    CalendarAccountState::NeedsSignIn
                } else {
                    CalendarAccountState::Connected
                };
                Err((state, reason, host_status))
            }
        }
    }

    pub(super) fn build_transport(&self, provider: CalendarProvider) -> Box<dyn CalendarTransport> {
        if let Some(dir) = self.fixture_source_dir() {
            return Box::new(FixtureCalendarTransport::new(dir));
        }
        let api_host = match provider {
            CalendarProvider::Google => GOOGLE_API_HOST,
            CalendarProvider::Microsoft => GRAPH_API_HOST,
            CalendarProvider::Icloud => ICLOUD_CALDAV_HOST,
        };
        let proxy = self.read_proxy_choice(api_host);
        let ua = format!("Flash/{}", env!("CARGO_PKG_VERSION"));
        Box::new(LiveCalendarTransport::new(proxy, ua))
    }

    fn read_proxy_choice(&self, api_host: &str) -> ProxyChoice {
        let Some(host) = &self.host else {
            return ProxyChoice::Direct { auto_only: false };
        };
        let Ok(raw) = host.proxy_read() else {
            return ProxyChoice::Direct { auto_only: false };
        };
        let (settings, _) = ProxySettings::parse(&raw);
        resolve_proxy_choice(&ProxySetting::System, Some(&settings), api_host)
    }

    fn db_dir(&self) -> &Path {
        &self.db_dir
    }
}
