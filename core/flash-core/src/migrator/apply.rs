//! Dry-run conflict planning and atomic apply helpers for the 30-Second Full Migrator.

use std::collections::{HashMap, HashSet};

use flash_search::{ExpansionMode, KeywordSet, check_keyword};

use super::plan_shortcuts::{disambiguate_name, plan_aliases, plan_hotkeys, plan_layouts};
use super::{
    ActionableCounts, CandidateQuicklink, CandidateSnippet, CategoryCounts, CategoryInclude,
    ConflictPolicy, MAX_REPORTED_CONFLICTS, MAX_REPORTED_WARNINGS, MAX_SAMPLE_ITEMS,
    MigratorApplyReport, MigratorConflict, MigratorFormatId, MigratorPreviewReport,
    MigratorSampleItem, ParsedArchive,
};
use crate::plugins::quicklinks::{MAX_QUICKLINKS, Quicklink, check_opens_in};
use crate::plugins::quicklinks_link::check_link;
use crate::plugins::snippets::{MAX_SNIPPETS, Snippet, check_keyword_field, check_text};
use crate::plugins::user_items;
use crate::plugins::windows::{WindowLayout, WindowLayoutDraft};
use crate::shortcuts::ShortcutsSnapshot;
use crate::tags::normalize_tag_list;

/// One snippet to update in place during `apply` (`Overwrite` conflict policy).
#[derive(Debug, Clone)]
pub struct PlannedSnippetUpdate {
    /// Existing snippet database id.
    pub id: i64,
    /// Replacement display name.
    pub name: String,
    /// Replacement keyword (may be empty).
    pub keyword: String,
    /// Replacement body text.
    pub text: String,
    /// Normalized LF-joined tags.
    pub tags: String,
}

/// One quicklink to update in place during `apply` (`Overwrite` conflict policy).
#[derive(Debug, Clone)]
pub struct PlannedQuicklinkUpdate {
    /// Existing quicklink database id.
    pub id: i64,
    /// Replacement display name.
    pub name: String,
    /// Replacement URL/path template.
    pub link: String,
    /// Replacement Open With app stable id.
    pub open_with: String,
    /// Normalized LF-joined tags.
    pub tags: String,
    /// Where a web quicklink opens (`0` = browser, `1` = Flash panel).
    pub opens_in: u32,
    /// Prefer existing browser tab toggle.
    pub prefer_existing_tab: bool,
}

/// One new quicklink to add during `apply`.
#[derive(Debug, Clone)]
pub struct PlannedQuicklinkAdd {
    /// Display name.
    pub name: String,
    /// URL/path template.
    pub link: String,
    /// Open With app stable id.
    pub open_with: String,
    /// Normalized LF-joined tags.
    pub tags: String,
    /// Where a web quicklink opens.
    pub opens_in: u32,
    /// Prefer existing browser tab toggle.
    pub prefer_existing_tab: bool,
}

/// Batched edits applied in one atomic `config.toml` write via `SettingsService::apply_shortcuts_batch`.
#[derive(Debug, Clone, Default)]
pub struct ShortcutsBatchEdit {
    /// Folded alias strings to remove before applying additions (used by `Overwrite`).
    pub alias_removes: Vec<String>,
    /// `(item_key, written_alias)` pairs to add.
    pub alias_adds: Vec<(String, String)>,
    /// Item keys whose hotkeys should be cleared before applying new hotkeys (used by `Overwrite`).
    pub hotkey_removes: Vec<String>,
    /// `(item_key, canonical_combo)` pairs to set.
    pub hotkey_sets: Vec<(String, String)>,
}

impl ShortcutsBatchEdit {
    /// True when no alias or hotkey change is queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.alias_removes.is_empty()
            && self.alias_adds.is_empty()
            && self.hotkey_removes.is_empty()
            && self.hotkey_sets.is_empty()
    }
}

