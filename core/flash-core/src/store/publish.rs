//! Plugin publishing draft preparation, source bundle encoding, submission upload, and status mapping.

use std::fs;
use std::path::{Path, PathBuf};

use flash_http::{FirstPartyClient, FirstPartyConfig, HttpTimeouts, ProxyChoice};
use flash_plugin_check::{Severity, Tier, check};
use flash_types::bundle::{BundleKind, SOURCE_BUNDLE_CONTENT_TYPE, encode};
use flash_types::store::{SubmissionAccepted, SubmissionStatus};
use flash_types::{ErrorBody, ErrorCode};

use crate::abi::StoreLineKind;
use crate::cloud::origin::CloudOrigins;
use crate::error::Error;
use crate::lists_plugin::StoreDetailLine;
use crate::store::fetch::{STORE_CONNECT_TIMEOUT, STORE_DOWNLOAD_TIMEOUT};
use crate::store::source::format_bytes;
use crate::store::state::PersistedSubmission;

/// Maximum JSON response size from store submission endpoints (64 KiB).
const SUBMISSION_REPLY_BYTES: usize = 64 * 1024;

/// A prepared publish draft held in memory for one core.
#[derive(Debug, Clone)]
pub struct PublishDraft {
    /// Plugin identifier (`author/name`).
    pub id: String,
    /// Manifest version string.
    pub version: String,
    /// Number of files packed into `bundle_bytes`.
    pub file_count: usize,
    /// Combined file bytes before bundle headers.
    pub content_bytes: usize,
    /// Encoded deterministic `flash-bundle 1` source bundle bytes.
    pub bundle_bytes: Vec<u8>,
    /// Formatted findings (errors first, then warnings).
    pub findings: Vec<DraftFinding>,
    /// True when at least one finding is an error (blocks publishing).
    pub has_errors: bool,
}

/// One formatted finding in a publish draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftFinding {
    pub is_error: bool,
    pub text: String,
}

impl PublishDraft {
    /// Subtitle shown on the "Publish <id> <version>" row.
    #[must_use]
    pub fn summary_subtitle(&self) -> String {
        format!(
            "{} files, {}",
            self.file_count,
            format_bytes(self.content_bytes)
        )
    }
}

/// Walks `folder`, runs plugin checks, encodes a deterministic source bundle, and returns a draft.
pub fn prepare_publish_draft(folder: &Path) -> Result<PublishDraft, Error> {
    if !folder.is_absolute() {
        return Err(Error::InvalidArgument { what: "folder" });
    }
    if !folder.join("plugin.json").is_file() {
        return Err(Error::NotFound {
            what: "plugin.json",
        });
    }
    let outcome = check(folder, Tier::Box).map_err(|source| Error::Io {
        context: "checking plugin folder",
        source,
    })?;
    let mut findings: Vec<DraftFinding> = outcome
        .findings
        .iter()
        .map(|f| {
            let sev = match f.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
            };
            let loc = if f.line > 0 {
                format!("{}:{}:{}", f.path, f.line, f.col.max(1))
            } else {
                f.path.clone()
            };
            DraftFinding {
                is_error: f.severity == Severity::Error,
                text: format!("{loc}: {sev} {}: {}", f.rule, f.message),
            }
        })
        .collect();
    findings.sort_by_key(|f| (!f.is_error, f.text.clone()));
    let has_errors = findings.iter().any(|f| f.is_error);

    let (id, version) = outcome.manifest.as_ref().map_or_else(
        || (outcome.id.clone(), String::from("0.0.0")),
        |m| (m.id.clone(), m.version.clone()),
    );

    let listed = outcome.listing.unwrap_or_default();
    let mut loaded: Vec<(String, Vec<u8>)> = Vec::with_capacity(listed.len());
    let mut content_bytes = 0usize;
    for item in &listed {
        let abs: PathBuf = folder.join(&item.relative);
        let bytes = fs::read(&abs).map_err(|source| Error::Io {
            context: "reading plugin source file",
            source,
        })?;
        content_bytes = content_bytes.saturating_add(bytes.len());
        loaded.push((item.relative.clone(), bytes));
    }

    let refs: Vec<(&str, &[u8])> = loaded
        .iter()
        .map(|(rel, data)| (rel.as_str(), data.as_slice()))
        .collect();
    let bundle_bytes = if has_errors {
        Vec::new()
    } else {
        encode(BundleKind::Source, &refs).map_err(|_| Error::InvalidArgument {
            what: "source bundle",
        })?
    };
    Ok(PublishDraft {
        id,
        version,
        file_count: loaded.len(),
        content_bytes,
        bundle_bytes,
        findings,
        has_errors,
    })
}

/// Uploads `draft.bundle_bytes` to `POST /v1/store/submissions` using `bearer_token`.
pub fn upload_submission(
    origins: &CloudOrigins,
    proxy: ProxyChoice,
    user_agent: &str,
    bearer_token: &str,
    draft: &PublishDraft,
) -> Result<SubmissionAccepted, String> {
    let client = build_api_client(origins, proxy, user_agent)?;
    let url = format!("{}/v1/store/submissions", origins.api.canonical());
    let resp = client
        .post_bytes(
            &url,
            SOURCE_BUNDLE_CONTENT_TYPE,
            &draft.bundle_bytes,
            Some(bearer_token),
            SUBMISSION_REPLY_BYTES,
        )
        .map_err(|_| "Couldn't reach the store. Check your connection.".to_owned())?;
    if resp.status == 202 || resp.status == 200 {
        serde_json::from_slice::<SubmissionAccepted>(&resp.body)
            .map_err(|_| "The store returned an unreadable response.".to_owned())
    } else {
        Err(map_submission_error(
            resp.status,
            &resp.body,
            &draft.id,
            &draft.version,
        ))
    }
}

