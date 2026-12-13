//! Conflict planning helpers for aliases, global hotkeys, saved window layouts, and name
//! disambiguation.

use std::collections::{HashMap, HashSet};

use super::apply::{LiveState, MigrationPlan};
use super::normalize::normalize_hotkey;
use super::{
    CandidateAlias, CandidateHotkey, CandidateLayout, ConflictPolicy, MigratorConflict,
    MigratorSampleItem,
};
use crate::plugins::windows::{MAX_WINDOW_COMMAND_NAME_CHARS, MAX_WINDOW_LAYOUTS, WindowLayout};
use crate::shortcuts::{MAX_ALIAS_BYTES, folded_alias, valid_item_key};

pub(crate) fn plan_aliases(
    candidates: &[CandidateAlias],
    live: &LiveState<'_>,
    policy: ConflictPolicy,
    is_valid_target: &dyn Fn(&str) -> bool,
    plan: &mut MigrationPlan,
) {
    let mut owners: HashMap<String, String> = HashMap::new();
    for (written, owner) in live.shortcuts.aliases() {
        if let Ok(folded) = folded_alias(&written) {
            owners.insert(folded, owner);
        }
    }

    for (idx, raw) in candidates.iter().enumerate() {
        if !valid_item_key(&raw.item_key) || !is_valid_target(&raw.item_key) {
            plan.actionable.invalid = plan.actionable.invalid.saturating_add(1);
            plan.push_warning(format!(
                "Skipped alias #{}: target command is unknown or does not support aliases",
                idx + 1
            ));
            continue;
        }
        let Ok(folded) = folded_alias(&raw.alias) else {
            plan.actionable.invalid = plan.actionable.invalid.saturating_add(1);
            plan.push_warning(format!("Skipped alias #{}: invalid alias text", idx + 1));
            continue;
        };
        plan.counts.aliases = plan.counts.aliases.saturating_add(1);

        if let Some(existing_owner) = owners.get(&folded).cloned() {
            resolve_alias_conflict(idx, raw, &folded, existing_owner, policy, &mut owners, plan);
            continue;
        }

        owners.insert(folded, raw.item_key.clone());
        plan.shortcuts
            .alias_adds
            .push((raw.item_key.clone(), raw.alias.clone()));
        plan.imported.aliases = plan.imported.aliases.saturating_add(1);
        plan.actionable.import_new = plan.actionable.import_new.saturating_add(1);
        plan.push_sample(MigratorSampleItem {
            kind: "alias",
            title: raw.alias.clone(),
            detail: raw.item_key.clone(),
            status: "new",
        });
    }
}

fn resolve_alias_conflict(
    idx: usize,
    raw: &CandidateAlias,
    folded: &str,
    existing_owner: String,
    policy: ConflictPolicy,
    owners: &mut HashMap<String, String>,
    plan: &mut MigrationPlan,
) {
    if existing_owner == raw.item_key {
        plan.push_conflict(MigratorConflict {
            kind: "alias",
            key: raw.alias.clone(),
            existing: existing_owner,
            incoming: raw.item_key.clone(),
            resolution: "skip",
        });
        plan.skipped.aliases = plan.skipped.aliases.saturating_add(1);
        plan.actionable.skip = plan.actionable.skip.saturating_add(1);
        plan.push_sample(MigratorSampleItem {
            kind: "alias",
            title: raw.alias.clone(),
            detail: raw.item_key.clone(),
            status: "skip",
        });
        return;
    }
    plan.push_conflict(MigratorConflict {
        kind: "alias",
        key: raw.alias.clone(),
        existing: existing_owner,
        incoming: raw.item_key.clone(),
        resolution: policy.as_str(),
    });
    match policy {
        ConflictPolicy::Skip => {
            plan.skipped.aliases = plan.skipped.aliases.saturating_add(1);
            plan.actionable.skip = plan.actionable.skip.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "alias",
                title: raw.alias.clone(),
                detail: raw.item_key.clone(),
                status: "skip",
            });
        }
        ConflictPolicy::Overwrite => {
            plan.shortcuts.alias_removes.push(folded.to_owned());
            plan.shortcuts
                .alias_adds
                .push((raw.item_key.clone(), raw.alias.clone()));
            owners.insert(folded.to_owned(), raw.item_key.clone());
            plan.overwritten.aliases = plan.overwritten.aliases.saturating_add(1);
            plan.actionable.overwrite = plan.actionable.overwrite.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "alias",
                title: raw.alias.clone(),
                detail: raw.item_key.clone(),
                status: "overwrite",
            });
        }
        ConflictPolicy::KeepBoth => {
            if let Some((alt_written, alt_folded)) = disambiguate_alias(&raw.alias, owners) {
                owners.insert(alt_folded, raw.item_key.clone());
                plan.shortcuts
                    .alias_adds
                    .push((raw.item_key.clone(), alt_written.clone()));
                plan.imported.aliases = plan.imported.aliases.saturating_add(1);
                plan.actionable.keep_both = plan.actionable.keep_both.saturating_add(1);
                plan.push_sample(MigratorSampleItem {
                    kind: "alias",
                    title: alt_written,
                    detail: raw.item_key.clone(),
                    status: "keep_both",
                });
            } else {
                plan.skipped.aliases = plan.skipped.aliases.saturating_add(1);
                plan.actionable.skip = plan.actionable.skip.saturating_add(1);
                plan.push_warning(format!(
                    "Skipped alias #{}: could not derive unique disambiguated alias",
                    idx + 1
                ));
            }
        }
    }
}