/// Live Core state snapshots needed to plan a migration cleanly without holding locks.
pub(crate) struct LiveState<'a> {
    pub(crate) snippets: &'a [Snippet],
    pub(crate) expansion_mode: ExpansionMode,
    pub(crate) quicklinks: &'a [Quicklink],
    pub(crate) shortcuts: &'a ShortcutsSnapshot,
    pub(crate) window_layouts: &'a [WindowLayout],
}

/// Resolved execution plan produced by [`build_plan`], used for both dry-run preview and apply.
#[derive(Debug)]
pub struct MigrationPlan {
    /// Detected format.
    pub detected_format: MigratorFormatId,
    /// Effective conflict policy.
    pub conflict_policy: ConflictPolicy,
    /// True when encrypted input needs a passphrase before planning.
    pub needs_passphrase: bool,
    /// Valid candidate counts per included category.
    pub counts: CategoryCounts,
    /// Actionable summary counts for preview.
    pub actionable: ActionableCounts,
    /// Counts that will be imported (new + `keep_both`).
    pub imported: CategoryCounts,
    /// Counts that will be skipped.
    pub skipped: CategoryCounts,
    /// Counts that will overwrite existing items.
    pub overwritten: CategoryCounts,
    /// Detected conflicts.
    pub conflicts: Vec<MigratorConflict>,
    /// Non-fatal warnings.
    pub warnings: Vec<String>,
    /// Sample preview rows.
    pub sample_items: Vec<MigratorSampleItem>,
    /// New snippets to insert `(name, keyword, text, tags)`.
    pub snippet_adds: Vec<(String, String, String, String)>,
    /// Existing snippets to overwrite.
    pub snippet_updates: Vec<PlannedSnippetUpdate>,
    /// New quicklinks to insert.
    pub quicklink_adds: Vec<PlannedQuicklinkAdd>,
    /// Existing quicklinks to overwrite.
    pub quicklink_updates: Vec<PlannedQuicklinkUpdate>,
    /// Batched alias and hotkey mutations for `config.toml`.
    pub shortcuts: ShortcutsBatchEdit,
    /// Window layouts to save (`layout_id == 0` for new, `> 0` for overwrite).
    pub layout_saves: Vec<WindowLayoutDraft>,
}

impl MigrationPlan {
    /// Converts the plan into a serializable dry-run [`MigratorPreviewReport`].
    #[must_use]
    pub fn into_preview_report(self) -> MigratorPreviewReport {
        MigratorPreviewReport {
            ok: true,
            detected_format: self.detected_format.as_str(),
            detected_label: self.detected_format.label(),
            conflict_policy: self.conflict_policy.as_str(),
            needs_passphrase: self.needs_passphrase,
            counts: self.counts,
            actionable_counts: self.actionable,
            conflicts: self.conflicts,
            warnings: self.warnings,
            sample_items: self.sample_items,
        }
    }

    /// Converts the plan into a serializable [`MigratorApplyReport`].
    #[must_use]
    pub fn into_apply_report(self) -> MigratorApplyReport {
        MigratorApplyReport {
            ok: true,
            detected_format: self.detected_format.as_str(),
            conflict_policy: self.conflict_policy.as_str(),
            imported: self.imported,
            skipped: self.skipped,
            overwritten: self.overwritten,
            warnings: self.warnings,
        }
    }

    /// True if applying this plan overwrites existing items or edits `config.toml`.
    #[must_use]
    pub fn needs_safety_backup(&self) -> bool {
        !self.snippet_updates.is_empty()
            || !self.quicklink_updates.is_empty()
            || !self.shortcuts.is_empty()
            || self.layout_saves.iter().any(|l| l.layout_id > 0)
    }

    /// True if applying this plan mutates any store or settings file.
    #[must_use]
    pub fn has_mutations(&self) -> bool {
        !self.snippet_adds.is_empty()
            || !self.snippet_updates.is_empty()
            || !self.quicklink_adds.is_empty()
            || !self.quicklink_updates.is_empty()
            || !self.shortcuts.is_empty()
            || !self.layout_saves.is_empty()
    }

