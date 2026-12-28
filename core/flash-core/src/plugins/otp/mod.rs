//! 2FA / OTP plugin (`Scope::Otp`, `PluginId::OTP`).
//!
//! Combines offline RFC 6238 TOTP generation (keychain-backed secret seeds, zero plaintext secret
//! storage) with verification code extraction from recent clipboard text, typed queries, and
//! optional silent read-only macOS `Messages/chat.db`.

pub mod extract;
pub mod store;
pub mod totp;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flash_plugin_host::SecretString;
use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier, fold_into};

use self::extract::{
    DEFAULT_MESSAGES_WINDOW_SECS, ExtractedOtp, extract_otp_codes, read_messages_db_otps,
};
use self::store::{OtpAccountMeta, OtpStore};
use self::totp::{OtpUri, format_code_display};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::cloud::HostServices;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::plugins::clipboard::ClipboardPlugin;
use crate::row_actions::{
    ActionsOut, ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowPlace, Shortcut, ShortcutKey,
};
use crate::search::Shared;

const PRIMARY_ENTER: Shortcut = Shortcut::primary(ShortcutKey::Enter, 0);
const DELETE_SHORTCUT: Shortcut = Shortcut::primary(ShortcutKey::Backspace, 0);

const COPY_CODE: RowAction = RowAction::activate(Pick::Primary, ENTER, "Copy Code", "Copy Code");
const PASTE_CODE: RowAction =
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Paste Code", "Paste Code");
const DELETE_ACCOUNT: RowAction = RowAction::activate(
    Pick::Action3,
    DELETE_SHORTCUT,
    "Delete Account",
    "Delete Account",
)
.with_flags(ROW_ACTION_FLAG_DESTRUCTIVE);
const ADD_ACCOUNT: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Add 2FA Account", "Add 2FA Account");

const ROW_ID_ADD_PENDING: &str = "add.pending";
const ROW_ID_INVALID_URI: &str = "info.invalid";
const ROW_ID_EMPTY: &str = "info.empty";
const ACCOUNT_PREFIX: &str = "acct.";
const EXTRACTED_PREFIX: &str = "ext.";

#[derive(Default)]
struct EphemeralState {
    pending_uri: Option<OtpUri>,
    extracted_codes: HashMap<String, SecretString>,
}

impl Drop for EphemeralState {
    fn drop(&mut self) {
        self.clear();
    }
}

impl EphemeralState {
    fn clear(&mut self) {
        self.pending_uri = None;
        for (_, mut code) in self.extracted_codes.drain() {
            code.clear();
        }
    }
}

/// Built-in 2FA / OTP plugin (`Scope::Otp`).
pub struct OtpPlugin {
    enabled: bool,
    store: Arc<OtpStore>,
    clock: Arc<CoreClock>,
    clipboard: Arc<ClipboardPlugin>,
    search: Arc<Shared>,
    messages_db_path: Option<PathBuf>,
    ephemeral: Arc<Mutex<EphemeralState>>,
}

impl std::fmt::Debug for OtpPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OtpPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl OtpPlugin {
    /// Creates an OTP plugin backed by `data_dir` metadata, `host` keychain callbacks, and
    /// `clipboard` for verification code extraction.
    #[must_use]
    pub(crate) fn new(
        enabled: bool,
        data_dir: &Path,
        home_dir: Option<&Path>,
        host: Option<Arc<dyn HostServices>>,
        clock: Arc<CoreClock>,
        clipboard: Arc<ClipboardPlugin>,
        search: Arc<Shared>,
    ) -> Self {
        let messages_db_path = default_messages_db_path(home_dir);
        Self {
            enabled,
            store: Arc::new(OtpStore::new(data_dir, host)),
            clock,
            clipboard,
            search,
            messages_db_path,
            ephemeral: Arc::new(Mutex::new(EphemeralState::default())),
        }
    }

    /// Wipes cached seeds and ephemeral extracted codes when leaving `Scope::Otp`.
    pub fn leave_scope(&self) {
        self.store.clear_ram_cache();
        if let Ok(mut eph) = self.ephemeral.lock() {
            eph.clear();
        }
    }

    fn now_secs(&self) -> u64 {
        let ms = self.clock.now_ms();
        u64::try_from(ms.max(0) / 1000).unwrap_or(0)
    }