pub(crate) fn plan_hotkeys(
    candidates: &[CandidateHotkey],
    live: &LiveState<'_>,
    policy: ConflictPolicy,
    is_valid_target: &dyn Fn(&str) -> bool,
    plan: &mut MigrationPlan,
) {
    let launcher = live.shortcuts.launcher();
    let mut combo_to_item: HashMap<String, String> = HashMap::new();
    let mut item_to_combo: HashMap<String, String> = HashMap::new();
    for (combo, item) in live.shortcuts.hotkeys() {
        combo_to_item.insert(combo.clone(), item.clone());
        item_to_combo.insert(item, combo);
    }

    for (idx, raw) in candidates.iter().enumerate() {
        if !valid_item_key(&raw.item_key) || !is_valid_target(&raw.item_key) {
            plan.actionable.invalid = plan.actionable.invalid.saturating_add(1);
            plan.push_warning(format!(
                "Skipped hotkey #{}: target command is unknown or does not support hotkeys",
                idx + 1
            ));
            continue;
        }
        let Ok(canonical) = normalize_hotkey(&raw.combo) else {
            plan.actionable.invalid = plan.actionable.invalid.saturating_add(1);
            plan.push_warning(format!("Skipped hotkey #{}: malformed shortcut", idx + 1));
            continue;
        };
        if canonical == launcher {
            plan.actionable.invalid = plan.actionable.invalid.saturating_add(1);
            plan.push_warning(format!(
                "Skipped hotkey #{}: matches the Flash launcher hotkey",
                idx + 1
            ));
            continue;
        }
        plan.counts.hotkeys = plan.counts.hotkeys.saturating_add(1);

        let combo_owner = combo_to_item.get(&canonical).cloned();
        let existing_combo = item_to_combo.get(&raw.item_key).cloned();
        if combo_owner.is_some() || existing_combo.is_some() {
            resolve_hotkey_conflict(
                idx,
                &raw.item_key,
                canonical,
                combo_owner,
                existing_combo,
                policy,
                &mut combo_to_item,
                &mut item_to_combo,
                plan,
            );
            continue;
        }

        combo_to_item.insert(canonical.clone(), raw.item_key.clone());
        item_to_combo.insert(raw.item_key.clone(), canonical.clone());
        plan.shortcuts
            .hotkey_sets
            .push((raw.item_key.clone(), canonical.clone()));
        plan.imported.hotkeys = plan.imported.hotkeys.saturating_add(1);
        plan.actionable.import_new = plan.actionable.import_new.saturating_add(1);
        plan.push_sample(MigratorSampleItem {
            kind: "hotkey",
            title: canonical,
            detail: raw.item_key.clone(),
            status: "new",
        });
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "hotkey conflict resolution keeps bidirectional combo/item maps consistent"
)]
fn resolve_hotkey_conflict(
    idx: usize,
    item_key: &str,
    canonical: String,
    combo_owner: Option<String>,
    existing_combo: Option<String>,
    policy: ConflictPolicy,
    combo_to_item: &mut HashMap<String, String>,
    item_to_combo: &mut HashMap<String, String>,
    plan: &mut MigrationPlan,
) {
    if existing_combo.as_deref() == Some(canonical.as_str()) {
        plan.push_conflict(MigratorConflict {
            kind: "hotkey",
            key: canonical.clone(),
            existing: item_key.to_owned(),
            incoming: item_key.to_owned(),
            resolution: "skip",
        });
        plan.skipped.hotkeys = plan.skipped.hotkeys.saturating_add(1);
        plan.actionable.skip = plan.actionable.skip.saturating_add(1);
        plan.push_sample(MigratorSampleItem {
            kind: "hotkey",
            title: canonical,
            detail: item_key.to_owned(),
            status: "skip",
        });
        return;
    }

    let existing_desc = combo_owner
        .clone()
        .or_else(|| existing_combo.clone())
        .unwrap_or_default();
    let resolution = match policy {
        ConflictPolicy::Overwrite => "overwrite",
        ConflictPolicy::Skip | ConflictPolicy::KeepBoth => "skip",
    };
    plan.push_conflict(MigratorConflict {
        kind: "hotkey",
        key: canonical.clone(),
        existing: existing_desc,
        incoming: item_key.to_owned(),
        resolution,
    });
    match policy {
        ConflictPolicy::Skip | ConflictPolicy::KeepBoth => {
            if policy == ConflictPolicy::KeepBoth {
                plan.push_warning(format!(
                    "Hotkey #{}: hotkeys must be unique; preserved existing binding",
                    idx + 1
                ));
            }
            plan.skipped.hotkeys = plan.skipped.hotkeys.saturating_add(1);
            plan.actionable.skip = plan.actionable.skip.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "hotkey",
                title: canonical,
                detail: item_key.to_owned(),
                status: "skip",
            });
        }
        ConflictPolicy::Overwrite => {
            if let Some(old_owner) = combo_owner
                && old_owner != item_key
            {
                plan.shortcuts.hotkey_removes.push(old_owner.clone());
                item_to_combo.remove(&old_owner);
            }
            if let Some(prev_combo) = existing_combo {
                combo_to_item.remove(&prev_combo);
            }
            combo_to_item.insert(canonical.clone(), item_key.to_owned());
            item_to_combo.insert(item_key.to_owned(), canonical.clone());
            plan.shortcuts
                .hotkey_sets
                .push((item_key.to_owned(), canonical.clone()));
            plan.overwritten.hotkeys = plan.overwritten.hotkeys.saturating_add(1);
            plan.actionable.overwrite = plan.actionable.overwrite.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "hotkey",
                title: canonical,
                detail: item_key.to_owned(),
                status: "overwrite",
            });
        }
    }
}