    pub(crate) fn push_warning(&mut self, msg: impl Into<String>) {
        if self.warnings.len() < MAX_REPORTED_WARNINGS {
            self.warnings.push(msg.into());
        }
    }

    pub(crate) fn push_conflict(&mut self, conflict: MigratorConflict) {
        if self.conflicts.len() < MAX_REPORTED_CONFLICTS {
            self.conflicts.push(conflict);
        }
    }

    pub(crate) fn push_sample(&mut self, sample: MigratorSampleItem) {
        if self.sample_items.len() < MAX_SAMPLE_ITEMS {
            self.sample_items.push(sample);
        }
    }
}

/// Builds a complete dry-run or apply [`MigrationPlan`] against `live` Core state.
pub(crate) fn build_plan(
    parsed: ParsedArchive,
    live: &LiveState<'_>,
    policy: ConflictPolicy,
    include: CategoryInclude,
    is_valid_target: impl Fn(&str) -> bool,
) -> MigrationPlan {
    let mut plan = MigrationPlan {
        detected_format: parsed.detected_format,
        conflict_policy: policy,
        needs_passphrase: parsed.needs_passphrase,
        counts: CategoryCounts::default(),
        actionable: ActionableCounts::default(),
        imported: CategoryCounts::default(),
        skipped: CategoryCounts::default(),
        overwritten: CategoryCounts::default(),
        conflicts: Vec::new(),
        warnings: parsed.warnings,
        sample_items: Vec::new(),
        snippet_adds: Vec::new(),
        snippet_updates: Vec::new(),
        quicklink_adds: Vec::new(),
        quicklink_updates: Vec::new(),
        shortcuts: ShortcutsBatchEdit::default(),
        layout_saves: Vec::new(),
    };
    if parsed.needs_passphrase {
        return plan;
    }

    if include.snippets {
        plan_snippets(&parsed.snippets, live, policy, &mut plan);
    }
    if include.quicklinks {
        plan_quicklinks(&parsed.quicklinks, live, policy, &mut plan);
    }
    if include.aliases {
        plan_aliases(&parsed.aliases, live, policy, &is_valid_target, &mut plan);
    }
    if include.hotkeys {
        plan_hotkeys(&parsed.hotkeys, live, policy, &is_valid_target, &mut plan);
    }
    if include.window_layouts {
        plan_layouts(&parsed.window_layouts, live, policy, &mut plan);
    }
    plan
}

struct SnippetPlanState<'a> {
    by_kw: HashMap<String, &'a Snippet>,
    by_name: HashMap<String, &'a Snippet>,
    used_names: HashSet<String>,
    active_keywords: Vec<(Option<i64>, String)>,
    overwritten_ids: HashSet<i64>,
    total_count: usize,
    mode: ExpansionMode,
}

impl<'a> SnippetPlanState<'a> {
    fn from_live(live: &'a LiveState<'a>) -> Self {
        let mut state = Self {
            by_kw: HashMap::new(),
            by_name: HashMap::new(),
            used_names: HashSet::new(),
            active_keywords: Vec::new(),
            overwritten_ids: HashSet::new(),
            total_count: live.snippets.len(),
            mode: live.expansion_mode,
        };
        for s in live.snippets {
            state.used_names.insert(s.name.to_ascii_lowercase());
            state.by_name.insert(s.name.to_ascii_lowercase(), s);
            if !s.keyword.is_empty() {
                state.by_kw.insert(s.keyword.to_ascii_lowercase(), s);
                state.active_keywords.push((Some(s.id), s.keyword.clone()));
            }
        }
        state
    }
}