    fn collect_extracted_codes(&self) -> Vec<(String, ExtractedOtp, &'static str)> {
        let mut results = Vec::new();
        let mut seen = HashSet::new();

        for offset in 0..2 {
            if let Ok(Some(text)) = self.clipboard.text_at_offset(offset) {
                for item in extract_otp_codes(&text) {
                    if seen.insert(item.code.clone()) {
                        let id = format!("{EXTRACTED_PREFIX}clip.{}", results.len());
                        results.push((id, item, "Clipboard"));
                    }
                }
            }
        }

        if let Some(db_path) = &self.messages_db_path {
            let msg_codes =
                read_messages_db_otps(db_path, self.clock.now_ms(), DEFAULT_MESSAGES_WINDOW_SECS);
            for item in msg_codes {
                if seen.insert(item.code.clone()) {
                    let id = format!("{EXTRACTED_PREFIX}msg.{}", results.len());
                    results.push((id, item, "Messages"));
                }
            }
        }

        results
    }
}

fn default_messages_db_path(home_dir: Option<&Path>) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        home_dir.map(|home| home.join("Library").join("Messages").join("chat.db"))
    } else {
        None
    }
}

impl Plugin for OtpPlugin {
    fn id(&self) -> u16 {
        PluginId::OTP
    }

