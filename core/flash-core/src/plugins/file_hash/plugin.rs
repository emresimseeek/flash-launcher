//! Launcher plugin for File Integrity & Hash Verifier (`Scope::FileHash`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::compute::{FileDigests, FileHashState, HASH_TOO_LARGE, VerifyStatus, verify_against};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::plugins::disk_cache::format_bytes;
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const COPY_PREFIX: &str = "copy:";
const HINT_ID: &str = "hash:hint";

const COPY_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Hash", "Copy"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Prefixed Hash",
        "Copy Prefixed",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Reveal File", "Reveal"),
];

/// Built-in plugin computing streaming SHA-256 and BLAKE3 hashes and live hash verification.
pub struct FileHashPlugin {
    enabled: bool,
    state: Arc<FileHashState>,
}

impl std::fmt::Debug for FileHashPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileHashPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl FileHashPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub(crate) fn new(enabled: bool, state: Arc<FileHashState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for FileHashPlugin {
    fn id(&self) -> u16 {
        PluginId::FILE_HASH
    }

    fn name(&self) -> &'static str {
        "file_hash"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::FileHash
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::FileHash
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id.starts_with(COPY_PREFIX) {
            for action in &COPY_ACTIONS {
                out.push(action.clone());
            }
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(FileHashView {
            state: Arc::clone(&self.state),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound { what: "file_hash" });
        }
        if stable_id == HINT_ID {
            return Ok(Action::ShowMessage(
                "Type a file path and optional expected SHA-256 or BLAKE3 hash".to_owned(),
            ));
        }
        let Some(rest) = stable_id.strip_prefix(COPY_PREFIX) else {
            return Err(Error::NotFound { what: "file_hash" });
        };
        let mut parts = rest.splitn(3, '\n');
        let algo = parts
            .next()
            .ok_or(Error::InvalidArgument { what: "file_hash" })?;
        let digest = parts
            .next()
            .ok_or(Error::InvalidArgument { what: "file_hash" })?;
        let path = parts.next().unwrap_or("");
        match pick {
            Pick::Primary => Ok(Action::CopyText(digest.to_owned())),
            Pick::Alternate => Ok(Action::CopyText(format!("{algo}:{digest}"))),
            Pick::Action3 => {
                if path.is_empty() {
                    return Err(Error::InvalidArgument { what: "path" });
                }
                Ok(Action::RevealFile(path.to_owned()))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

fn looks_like_hex_hash(token: &str) -> bool {
    let stripped = token
        .trim()
        .strip_prefix("sha256:")
        .or_else(|| token.trim().strip_prefix("SHA256:"))
        .or_else(|| token.trim().strip_prefix("blake3:"))
        .or_else(|| token.trim().strip_prefix("BLAKE3:"))
        .unwrap_or(token.trim());
    stripped.len() >= 16 && stripped.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parses query into `(optional_path, optional_expected_hash)`.
fn parse_hash_query(state: &FileHashState, raw: &str) -> (Option<PathBuf>, Option<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (state.active_path(), None);
    }
    if let Some(after_quote) = trimmed.strip_prefix('"')
        && let Some((quoted_path, rest)) = after_quote.split_once('"')
    {
        let p = state.expand_path(quoted_path);
        let expected = rest.trim();
        let expected_opt = (!expected.is_empty()).then(|| expected.to_owned());
        return (Some(p), expected_opt);
    }
    // Check if the query itself is an expected hash against the active file.
    if looks_like_hex_hash(trimmed)
        && let Some(active) = state.active_path()
    {
        return (Some(active), Some(trimmed.to_owned()));
    }
    // Check `<path> <expected_hash>` where the trailing whitespace-delimited token looks like hex.
    if let Some((left, right)) = trimmed.rsplit_once(char::is_whitespace)
        && looks_like_hex_hash(right)
    {
        let p = state.expand_path(left);
        return (Some(p), Some(right.trim().to_owned()));
    }
    (Some(state.expand_path(trimmed)), None)
}

#[derive(Clone)]
struct PreparedHashRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
    tier: Tier,
    score: u16,
}

struct FileHashView {
    state: Arc<FileHashState>,
    cached: Mutex<Option<(String, Vec<PreparedHashRow>)>>,
}

impl FileHashView {
    /// The rows for `raw`, or `None` when `is_cancelled` stopped the hash.
    fn evaluate(&self, raw: &str, is_cancelled: &dyn Fn() -> bool) -> Option<Vec<PreparedHashRow>> {
        let (path_opt, expected_opt) = parse_hash_query(&self.state, raw);
        let Some(path) = path_opt else {
            return Some(vec![status_row(
                "Verify File Hash (SHA-256 & BLAKE3)",
                "Type a file path, optionally followed by an expected hex digest".to_owned(),
                "Ready",
            )]);
        };
        let subtitle = || path.to_string_lossy().into_owned();
        match self.state.digests_for(&path, is_cancelled) {
            Ok(Some(digests)) => Some(build_digest_rows(&digests, expected_opt.as_deref())),
            Ok(None) => None,
            Err(Error::InvalidArgument {
                what: HASH_TOO_LARGE,
            }) => Some(vec![status_row(
                "File too large to hash",
                subtitle(),
                "Too Large",
            )]),
            Err(_) => Some(vec![status_row("File not readable", subtitle(), "Missing")]),
        }
    }

    /// The rows `search` prepared for `raw`; a row never starts a hash of its own.
    fn cached_row(&self, raw: &str, slot: u32) -> Option<PreparedHashRow> {
        let guard = lock(&self.cached);
        let (cached_raw, rows) = guard.as_ref()?;
        if cached_raw != raw {
            return None;
        }
        rows.get(slot as usize).cloned()
    }
}

fn status_row(title: &str, subtitle: String, accessory: &str) -> PreparedHashRow {
    PreparedHashRow {
        stable_id: HINT_ID.to_owned(),
        title: title.to_owned(),
        subtitle,
        accessory: accessory.to_owned(),
        tier: Tier::Exact,
        score: u16::MAX,
    }
}

fn build_digest_rows(digests: &FileDigests, expected: Option<&str>) -> Vec<PreparedHashRow> {
    let mut rows = Vec::with_capacity(3);
    let path_str = digests.path.to_string_lossy().into_owned();
    let file_name = digests
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&path_str);
    let size_label = format_bytes(digests.bytes);

    if let Some(exp) = expected {
        let (title, accessory, copy_algo, copy_hex) = match verify_against(digests, exp) {
            VerifyStatus::MatchSha256 => (
                format!("MATCH (SHA-256) · {file_name}"),
                "MATCH".to_owned(),
                "sha256",
                digests.sha256_hex.as_str(),
            ),
            VerifyStatus::MatchBlake3 => (
                format!("MATCH (BLAKE3) · {file_name}"),
                "MATCH".to_owned(),
                "blake3",
                digests.blake3_hex.as_str(),
            ),
            VerifyStatus::Mismatch => (
                format!("MISMATCH · {file_name}"),
                "MISMATCH".to_owned(),
                "sha256",
                digests.sha256_hex.as_str(),
            ),
        };
        rows.push(PreparedHashRow {
            stable_id: format!("{COPY_PREFIX}{copy_algo}\n{copy_hex}\n{path_str}"),
            title,
            subtitle: format!("Expected: {}", exp.trim()),
            accessory,
            tier: Tier::Exact,
            score: u16::MAX,
        });
    }

    rows.push(PreparedHashRow {
        stable_id: format!("{COPY_PREFIX}sha256\n{}\n{path_str}", digests.sha256_hex),
        title: format!("SHA-256 · {file_name}"),
        subtitle: digests.sha256_hex.clone(),
        accessory: size_label.clone(),
        tier: Tier::Exact,
        score: u16::MAX - 1,
    });
    rows.push(PreparedHashRow {
        stable_id: format!("{COPY_PREFIX}blake3\n{}\n{path_str}", digests.blake3_hex),
        title: format!("BLAKE3 · {file_name}"),
        subtitle: digests.blake3_hex.clone(),
        accessory: size_label,
        tier: Tier::Prefix,
        score: u16::MAX - 2,
    });
    rows
}

impl PluginView for FileHashView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let mut guard = lock(&self.cached);
        let rows = match guard.as_ref() {
            Some((cached_raw, rows)) if cached_raw == q.raw => rows,
            _ => {
                // Hashing runs on the search thread. Only a newer query or closing stops it: the
                // per-plugin time budget would cut every hash of a large file short.
                let Some(evaluated) = self.evaluate(q.raw, &|| out.superseded()) else {
                    return;
                };
                &guard.insert((q.raw.to_owned(), evaluated)).1
            }
        };
        for (idx, row) in rows.iter().enumerate() {
            out.push(Hit {
                plugin: PluginId::FILE_HASH,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: row.tier,
                score: row.score,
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
        let item = self.cached_row(input.raw, hit.slot)?;

        scratch.title = item.title;
        scratch.subtitle = item.subtitle;
        scratch.accessory = item.accessory;
        "files.hash".clone_into(&mut scratch.icon_key);
        scratch.stable_id = item.stable_id;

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