fn plan_snippets(
    candidates: &[CandidateSnippet],
    live: &LiveState<'_>,
    policy: ConflictPolicy,
    plan: &mut MigrationPlan,
) {
    let mut st = SnippetPlanState::from_live(live);
    for (idx, raw) in candidates.iter().enumerate() {
        let Some((name, keyword, tags)) = validate_snippet_candidate(idx, raw, plan) else {
            continue;
        };
        plan.counts.snippets = plan.counts.snippets.saturating_add(1);
        let name_key = name.to_ascii_lowercase();
        let kw_key = keyword.to_ascii_lowercase();
        let existing_match = if kw_key.is_empty() {
            st.by_name.get(&name_key).copied()
        } else {
            st.by_kw
                .get(&kw_key)
                .copied()
                .or_else(|| st.by_name.get(&name_key).copied())
        };
        if let Some(existing) = existing_match {
            resolve_snippet_conflict(
                idx, existing, &name, keyword, &raw.text, tags, policy, &mut st, plan,
            );
            continue;
        }
        add_new_snippet(
            idx, name, &name_key, keyword, &raw.text, tags, policy, &mut st, plan,
        );
    }
}

fn validate_snippet_candidate(
    idx: usize,
    raw: &CandidateSnippet,
    plan: &mut MigrationPlan,
) -> Option<(String, String, String)> {
    let Ok(name_ref) = user_items::check_name(&raw.name, "snippet name") else {
        plan.actionable.invalid = plan.actionable.invalid.saturating_add(1);
        plan.push_warning(format!("Skipped snippet #{}: invalid name", idx + 1));
        return None;
    };
    if check_text(&raw.text).is_err() {
        plan.actionable.invalid = plan.actionable.invalid.saturating_add(1);
        plan.push_warning(format!("Skipped snippet #{}: invalid text body", idx + 1));
        return None;
    }
    let mut keyword = raw.keyword.trim().to_owned();
    if !keyword.is_empty()
        && (check_keyword_field(&keyword).is_err() || check_keyword(&keyword).is_err())
    {
        plan.push_warning(format!(
            "Snippet #{}: invalid keyword cleared during normalization",
            idx + 1
        ));
        keyword.clear();
    }
    let tags =
        if let Ok(t) = normalize_tag_list(raw.tags.iter().map(String::as_str), "snippet tags") {
            t
        } else {
            plan.push_warning(format!(
                "Snippet #{}: invalid tags cleared during normalization",
                idx + 1
            ));
            String::new()
        };
    Some((name_ref.to_owned(), keyword, tags))
}