    fn name(&self) -> &'static str {
        "otp"
    }

    fn scope(&self) -> Scope {
        Scope::Otp
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::Otp
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::Otp
    }

    fn learns(&self) -> bool {
        false
    }

    fn allows_shortcut(&self, _stable_id: &str) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        let accounts = self.store.list_accounts();
        let extracted = self.collect_extracted_codes();
        if let Ok(mut eph) = self.ephemeral.lock() {
            eph.extracted_codes.clear();
            for (id, item, _) in &extracted {
                eph.extracted_codes
                    .insert(id.clone(), SecretString::from_text(&item.code));
            }
        }
        Arc::new(OtpView {
            store: Arc::clone(&self.store),
            ephemeral: Arc::clone(&self.ephemeral),
            accounts,
            extracted,
            now_secs: self.now_secs(),
            cached: Mutex::new(None),
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == ROW_ID_ADD_PENDING {
            out.push(ADD_ACCOUNT);
        } else if stable_id.starts_with(ACCOUNT_PREFIX) {
            out.push(COPY_CODE);
            out.push(PASTE_CODE);
            out.push(DELETE_ACCOUNT);
        } else if stable_id.starts_with(EXTRACTED_PREFIX) {
            out.push(COPY_CODE);
            out.push(PASTE_CODE);
        }
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if stable_id == ROW_ID_ADD_PENDING {
            let pending = self
                .ephemeral
                .lock()
                .ok()
                .and_then(|mut eph| eph.pending_uri.take());
            let Some(uri) = pending else {
                return Ok(Action::ShowMessage(
                    "Paste an otpauth://totp/... URI to add an account".to_owned(),
                ));
            };
            return match self.store.add_account(&uri, self.clock.now_ms()) {
                Ok(meta) => {
                    self.search.mark_stale();
                    Ok(Action::ShowMessage(format!(
                        "Added 2FA account: {}",
                        meta.display_name()
                    )))
                }
                Err(err) => Ok(Action::ShowMessage(format!(
                    "Could not save 2FA secret: {err}"
                ))),
            };
        }

        if stable_id == ROW_ID_INVALID_URI || stable_id == ROW_ID_EMPTY {
            return Ok(Action::None);
        }

        if let Some(acct_id) = stable_id.strip_prefix(ACCOUNT_PREFIX) {
            return match pick {
                Pick::Primary => {
                    let totp = self
                        .store
                        .generate_for_account(acct_id, self.now_secs())
                        .map_err(|_| Error::NotFound { what: "otp" })?;
                    Ok(Action::CopyConcealed(totp.code))
                }
                Pick::Alternate => {
                    let totp = self
                        .store
                        .generate_for_account(acct_id, self.now_secs())
                        .map_err(|_| Error::NotFound { what: "otp" })?;
                    Ok(Action::PasteResult(totp.code))
                }
                Pick::Action3 => match self.store.delete_account(acct_id) {
                    Ok(removed) => {
                        self.search.mark_stale();
                        Ok(Action::ShowMessage(format!(
                            "Deleted 2FA account: {}",
                            removed.display_name()
                        )))
                    }
                    Err(_) => Err(Error::NotFound { what: "otp" }),
                },
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }

        if stable_id.starts_with(EXTRACTED_PREFIX) {
            let code = self.ephemeral.lock().ok().and_then(|eph| {
                eph.extracted_codes
                    .get(stable_id)
                    .map(|s| s.as_str().to_owned())
            });
            let Some(code) = code else {
                return Err(Error::NotFound { what: "otp" });
            };
            return match pick {
                Pick::Primary => Ok(Action::CopyConcealed(code)),
                Pick::Alternate => Ok(Action::PasteResult(code)),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }

        Err(Error::NotFound { what: "otp" })
    }

    fn scope_left(&self, scope: Scope) {
        if scope == Scope::Otp {
            self.leave_scope();
        }
    }
}

#[derive(Clone)]
struct OtpRowData {
    kind: RecordKind,
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
    icon_key: &'static str,
}

struct OtpView {
    store: Arc<OtpStore>,
    ephemeral: Arc<Mutex<EphemeralState>>,
    accounts: Vec<OtpAccountMeta>,
    extracted: Vec<(String, ExtractedOtp, &'static str)>,
    now_secs: u64,
    cached: Mutex<Option<(String, Vec<OtpRowData>)>>,
}

impl OtpView {
    fn build_provisioning_row(&self, trimmed: &str) -> Vec<OtpRowData> {
        match OtpUri::parse(trimmed) {
            Ok(uri) => {
                let title = format!("Add 2FA Account: {}", uri.display_name());
                let subtitle = if cfg!(target_os = "linux") {
                    format!(
                        "Save secret to OS keyring ({} digits, {}s, {})",
                        uri.digits,
                        uri.period,
                        uri.algorithm.as_str()
                    )
                } else {
                    format!(
                        "Save secret to OS keychain ({} digits, {}s, {})",
                        uri.digits,
                        uri.period,
                        uri.algorithm.as_str()
                    )
                };
                if let Ok(mut eph) = self.ephemeral.lock() {
                    eph.pending_uri = Some(uri);
                }
                vec![OtpRowData {
                    kind: RecordKind::Command,
                    stable_id: ROW_ID_ADD_PENDING.to_owned(),
                    title,
                    subtitle,
                    accessory: "Add".to_owned(),
                    icon_key: "security.otp",
                }]
            }
            Err(err) => {
                if let Ok(mut eph) = self.ephemeral.lock() {
                    eph.pending_uri = None;
                }
                vec![OtpRowData {
                    kind: RecordKind::Command,
                    stable_id: ROW_ID_INVALID_URI.to_owned(),
                    title: "Invalid otpauth:// URI".to_owned(),
                    subtitle: err.to_string(),
                    accessory: String::new(),
                    icon_key: "security.otp",
                }]
            }
        }
    }

    fn push_query_extracted_rows(
        &self,
        trimmed: &str,
        seen_codes: &mut HashSet<String>,
        rows: &mut Vec<OtpRowData>,
    ) {
        if trimmed.is_empty() {
            return;
        }
        let query_codes = extract_otp_codes(trimmed);
        if query_codes.is_empty() {
            return;
        }
        let Ok(mut eph) = self.ephemeral.lock() else {
            return;
        };
        for (idx, item) in query_codes.into_iter().enumerate() {
            if seen_codes.insert(item.code.clone()) {
                let id = format!("{EXTRACTED_PREFIX}query.{idx}");
                let display = format_code_display(&item.code);
                eph.extracted_codes
                    .insert(id.clone(), SecretString::from_text(&item.code));
                rows.push(OtpRowData {
                    kind: RecordKind::PasswordItem,
                    stable_id: id,
                    title: display,
                    subtitle: "Extracted OTP Code".to_owned(),
                    accessory: "Input".to_owned(),
                    icon_key: "otp.code",
                });
            }
        }
    }

    fn build_rows(&self, raw_query: &str, folded_query: &str) -> Vec<OtpRowData> {
        const SCHEME: &str = "otpauth://";
        let trimmed = raw_query.trim();

        // Provisioning URI mode: parse otpauth://totp/... without ever placing secret in stable_id.
        if trimmed
            .get(..SCHEME.len())
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case(SCHEME))
        {
            return self.build_provisioning_row(trimmed);
        }

        let mut rows = Vec::new();
        let mut seen_codes = HashSet::new();

        // 1. Live OTP extraction if the user pasted a verification message directly into the query.
        self.push_query_extracted_rows(trimmed, &mut seen_codes, &mut rows);

        // 2. Extracted clipboard / Messages codes (filtered by query when non-empty).
        for (id, item, source) in &self.extracted {
            if !seen_codes.insert(item.code.clone()) {
                continue;
            }
            let subtitle = if item.source_label.is_empty() {
                format!("{source} OTP Code")
            } else {
                format!("{source} OTP Code ({})", item.source_label)
            };
            if !folded_query.is_empty()
                && !matches_folded_words(
                    &format!("{} {subtitle} {source}", item.code),
                    folded_query,
                )
            {
                continue;
            }
            rows.push(OtpRowData {
                kind: RecordKind::PasswordItem,
                stable_id: id.clone(),
                title: format_code_display(&item.code),
                subtitle,
                accessory: (*source).to_owned(),
                icon_key: "otp.code",
            });
        }

        // 3. Saved TOTP accounts with live RFC 6238 code and remaining-seconds badge.
        for acct in &self.accounts {
            let title = if acct.issuer.is_empty() {
                acct.label.clone()
            } else {
                acct.issuer.clone()
            };
            let subtitle = if acct.issuer.is_empty() || acct.label.is_empty() {
                format!("TOTP ({} digits)", acct.digits)
            } else {
                acct.label.clone()
            };
            if !folded_query.is_empty()
                && !matches_folded_words(&format!("{} {}", acct.issuer, acct.label), folded_query)
            {
                continue;
            }
            let accessory = match self.store.generate_for_account(&acct.id, self.now_secs) {
                Ok(totp) => format!(
                    "{} ({}s)",
                    format_code_display(&totp.code),
                    totp.remaining_secs
                ),
                Err(_) => if cfg!(target_os = "linux") {
                    "Keyring locked"
                } else {
                    "Keychain locked"
                }
                .to_owned(),
            };
            rows.push(OtpRowData {
                kind: RecordKind::PasswordItem,
                stable_id: format!("{ACCOUNT_PREFIX}{}", acct.id),
                title,
                subtitle,
                accessory,
                icon_key: "otp.account",
            });
        }

        if rows.is_empty() && folded_query.is_empty() {
            rows.push(OtpRowData {
                kind: RecordKind::Command,
                stable_id: ROW_ID_EMPTY.to_owned(),
                title: "No 2FA Accounts".to_owned(),
                subtitle: "Paste an otpauth://totp/... URI to add an account".to_owned(),
                accessory: String::new(),
                icon_key: "security.otp",
            });
        }

        rows
    }
}

fn matches_folded_words(text: &str, folded_query: &str) -> bool {
    let mut folded = String::new();
    fold_into(text, &mut folded);
    folded_query
        .split_whitespace()
        .all(|word| folded.contains(word))
}

impl PluginView for OtpView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let mut guard = crate::sync::lock(&self.cached);
        let rows = match guard.as_ref() {
            Some((cached_raw, rows)) if cached_raw == q.raw => rows,
            _ => {
                let evaluated = self.build_rows(q.raw, q.folded.text());
                &guard.insert((q.raw.to_owned(), evaluated)).1
            }
        };
        for (idx, row) in rows.iter().enumerate() {
            let slot = u32::try_from(idx).unwrap_or(u32::MAX);
            out.push(Hit {
                plugin: PluginId::OTP,
                slot,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
                title_len: u16::try_from(row.title.len()).unwrap_or(u16::MAX),
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let mut guard = crate::sync::lock(&self.cached);
        if guard
            .as_ref()
            .is_none_or(|(cached_raw, _)| cached_raw != input.raw)
        {
            let mut folded = String::new();
            fold_into(input.raw, &mut folded);
            let evaluated = self.build_rows(input.raw, &folded);
            *guard = Some((input.raw.to_owned(), evaluated));
        }
        let item = guard.as_ref()?.1.get(hit.slot as usize)?.clone();
        drop(guard);
        scratch.title = item.title;
        scratch.subtitle = item.subtitle;
        scratch.icon_key.clear();
        scratch.icon_key.push_str(item.icon_key);
        scratch.accessory = item.accessory;
        scratch.stable_id = item.stable_id;
        Some(Row {
            kind: item.kind,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: "",
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use flash_search::fold_into;

    use super::{EphemeralState, OtpStore, OtpView};

    fn rows_for(query: &str) -> Vec<(String, String)> {
        let dir = flash_testkit::Scratch::new("otp-rows", "utf8");
        let view = OtpView {
            store: Arc::new(OtpStore::new(dir.path(), None)),
            ephemeral: Arc::new(Mutex::new(EphemeralState::default())),
            accounts: Vec::new(),
            extracted: Vec::new(),
            now_secs: 0,
            cached: Mutex::new(None),
        };
        let mut folded = String::new();
        fold_into(query, &mut folded);
        view.build_rows(query, &folded)
            .into_iter()
            .map(|row| (row.stable_id, row.title))
            .collect()
    }

    #[test]
    fn turkish_message_whose_scheme_cut_splits_a_letter_still_yields_its_code() {
        // Byte 10 falls inside the "ğ", where the provisioning check cuts.
        assert_eq!(
            rows_for("Gönderdiğiniz kod 482910"),
            [("ext.query.0".to_owned(), "482 910".to_owned())]
        );
    }
}