pub(crate) fn plan_layouts(
    candidates: &[CandidateLayout],
    live: &LiveState<'_>,
    policy: ConflictPolicy,
    plan: &mut MigrationPlan,
) {
    let mut by_name: HashMap<String, &WindowLayout> = HashMap::new();
    let mut used_names: HashSet<String> = HashSet::new();
    for layout in live.window_layouts {
        used_names.insert(layout.name.to_ascii_lowercase());
        by_name.insert(layout.name.to_ascii_lowercase(), layout);
    }
    let mut total_count = live.window_layouts.len();
    let mut overwritten_ids: HashSet<i64> = HashSet::new();

    for (idx, raw) in candidates.iter().enumerate() {
        let trimmed = raw.draft.name.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_WINDOW_COMMAND_NAME_CHARS
            || trimmed.chars().any(char::is_control)
            || raw.draft.screens.is_empty()
            || raw.draft.windows.is_empty()
        {
            plan.actionable.invalid = plan.actionable.invalid.saturating_add(1);
            plan.push_warning(format!(
                "Skipped window layout #{}: invalid name or window geometry",
                idx + 1
            ));
            continue;
        }
        plan.counts.window_layouts = plan.counts.window_layouts.saturating_add(1);
        let name = trimmed.to_owned();
        let name_key = name.to_ascii_lowercase();
        let detail = format!("{} window(s)", raw.draft.windows.len());

        if let Some(existing) = by_name.get(&name_key).copied() {
            resolve_layout_conflict(
                existing,
                &name,
                detail,
                raw,
                policy,
                &mut used_names,
                &mut overwritten_ids,
                &mut total_count,
                plan,
            );
            continue;
        }
        if used_names.contains(&name_key) && policy == ConflictPolicy::Skip {
            plan.skipped.window_layouts = plan.skipped.window_layouts.saturating_add(1);
            plan.actionable.skip = plan.actionable.skip.saturating_add(1);
            continue;
        }
        if total_count >= MAX_WINDOW_LAYOUTS {
            plan.skipped.window_layouts = plan.skipped.window_layouts.saturating_add(1);
            plan.actionable.skip = plan.actionable.skip.saturating_add(1);
            plan.push_warning("Skipped window layout: store limit reached");
            continue;
        }
        let final_name = if used_names.contains(&name_key) {
            disambiguate_chars(&name, &used_names, MAX_WINDOW_COMMAND_NAME_CHARS)
        } else {
            name
        };
        used_names.insert(final_name.to_ascii_lowercase());
        total_count += 1;
        let mut draft = raw.draft.clone();
        draft.layout_id = 0;
        draft.name.clone_from(&final_name);
        plan.layout_saves.push(draft);
        plan.imported.window_layouts = plan.imported.window_layouts.saturating_add(1);
        plan.actionable.import_new = plan.actionable.import_new.saturating_add(1);
        plan.push_sample(MigratorSampleItem {
            kind: "window_layout",
            title: final_name,
            detail,
            status: "new",
        });
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "layout conflict resolution updates plan and mutable candidate tracker together"
)]
fn resolve_layout_conflict(
    existing: &WindowLayout,
    name: &str,
    detail: String,
    raw: &CandidateLayout,
    policy: ConflictPolicy,
    used_names: &mut HashSet<String>,
    overwritten_ids: &mut HashSet<i64>,
    total_count: &mut usize,
    plan: &mut MigrationPlan,
) {
    plan.push_conflict(MigratorConflict {
        kind: "window_layout",
        key: name.to_owned(),
        existing: format!("{} ({} window(s))", existing.name, existing.entries.len()),
        incoming: format!("{name} ({detail})"),
        resolution: policy.as_str(),
    });
    match policy {
        ConflictPolicy::Skip => {
            plan.skipped.window_layouts = plan.skipped.window_layouts.saturating_add(1);
            plan.actionable.skip = plan.actionable.skip.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "window_layout",
                title: name.to_owned(),
                detail,
                status: "skip",
            });
        }
        ConflictPolicy::Overwrite => {
            if !overwritten_ids.insert(existing.id) {
                plan.skipped.window_layouts = plan.skipped.window_layouts.saturating_add(1);
                plan.actionable.skip = plan.actionable.skip.saturating_add(1);
                return;
            }
            let mut draft = raw.draft.clone();
            draft.layout_id = existing.id;
            draft.name.clone_from(&name.to_owned());
            plan.layout_saves.push(draft);
            plan.overwritten.window_layouts = plan.overwritten.window_layouts.saturating_add(1);
            plan.actionable.overwrite = plan.actionable.overwrite.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "window_layout",
                title: name.to_owned(),
                detail,
                status: "overwrite",
            });
        }
        ConflictPolicy::KeepBoth => {
            if *total_count >= MAX_WINDOW_LAYOUTS {
                plan.skipped.window_layouts = plan.skipped.window_layouts.saturating_add(1);
                plan.actionable.skip = plan.actionable.skip.saturating_add(1);
                plan.push_warning("Skipped window layout: store limit reached");
                return;
            }
            let final_name = disambiguate_chars(name, used_names, MAX_WINDOW_COMMAND_NAME_CHARS);
            used_names.insert(final_name.to_ascii_lowercase());
            *total_count += 1;
            let mut draft = raw.draft.clone();
            draft.layout_id = 0;
            draft.name.clone_from(&final_name);
            plan.layout_saves.push(draft);
            plan.imported.window_layouts = plan.imported.window_layouts.saturating_add(1);
            plan.actionable.keep_both = plan.actionable.keep_both.saturating_add(1);
            plan.push_sample(MigratorSampleItem {
                kind: "window_layout",
                title: final_name,
                detail,
                status: "keep_both",
            });
        }
    }
}