#[expect(
    clippy::too_many_arguments,
    reason = "conflict resolution updates plan and mutable candidate tracker together"
)]
#[expect(
    clippy::too_many_lines,
    reason = "handles skip, overwrite, and keep_both branches for one snippet conflict"
)]
fn resolve_snippet_conflict(
    idx: usize,
    existing: &Snippet,
    name: &str,
    keyword: String,
    text: &str,
    tags: String,
    policy: ConflictPolicy,
    st: &mut SnippetPlanState<'_>,
    plan: &mut MigrationPlan,
) {
    let conflict_key = if !keyword.is_empty() && existing.keyword.eq_ignore_ascii_case(&keyword) {
        keyword.clone()
    } else {
        name.to_owned()
    };
    plan.push_conflict(MigratorConflict {
        kind: "snippet",
        key: conflict_key,
        existing: existing.name.clone(),
        incoming: name.to_owned(),
        resolution: policy.as_str(),
    });
    match policy {
        ConflictPolicy::Skip => {
            plan.skipped.snippets = plan.skipped.snippets.saturating_add(1);
            plan.actionable.skip = plan.actionable.skip.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "snippet",
                title: name.to_owned(),
                detail: keyword,
                status: "skip",
            });
        }
        ConflictPolicy::Overwrite => {
            if !st.overwritten_ids.insert(existing.id) {
                plan.skipped.snippets = plan.skipped.snippets.saturating_add(1);
                plan.actionable.skip = plan.actionable.skip.saturating_add(1);
                return;
            }
            let mut final_kw = keyword;
            if !final_kw.is_empty()
                && keyword_conflicts_with_others(
                    &st.active_keywords,
                    Some(existing.id),
                    &final_kw,
                    st.mode,
                )
            {
                plan.push_warning(format!(
                    "Snippet #{}: keyword conflicts with another snippet and was cleared",
                    idx + 1
                ));
                final_kw.clear();
            }
            st.active_keywords
                .retain(|(id, _)| *id != Some(existing.id));
            if !final_kw.is_empty() {
                st.active_keywords
                    .push((Some(existing.id), final_kw.clone()));
            }
            plan.snippet_updates.push(PlannedSnippetUpdate {
                id: existing.id,
                name: name.to_owned(),
                keyword: final_kw.clone(),
                text: text.to_owned(),
                tags,
            });
            plan.overwritten.snippets = plan.overwritten.snippets.saturating_add(1);
            plan.actionable.overwrite = plan.actionable.overwrite.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "snippet",
                title: name.to_owned(),
                detail: final_kw,
                status: "overwrite",
            });
        }
        ConflictPolicy::KeepBoth => {
            if st.total_count >= MAX_SNIPPETS {
                plan.skipped.snippets = plan.skipped.snippets.saturating_add(1);
                plan.actionable.skip = plan.actionable.skip.saturating_add(1);
                plan.push_warning("Skipped snippet: store limit reached");
                return;
            }
            let final_name = disambiguate_name(name, &st.used_names, user_items::MAX_NAME_BYTES);
            let mut final_kw = keyword;
            if !final_kw.is_empty()
                && keyword_conflicts_with_others(&st.active_keywords, None, &final_kw, st.mode)
            {
                plan.push_warning(format!(
                    "Snippet #{}: imported alongside existing without duplicate keyword",
                    idx + 1
                ));
                final_kw.clear();
            }
            st.used_names.insert(final_name.to_ascii_lowercase());
            if !final_kw.is_empty() {
                st.active_keywords.push((None, final_kw.clone()));
            }
            st.total_count += 1;
            plan.snippet_adds
                .push((final_name.clone(), final_kw.clone(), text.to_owned(), tags));
            plan.imported.snippets = plan.imported.snippets.saturating_add(1);
            plan.actionable.keep_both = plan.actionable.keep_both.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "snippet",
                title: final_name,
                detail: final_kw,
                status: "keep_both",
            });
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "adding a new snippet updates plan counters and keyword tracker together"
)]
fn add_new_snippet(
    idx: usize,
    name: String,
    name_key: &str,
    keyword: String,
    text: &str,
    tags: String,
    policy: ConflictPolicy,
    st: &mut SnippetPlanState<'_>,
    plan: &mut MigrationPlan,
) {
    if st.used_names.contains(name_key) && policy == ConflictPolicy::Skip {
        plan.skipped.snippets = plan.skipped.snippets.saturating_add(1);
        plan.actionable.skip = plan.actionable.skip.saturating_add(1);
        return;
    }
    if st.total_count >= MAX_SNIPPETS {
        plan.skipped.snippets = plan.skipped.snippets.saturating_add(1);
        plan.actionable.skip = plan.actionable.skip.saturating_add(1);
        plan.push_warning("Skipped snippet: store limit reached");
        return;
    }
    let final_name = if st.used_names.contains(name_key) {
        disambiguate_name(&name, &st.used_names, user_items::MAX_NAME_BYTES)
    } else {
        name
    };
    let mut final_kw = keyword;
    if !final_kw.is_empty()
        && keyword_conflicts_with_others(&st.active_keywords, None, &final_kw, st.mode)
    {
        plan.push_warning(format!(
            "Snippet #{}: duplicate/prefix keyword cleared during import",
            idx + 1
        ));
        final_kw.clear();
    }
    st.used_names.insert(final_name.to_ascii_lowercase());
    if !final_kw.is_empty() {
        st.active_keywords.push((None, final_kw.clone()));
    }
    st.total_count += 1;
    plan.snippet_adds
        .push((final_name.clone(), final_kw.clone(), text.to_owned(), tags));
    plan.imported.snippets = plan.imported.snippets.saturating_add(1);
    plan.actionable.import_new = plan.actionable.import_new.saturating_add(1);
    plan.push_sample(MigratorSampleItem {
        kind: "snippet",
        title: final_name,
        detail: final_kw,
        status: "new",
    });
}

