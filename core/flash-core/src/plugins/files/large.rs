//! Large & Old File Hunter plugin (`Scope::LargeFiles`, `PluginId::LARGE_FILES`).
//!
//! Strictly reads the in-RAM `flash-index` (sizes + mtimes) with zero disk probes. Supports:
//! - empty query: top 200 largest non-system files descending
//! - `old` / `oldest`: oldest files >= 10 MB sorted by oldest modification time first
//! - `>100mb` / `>1gb` (b/kb/mb/gb/tb/kib/mib/gib): minimum byte size filter
//! - inline fuzzy filename filter combined with any size/age filters

use std::cmp::Ordering;
use std::path::PathBuf;
use std::sync::Arc;

use flash_index::view::is_dir;
use flash_index::{DIR, PACKAGE, SYMLINK};
use flash_search::{
    Candidate, DefaultMatcher, FoldedQuery, Hit, Matcher, NO_KEY, Pass, Query, Sink, Tier,
    tier_and_exactness, word_starts_of,
};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, RowPlace, Shortcut};

use super::recent::{STATE_IN, build_non_system_mask};
use super::{FilesPlugin, FilesView};

const MAX_RESULTS: usize = 200;
const OLD_MIN_BYTES: u64 = 10_000_000;
const NS_PER_MS: i64 = 1_000_000;
const MS_PER_DAY: i64 = 86_400_000;

/// In-RAM largest and oldest file finder backed by [`FilesPlugin`] + companion `files.size`.
pub struct LargeFilesPlugin {
    enabled: bool,
    files: Arc<FilesPlugin>,
    clock: Arc<CoreClock>,
}

impl std::fmt::Debug for LargeFilesPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LargeFilesPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl LargeFilesPlugin {
    /// Creates the Large & Old File Hunter plugin.
    pub fn new(enabled: bool, files: Arc<FilesPlugin>, clock: Arc<CoreClock>) -> Self {
        Self {
            enabled,
            files,
            clock,
        }
    }
}

impl Plugin for LargeFilesPlugin {
    fn id(&self) -> u16 {
        PluginId::LARGE_FILES
    }

    fn name(&self) -> &'static str {
        "large_files"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::LargeFiles
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::LargeFiles
    }

    fn view(&self) -> Arc<dyn PluginView> {
        let shared = self.files.shared();
        Arc::new(LargeFilesView {
            files_view: shared.view.load_full(),
            home: shared.home.clone(),
            now_ms: self.clock.now_ms(),
        })
    }

    fn learns(&self) -> bool {
        false
    }

    fn row_actions(&self, stable_id: &str, place: RowPlace, out: &mut ActionsOut) {
        self.files.row_actions(stable_id, place, out);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        self.files.shortcuts(out);
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "large_files",
            });
        }
        self.files.activate(stable_id, arg, pick)
    }
}

struct LargeQuery {
    oldest_mode: bool,
    min_bytes: Option<u64>,
    name_filter: String,
}

fn parse_large_query(raw: &str) -> LargeQuery {
    let mut oldest_mode = false;
    let mut min_bytes: Option<u64> = None;
    let mut name_tokens = Vec::new();
    for tok in raw.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        if lower == "old" || lower == "oldest" {
            oldest_mode = true;
            continue;
        }
        if let Some(rest) = lower.strip_prefix('>')
            && let Some(parsed) = parse_size_threshold(rest)
        {
            min_bytes = Some(min_bytes.map_or(parsed, |cur| cur.max(parsed)));
            continue;
        }
        name_tokens.push(tok);
    }
    LargeQuery {
        oldest_mode,
        min_bytes,
        name_filter: name_tokens.join(" "),
    }
}

fn parse_size_threshold(raw: &str) -> Option<u64> {
    let split = raw
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(raw.len());
    let num_str = &raw[..split];
    let unit = raw[split..].trim();
    if num_str.is_empty() || num_str == "." {
        return None;
    }
    let mult: u128 = match unit {
        "" | "b" => 1,
        "k" | "kb" => 1_000,
        "kib" => 1_024,
        "m" | "mb" => 1_000_000,
        "mib" => 1_048_576,
        "g" | "gb" => 1_000_000_000,
        "gib" => 1_073_741_824,
        "t" | "tb" => 1_000_000_000_000,
        "tib" => 1_099_511_627_776,
        _ => return None,
    };
    let (whole_str, frac_str) = match num_str.split_once('.') {
        Some((w, f)) => {
            if f.contains('.') {
                return None;
            }
            (w, f)
        }
        None => (num_str, ""),
    };
    let whole: u128 = if whole_str.is_empty() {
        0
    } else {
        whole_str.parse().ok()?
    };
    let mut bytes = whole.checked_mul(mult)?;
    if !frac_str.is_empty() {
        let mut frac_acc = 0_u128;
        let mut scale = 1_u128;
        for b in frac_str.bytes().take(9) {
            if !b.is_ascii_digit() {
                return None;
            }
            frac_acc = frac_acc * 10 + u128::from(b - b'0');
            scale *= 10;
        }
        if frac_str.len() > 9 && !frac_str[9..].bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        bytes = bytes.checked_add(frac_acc.checked_mul(mult)? / scale)?;
    }
    u64::try_from(bytes).ok()
}