pub(crate) fn disambiguate_name(base: &str, used: &HashSet<String>, max_bytes: usize) -> String {
    for n in 1_u32..=1_000 {
        let suffix = if n == 1 {
            " (Imported)".to_owned()
        } else {
            format!(" (Imported {n})")
        };
        let prefix_budget = max_bytes.saturating_sub(suffix.len());
        let prefix = truncate_utf8(base, prefix_budget).trim_end();
        let candidate = format!("{prefix}{suffix}");
        if !used.contains(&candidate.to_ascii_lowercase()) {
            return candidate;
        }
    }
    truncate_utf8(base, max_bytes).to_owned()
}

fn disambiguate_chars(base: &str, used: &HashSet<String>, max_chars: usize) -> String {
    for n in 1_u32..=1_000 {
        let suffix = if n == 1 {
            " (Imported)".to_owned()
        } else {
            format!(" (Imported {n})")
        };
        let suffix_chars = suffix.chars().count();
        let prefix_budget = max_chars.saturating_sub(suffix_chars);
        let prefix: String = base.chars().take(prefix_budget).collect();
        let candidate = format!("{}{suffix}", prefix.trim_end());
        if !used.contains(&candidate.to_ascii_lowercase()) {
            return candidate;
        }
    }
    base.chars().take(max_chars).collect()
}

fn disambiguate_alias(base: &str, owners: &HashMap<String, String>) -> Option<(String, String)> {
    for n in 2_u32..=1_000 {
        let suffix = n.to_string();
        let budget = MAX_ALIAS_BYTES.saturating_sub(suffix.len());
        let prefix = truncate_utf8(base, budget);
        let candidate = format!("{prefix}{suffix}");
        if let Ok(folded) = folded_alias(&candidate)
            && !owners.contains_key(&folded)
        {
            return Some((candidate, folded));
        }
    }
    None
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}