fn keyword_conflicts_with_others(
    active: &[(Option<i64>, String)],
    ignore_id: Option<i64>,
    candidate: &str,
    mode: ExpansionMode,
) -> bool {
    let mut keys: Vec<&str> = active
        .iter()
        .filter(|(id, _)| ignore_id.is_none() || *id != ignore_id)
        .map(|(_, k)| k.as_str())
        .collect();
    let idx = keys.len();
    keys.push(candidate);
    let set = KeywordSet::build_with_mode(keys.iter().copied(), mode);
    set.is_conflicted(idx)
}

struct QuicklinkPlanState<'a> {
    by_name: HashMap<String, &'a Quicklink>,
    by_link: HashMap<String, &'a Quicklink>,
    used_names: HashSet<String>,
    overwritten_ids: HashSet<i64>,
    seen_new: HashSet<(String, String)>,
    total_count: usize,
}

impl<'a> QuicklinkPlanState<'a> {
    fn from_live(live: &'a LiveState<'a>) -> Self {
        let mut st = Self {
            by_name: HashMap::new(),
            by_link: HashMap::new(),
            used_names: HashSet::new(),
            overwritten_ids: HashSet::new(),
            seen_new: HashSet::new(),
            total_count: live.quicklinks.len(),
        };
        for q in live.quicklinks {
            st.used_names.insert(q.name.to_ascii_lowercase());
            st.by_name.insert(q.name.to_ascii_lowercase(), q);
            st.by_link.insert(q.url_template.clone(), q);
        }
        st
    }
}