/// Human-readable SI byte size matching Finder (`"1.42 GB"`, `"245 MB"`, `"812 KB"`, `"512 B"`).
#[must_use]
pub(crate) fn format_file_size(bytes: u64) -> String {
    const KB: u64 = 1_000;
    const MB: u64 = 1_000 * KB;
    const GB: u64 = 1_000 * MB;
    const TB: u64 = 1_000 * GB;

    if bytes >= TB {
        format_unit(bytes, TB, "TB")
    } else if bytes >= GB {
        format_unit(bytes, GB, "GB")
    } else if bytes >= MB {
        format_unit(bytes, MB, "MB")
    } else if bytes >= KB {
        let k = (bytes + KB / 2) / KB;
        format!("{k} KB")
    } else {
        format!("{bytes} B")
    }
}

fn format_unit(bytes: u64, unit: u64, suffix: &str) -> String {
    let hundredths =
        (u128::from(bytes).saturating_mul(100) + u128::from(unit) / 2) / u128::from(unit);
    if hundredths < 1_000 {
        let whole = hundredths / 100;
        let frac = hundredths % 100;
        if frac == 0 {
            format!("{whole} {suffix}")
        } else {
            format!("{whole}.{frac:02} {suffix}")
        }
    } else if hundredths < 10_000 {
        let tenths = (hundredths + 5) / 10;
        let whole = tenths / 10;
        let frac = tenths % 10;
        if frac == 0 {
            format!("{whole} {suffix}")
        } else {
            format!("{whole}.{frac} {suffix}")
        }
    } else {
        let whole = (u128::from(bytes) + u128::from(unit) / 2) / u128::from(unit);
        format!("{whole} {suffix}")
    }
}

fn format_age_days(now_ms: i64, mtime_ns: i64) -> String {
    if mtime_ns <= 0 {
        return "Unknown age".to_owned();
    }
    let modified_ms = mtime_ns / NS_PER_MS;
    let delta_days = now_ms.saturating_sub(modified_ms).max(0) / MS_PER_DAY;
    match delta_days {
        0 => "Today".to_owned(),
        1 => "1 day ago".to_owned(),
        d => format!("{d} days ago"),
    }
}

struct LargeFilesView {
    files_view: Arc<FilesView>,
    home: Option<PathBuf>,
    now_ms: i64,
}

#[derive(Clone, Copy)]
struct LargeCandidate {
    id: u32,
    size: u64,
    mtime: i64,
    tier: Tier,
    match_score: u16,
    has_match: bool,
}

impl LargeFilesView {
    fn candidates(&self, raw: &str, out_sink: &Sink<'_>) -> Vec<LargeCandidate> {
        let index = &self.files_view.index;
        if index.is_empty() {
            return Vec::new();
        }
        let parsed = parse_large_query(raw);
        let floor = parsed
            .min_bytes
            .unwrap_or(if parsed.oldest_mode { OLD_MIN_BYTES } else { 1 })
            .max(1);
        let mask = build_non_system_mask(index, self.files_view.app_dirs, self.home.as_deref());

        let mut folded = FoldedQuery::new();
        let mut matcher = DefaultMatcher::new();
        let has_name_filter = !parsed.name_filter.is_empty();
        if has_name_filter {
            folded.set(&parsed.name_filter);
            matcher.prepare(&folded);
        }

        let mut candidates_buf: Vec<Candidate> = Vec::with_capacity(1);
        let mut out = Vec::new();
        for id in index.roots()..index.len() {
            if id.trailing_zeros() >= 11 && out_sink.cancelled() {
                return Vec::new();
            }
            if mask.get(id as usize).copied() != Some(STATE_IN) {
                continue;
            }
            if self.files_view.hidden_roots != 0
                && self
                    .files_view
                    .hidden
                    .as_ref()
                    .is_some_and(|h| h.contains(id))
            {
                continue;
            }
            if !index.is_alive(id) {
                continue;
            }
            let flags = index.flags(id);
            if flags & (DIR | PACKAGE | SYMLINK) != 0 || is_dir(flags) {
                continue;
            }
            let size = index.size(id);
            if size < floor {
                continue;
            }
            let mtime = index.mtime(id);
            if parsed.oldest_mode && mtime <= 0 {
                continue;
            }
            let (tier, match_score, has_match) = if has_name_filter {
                let target = index.folded(id).unwrap_or_else(|| index.name(id));
                candidates_buf.clear();
                matcher.match_batch(&[target], 0, Pass::Exact, &mut candidates_buf);
                let Some(cand) = candidates_buf.first() else {
                    continue;
                };
                let (t, _) = tier_and_exactness(&folded, target, word_starts_of(target));
                (t, cand.score, true)
            } else {
                (Tier::Exact, 0, false)
            };
            out.push(LargeCandidate {
                id,
                size,
                mtime,
                tier,
                match_score,
                has_match,
            });
        }

        let cmp = |a: &LargeCandidate, b: &LargeCandidate| -> Ordering {
            if has_name_filter {
                let c = b
                    .tier
                    .cmp(&a.tier)
                    .then_with(|| b.match_score.cmp(&a.match_score));
                if c != Ordering::Equal {
                    return c;
                }
            }
            if parsed.oldest_mode {
                a.mtime
                    .cmp(&b.mtime)
                    .then_with(|| b.size.cmp(&a.size))
                    .then_with(|| a.id.cmp(&b.id))
            } else {
                b.size
                    .cmp(&a.size)
                    .then_with(|| a.mtime.cmp(&b.mtime))
                    .then_with(|| a.id.cmp(&b.id))
            }
        };

        if out.len() > MAX_RESULTS {
            out.select_nth_unstable_by(MAX_RESULTS, cmp);
            out.truncate(MAX_RESULTS);
        }
        out.sort_unstable_by(cmp);
        out
    }
}