/// Reads `GET /v1/store/submissions/{id}` using `bearer_token`.
pub fn fetch_submission_status(
    origins: &CloudOrigins,
    proxy: ProxyChoice,
    user_agent: &str,
    bearer_token: &str,
    submission_id: i64,
) -> Result<SubmissionStatus, String> {
    let client = build_api_client(origins, proxy, user_agent)?;
    let url = format!(
        "{}/v1/store/submissions/{submission_id}",
        origins.api.canonical()
    );
    let resp = client
        .get(&url, Some(bearer_token), SUBMISSION_REPLY_BYTES)
        .map_err(|_| "Couldn't reach the store.".to_owned())?;
    if resp.status == 200 {
        serde_json::from_slice::<SubmissionStatus>(&resp.body)
            .map_err(|_| "The store returned an unreadable status.".to_owned())
    } else {
        Err(format!("Couldn't refresh submission ({}).", resp.status))
    }
}

/// Maps a store submission refusal status and problem-details body to user-facing words.
#[must_use]
pub fn map_submission_error(status: u16, body: &[u8], plugin_id: &str, version: &str) -> String {
    if status == 429 {
        return "Too many submissions. Try again later.".to_owned();
    }
    let parsed = serde_json::from_slice::<ErrorBody>(body).ok();
    let Some(err_body) = parsed else {
        return format!("The store refused this submission ({status}).");
    };
    match err_body.code.as_str() {
        c if c == ErrorCode::TwoFactorRequired.as_str() => {
            "Turn on two-factor sign-in on your account to publish.".to_owned()
        }
        c if c == ErrorCode::ScopeRequired.as_str() => {
            "Approve publishing on the website again.".to_owned()
        }
        c if c == ErrorCode::PublishingPaused.as_str() => {
            "Publishing is paused on this account for a few days after a recovery.".to_owned()
        }
        c if c == ErrorCode::VersionExists.as_str()
            || c == ErrorCode::VersionNotGreater.as_str() =>
        {
            format!("Version {version} can't be used. Raise the version in plugin.json.")
        }
        c if c == ErrorCode::HandleMismatch.as_str()
            || c == ErrorCode::HandleUnavailable.as_str() =>
        {
            format!("The id {plugin_id} doesn't belong to your account.")
        }
        c if c == ErrorCode::SubmissionInProgress.as_str() => {
            "A submission of this plugin is still being checked.".to_owned()
        }
        c if c == ErrorCode::BundleInvalid.as_str() || c == ErrorCode::ManifestInvalid.as_str() => {
            let field = err_body.field.as_deref().unwrap_or("manifest");
            format!("The store couldn't read this plugin ({field}).")
        }
        other => format!("The store refused this submission ({other})."),
    }
}

/// Builds detail lines for a refused submission's findings.
#[must_use]
pub fn submission_detail_lines(sub: &PersistedSubmission) -> Vec<StoreDetailLine> {
    let mut lines = vec![
        StoreDetailLine {
            kind: StoreLineKind::Title,
            flags: 0,
            text: format!("{} {}", sub.plugin_id, sub.version),
        },
        StoreDetailLine {
            kind: StoreLineKind::Byline,
            flags: 0,
            text: submission_state_label(&sub.state).to_owned(),
        },
    ];
    if !sub.findings.is_empty() {
        lines.push(StoreDetailLine {
            kind: StoreLineKind::Heading,
            flags: 0,
            text: "Findings".to_owned(),
        });
        for finding in &sub.findings {
            lines.push(StoreDetailLine {
                kind: StoreLineKind::Item,
                flags: 0,
                text: finding.clone(),
            });
        }
    }
    lines
}

/// Human-readable accessory label for a submission state wire word.
#[must_use]
pub fn submission_state_label(state: &str) -> &'static str {
    match state {
        "queued" => "Queued",
        "claimed" => "Checking",
        "approved" => "Published",
        "rejected" => "Refused",
        "failed" => "Failed",
        "superseded" => "Superseded",
        _ => "Pending",
    }
}

fn build_api_client(
    origins: &CloudOrigins,
    proxy: ProxyChoice,
    user_agent: &str,
) -> Result<FirstPartyClient, String> {
    FirstPartyClient::new(FirstPartyConfig {
        hosts: vec![origins.api.host.clone()],
        allowed_port: Some(origins.api.port),
        allow_loopback_http: origins.is_development,
        proxy,
        user_agent: user_agent.to_owned(),
        timeouts: HttpTimeouts {
            connect: STORE_CONNECT_TIMEOUT,
            total: STORE_DOWNLOAD_TIMEOUT,
        },
    })
    .map_err(|_| "Couldn't initialize store client.".to_owned())
}
