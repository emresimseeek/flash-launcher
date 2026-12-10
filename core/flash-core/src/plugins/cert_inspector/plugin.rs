//! `Scope::CertInspector` plugin implementation.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::parser::{
    PRIVATE_KEY_WARNING, ParsedCertificate, contains_private_key, format_cert_summary,
    inspect_cert_bytes, inspect_cert_file,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const SUMMARY_ID: &str = "cert:summary";
const FINGERPRINT_ID: &str = "cert:sha256";
const PROMPT_ID: &str = "cert:prompt";
const PRIVKEY_ID: &str = "cert:privkey";
const DETAIL_PREFIX: &str = "cert:detail:";

const CERT_FILE_ACTIONS: [RowAction; 4] = [
    RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Certificate Summary",
        "Copy Summary",
    ),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy SHA-256 Fingerprint",
        "Copy SHA-256",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Reveal File", "Reveal"),
    RowAction::activate_unkeyed(Pick::Action4, "Copy Path", "Copy Path"),
];

const CERT_INLINE_ACTIONS: [RowAction; 2] = [
    RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Certificate Summary",
        "Copy Summary",
    ),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy SHA-256 Fingerprint",
        "Copy SHA-256",
    ),
];

/// Shared state for `CertInspectorPlugin` caching the most recently parsed certificate.
pub struct CertInspectorState {
    last_cert: Mutex<Option<ParsedCertificate>>,
}

impl std::fmt::Debug for CertInspectorState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CertInspectorState").finish_non_exhaustive()
    }
}

impl Default for CertInspectorState {
    fn default() -> Self {
        Self::new()
    }
}

impl CertInspectorState {
    /// Creates an empty certificate inspector state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            last_cert: Mutex::new(None),
        }
    }

    /// Stores the latest inspected certificate.
    pub fn set_current(&self, cert: ParsedCertificate) {
        *lock(&self.last_cert) = Some(cert);
    }

    /// Returns the most recently inspected certificate, if any.
    #[must_use]
    pub fn current(&self) -> Option<ParsedCertificate> {
        lock(&self.last_cert).clone()
    }
}

/// Built-in plugin exposing Pack-36 #31 Local X.509 PEM/DER Certificate Inspector.
pub struct CertInspectorPlugin {
    enabled: bool,
    state: Arc<CertInspectorState>,
}

impl CertInspectorPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub fn new(enabled: bool, state: Arc<CertInspectorState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for CertInspectorPlugin {
    fn id(&self) -> u16 {
        PluginId::CERT_INSPECTOR
    }

    fn name(&self) -> &'static str {
        "cert_inspector"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::CertInspector
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::CertInspector
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == PROMPT_ID || stable_id == PRIVKEY_ID {
            return;
        }
        let has_file = self
            .state
            .current()
            .is_some_and(|c| c.source_path.is_some());
        let list: &[RowAction] = if has_file {
            &CERT_FILE_ACTIONS
        } else {
            &CERT_INLINE_ACTIONS
        };
        for action in list {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(CertInspectorView {
            state: Arc::clone(&self.state),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "cert_inspector",
            });
        }
        if stable_id == PRIVKEY_ID {
            return Ok(Action::ShowMessage(PRIVATE_KEY_WARNING.to_owned()));
        }
        if stable_id == PROMPT_ID {
            return Ok(Action::ShowMessage(
                "Paste a PEM certificate or type a .pem/.crt/.cer/.der file path".to_owned(),
            ));
        }
        let Some(cert) = self.state.current() else {
            return Err(Error::NotFound {
                what: "cert_inspector",
            });
        };

        if stable_id == FINGERPRINT_ID && pick == Pick::Primary {
            return Ok(Action::CopyText(cert.sha256_fingerprint));
        }

        match pick {
            Pick::Primary => Ok(Action::CopyText(format_cert_summary(
                &cert,
                now_unix_secs(),
            ))),
            Pick::Alternate => Ok(Action::CopyText(cert.sha256_fingerprint)),
            Pick::Action3 => {
                let Some(path) = cert.source_path else {
                    return Err(Error::NotFound { what: "cert_file" });
                };
                Ok(Action::RevealFile(path.display().to_string()))
            }
            Pick::Action4 => {
                let Some(path) = cert.source_path else {
                    return Err(Error::NotFound { what: "cert_file" });
                };
                Ok(Action::CopyText(path.display().to_string()))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

#[derive(Clone)]
struct PreparedCertRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct CertInspectorView {
    state: Arc<CertInspectorState>,
    cached: Mutex<Option<(String, Vec<PreparedCertRow>)>>,
}

impl CertInspectorView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedCertRow> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return rows.clone();
            }
        }
        let rows = self.build_rows(raw.trim());
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        rows
    }

    fn build_rows(&self, trimmed: &str) -> Vec<PreparedCertRow> {
        if trimmed.is_empty() {
            if let Some(existing) = self.state.current() {
                return rows_for_cert(&existing);
            }
            return vec![PreparedCertRow {
                stable_id: PROMPT_ID.to_owned(),
                title: "Paste PEM certificate or type a .pem / .crt / .cer / .der path".to_owned(),
                subtitle:
                    "Inspects Subject, Issuer, Validity, SAN DNS, Serial, and SHA-256 offline"
                        .to_owned(),
                accessory: "X.509".to_owned(),
            }];
        }

        let candidate = Path::new(trimmed.trim_matches('"'));
        let parsed = if candidate.is_file() {
            inspect_cert_file(candidate)
        } else if trimmed.contains("BEGIN CERTIFICATE") || contains_private_key(trimmed) {
            inspect_cert_bytes(trimmed.as_bytes())
        } else if let Some(existing) = self.state.current() {
            Ok(existing)
        } else {
            Err("Certificate file not found or invalid PEM block".to_owned())
        };

        match parsed {
            Ok(cert) => {
                self.state.set_current(cert.clone());
                rows_for_cert(&cert)
            }
            Err(err) if err == PRIVATE_KEY_WARNING => vec![PreparedCertRow {
                stable_id: PRIVKEY_ID.to_owned(),
                title: PRIVATE_KEY_WARNING.to_owned(),
                subtitle: "Private key material is never copied or logged by Flash".to_owned(),
                accessory: "Shield".to_owned(),
            }],
            Err(err) => vec![PreparedCertRow {
                stable_id: PROMPT_ID.to_owned(),
                title: "Cannot parse X.509 certificate".to_owned(),
                subtitle: err,
                accessory: "Error".to_owned(),
            }],
        }
    }
}