impl PluginView for LargeFilesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let list = self.candidates(q.raw, out);
        for (idx, item) in list.into_iter().enumerate() {
            let name = self.files_view.index.name(item.id);
            let idx_u16 = u16::try_from(idx).unwrap_or(u16::MAX);
            out.push(Hit {
                plugin: PluginId::LARGE_FILES,
                slot: item.id,
                key_index: NO_KEY,
                key: "",
                tier: if item.has_match {
                    item.tier
                } else {
                    Tier::Exact
                },
                score: u16::MAX.saturating_sub(idx_u16),
                title_len: u16::try_from(name.len()).unwrap_or(u16::MAX),
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let index = &self.files_view.index;
        let id = hit.slot;
        if !index.path_into(id, &mut scratch.stable_id) {
            return None;
        }
        scratch.icon_key.clone_from(&scratch.stable_id);
        let parent_name = index.name(index.parent(id));
        let folder_label = if parent_name.contains(['/', '\\']) {
            std::path::Path::new(parent_name)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(parent_name)
        } else {
            parent_name
        };
        let age = format_age_days(self.now_ms, index.mtime(id));
        scratch.subtitle = format!("{folder_label} \u{00b7} {age}");
        scratch.accessory = format_file_size(index.size(id));
        Some(Row {
            kind: RecordKind::File,
            title: index.name(id),
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        let id = self.files_view.index.resolve(stable_id)?;
        let flags = self.files_view.index.flags(id);
        (self.files_view.index.is_alive(id)
            && flags & (DIR | PACKAGE | SYMLINK) == 0
            && !is_dir(flags))
        .then_some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_formatting_and_threshold_parsing() {
        assert_eq!(format_file_size(1_420_000_000), "1.42 GB");
        assert_eq!(format_file_size(250_000_000), "250 MB");
        assert_eq!(format_file_size(512), "512 B");

        let q = parse_large_query("old >100mb video");
        assert!(q.oldest_mode);
        assert_eq!(q.min_bytes, Some(100_000_000));
        assert_eq!(q.name_filter, "video");

        let q2 = parse_large_query(">1gb");
        assert!(!q2.oldest_mode);
        assert_eq!(q2.min_bytes, Some(1_000_000_000));
        assert_eq!(q2.name_filter, "");
    }

    #[test]
    fn gt_zero_excludes_zero_byte_files_and_age_saturates() {
        let out = flash_testkit::held("flash-large-test", "gt-zero");
        let mut b = flash_index::Builder::new(&["/tmp/large".to_owned()]);
        let _z = b.add_with_meta(0, "zero.bin", 0, 0, 0).unwrap();
        let _one = b.add_with_meta(0, "one.bin", 0, 0, 1).unwrap();
        b.finish(1, 0, 1).write_atomic(&out).unwrap();
        let base = Arc::new(flash_index::Base::open(&flash_index::base_path(&out)).unwrap());
        let len = base.len();
        let index = flash_index::IndexView::new(base, Arc::new(flash_index::Overlay::new(len)));
        let files = Arc::new(FilesPlugin::new(None, None));
        let files_view = Arc::new(FilesView {
            index,
            search: Arc::clone(&files.shared().search),
            hidden: None,
            hidden_roots: 0,
            app_dirs: [flash_index::NO_PARENT; 2],
        });
        let view = LargeFilesView {
            files_view,
            home: None,
            now_ms: 1_000_000,
        };
        let sink = Sink::new(16);
        let cands = view.candidates(">0", &sink);
        assert_eq!(cands.len(), 1);
        assert_eq!(view.files_view.index.name(cands[0].id), "one.bin");
        assert_eq!(format_age_days(i64::MIN, 1_000_000), "Today");
        let plugin = LargeFilesPlugin::new(true, files, Arc::new(CoreClock::fixed(1_000_000)));
        assert!(!plugin.learns());
    }
}