fn plan_quicklinks(
    candidates: &[CandidateQuicklink],
    live: &LiveState<'_>,
    policy: ConflictPolicy,
    plan: &mut MigrationPlan,
) {
    let mut st = QuicklinkPlanState::from_live(live);
    for (idx, raw) in candidates.iter().enumerate() {
        let Ok(name_ref) = user_items::check_name(&raw.name, "quicklink name") else {
            plan.actionable.invalid = plan.actionable.invalid.saturating_add(1);
            plan.push_warning(format!("Skipped quicklink #{}: invalid name", idx + 1));
            continue;
        };
        if check_link(&raw.link).is_err() {
            plan.actionable.invalid = plan.actionable.invalid.saturating_add(1);
            plan.push_warning(format!(
                "Skipped quicklink #{}: invalid or empty URL",
                idx + 1
            ));
            continue;
        }
        let opens_in = if check_opens_in(raw.opens_in, &raw.link, &raw.open_with).is_ok() {
            raw.opens_in
        } else {
            0
        };
        let tags = if let Ok(t) =
            normalize_tag_list(raw.tags.iter().map(String::as_str), "quicklink tags")
        {
            t
        } else {
            plan.push_warning(format!(
                "Quicklink #{}: invalid tags cleared during normalization",
                idx + 1
            ));
            String::new()
        };

        plan.counts.quicklinks = plan.counts.quicklinks.saturating_add(1);
        let name = name_ref.to_owned();
        let name_key = name.to_ascii_lowercase();
        let existing = st
            .by_name
            .get(&name_key)
            .copied()
            .or_else(|| st.by_link.get(&raw.link).copied());
        if let Some(existing) = existing {
            resolve_quicklink_conflict(existing, &name, raw, tags, opens_in, policy, &mut st, plan);
            continue;
        }
        if !st.seen_new.insert((name_key.clone(), raw.link.clone()))
            && policy == ConflictPolicy::Skip
        {
            plan.skipped.quicklinks = plan.skipped.quicklinks.saturating_add(1);
            plan.actionable.skip = plan.actionable.skip.saturating_add(1);
            continue;
        }
        if st.total_count >= MAX_QUICKLINKS {
            plan.skipped.quicklinks = plan.skipped.quicklinks.saturating_add(1);
            plan.actionable.skip = plan.actionable.skip.saturating_add(1);
            plan.push_warning("Skipped quicklink: store limit reached");
            continue;
        }
        let final_name = if st.used_names.contains(&name_key) {
            disambiguate_name(&name, &st.used_names, user_items::MAX_NAME_BYTES)
        } else {
            name
        };
        st.used_names.insert(final_name.to_ascii_lowercase());
        st.total_count += 1;
        plan.quicklink_adds.push(PlannedQuicklinkAdd {
            name: final_name.clone(),
            link: raw.link.clone(),
            open_with: raw.open_with.clone(),
            tags,
            opens_in,
            prefer_existing_tab: raw.prefer_existing_tab,
        });
        plan.imported.quicklinks = plan.imported.quicklinks.saturating_add(1);
        plan.actionable.import_new = plan.actionable.import_new.saturating_add(1);
        plan.push_sample(MigratorSampleItem {
            kind: "quicklink",
            title: final_name,
            detail: raw.link.clone(),
            status: "new",
        });
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "conflict resolution updates plan and mutable candidate tracker together"
)]
fn resolve_quicklink_conflict(
    existing: &Quicklink,
    name: &str,
    raw: &CandidateQuicklink,
    tags: String,
    opens_in: u32,
    policy: ConflictPolicy,
    st: &mut QuicklinkPlanState<'_>,
    plan: &mut MigrationPlan,
) {
    plan.push_conflict(MigratorConflict {
        kind: "quicklink",
        key: name.to_owned(),
        existing: existing.url_template.clone(),
        incoming: raw.link.clone(),
        resolution: policy.as_str(),
    });
    match policy {
        ConflictPolicy::Skip => {
            plan.skipped.quicklinks = plan.skipped.quicklinks.saturating_add(1);
            plan.actionable.skip = plan.actionable.skip.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "quicklink",
                title: name.to_owned(),
                detail: raw.link.clone(),
                status: "skip",
            });
        }
        ConflictPolicy::Overwrite => {
            if !st.overwritten_ids.insert(existing.id) {
                plan.skipped.quicklinks = plan.skipped.quicklinks.saturating_add(1);
                plan.actionable.skip = plan.actionable.skip.saturating_add(1);
                return;
            }
            plan.quicklink_updates.push(PlannedQuicklinkUpdate {
                id: existing.id,
                name: name.to_owned(),
                link: raw.link.clone(),
                open_with: raw.open_with.clone(),
                tags,
                opens_in,
                prefer_existing_tab: raw.prefer_existing_tab,
            });
            plan.overwritten.quicklinks = plan.overwritten.quicklinks.saturating_add(1);
            plan.actionable.overwrite = plan.actionable.overwrite.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "quicklink",
                title: name.to_owned(),
                detail: raw.link.clone(),
                status: "overwrite",
            });
        }
        ConflictPolicy::KeepBoth => {
            if st.total_count >= MAX_QUICKLINKS {
                plan.skipped.quicklinks = plan.skipped.quicklinks.saturating_add(1);
                plan.actionable.skip = plan.actionable.skip.saturating_add(1);
                plan.push_warning("Skipped quicklink: store limit reached");
                return;
            }
            let final_name = disambiguate_name(name, &st.used_names, user_items::MAX_NAME_BYTES);
            st.used_names.insert(final_name.to_ascii_lowercase());
            st.total_count += 1;
            plan.quicklink_adds.push(PlannedQuicklinkAdd {
                name: final_name.clone(),
                link: raw.link.clone(),
                open_with: raw.open_with.clone(),
                tags,
                opens_in,
                prefer_existing_tab: raw.prefer_existing_tab,
            });
            plan.imported.quicklinks = plan.imported.quicklinks.saturating_add(1);
            plan.actionable.keep_both = plan.actionable.keep_both.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "quicklink",
                title: final_name,
                detail: raw.link.clone(),
                status: "keep_both",
            });
        }
    }
}