impl PluginView for CertInspectorView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::CERT_INSPECTOR,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: if q.folded.text().is_empty() {
                    Tier::Exact
                } else {
                    Tier::Substring
                },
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
        let rows = self.rows_for_query(input.raw);
        let item = rows.get(hit.slot as usize)?;
        scratch.title.clone_from(&item.title);
        scratch.subtitle.clone_from(&item.subtitle);
        scratch.accessory.clone_from(&item.accessory);
        "security.cert_inspector".clone_into(&mut scratch.icon_key);
        scratch.stable_id.clone_from(&item.stable_id);

        Some(Row {
            kind: RecordKind::Command,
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

fn rows_for_cert(cert: &ParsedCertificate) -> Vec<PreparedCertRow> {
    let now = now_unix_secs();
    let validity = cert.validity_status(now).badge();
    let mut rows = Vec::with_capacity(6);

    if cert.private_key_redacted {
        rows.push(PreparedCertRow {
            stable_id: PRIVKEY_ID.to_owned(),
            title: PRIVATE_KEY_WARNING.to_owned(),
            subtitle: "Private key block detected in input and stripped from output".to_owned(),
            accessory: "Shield".to_owned(),
        });
    }

    rows.push(PreparedCertRow {
        stable_id: SUMMARY_ID.to_owned(),
        title: format!("Subject: {}", cert.subject),
        subtitle: format!("Issuer: {} · {}", cert.issuer, validity),
        accessory: validity.clone(),
    });
    rows.push(PreparedCertRow {
        stable_id: FINGERPRINT_ID.to_owned(),
        title: format!("SHA-256: {}", cert.sha256_fingerprint),
        subtitle: "Press Enter to copy SHA-256 fingerprint".to_owned(),
        accessory: "SHA-256".to_owned(),
    });
    rows.push(PreparedCertRow {
        stable_id: format!("{DETAIL_PREFIX}validity"),
        title: format!("Valid: {} -> {}", cert.not_before_text, cert.not_after_text),
        subtitle: format!("Serial: {}", cert.serial_hex),
        accessory: validity,
    });
    if !cert.san_dns.is_empty() {
        rows.push(PreparedCertRow {
            stable_id: format!("{DETAIL_PREFIX}san"),
            title: format!(
                "SAN DNS ({}): {}",
                cert.san_dns.len(),
                cert.san_dns.join(", ")
            ),
            subtitle: "Subject Alternative Name extension (subjectAltName)".to_owned(),
            accessory: "SAN".to_owned(),
        });
    }
    rows
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}
