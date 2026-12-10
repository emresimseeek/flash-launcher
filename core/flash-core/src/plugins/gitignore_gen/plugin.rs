//! `Scope::GitignoreGen` plugin implementation.

use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::profiles::{PROFILES, compose_profiles, find_profile, match_path, parse_query};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const COMPOSED_PREFIX: &str = "gi:compose:";
const CHECK_PREFIX: &str = "gi:check:";
const PROFILE_PREFIX: &str = "gi:profile:";

const COMPOSED_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy .gitignore", "Copy"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Stack Summary",
        "Copy Summary",
    ),
];

/// Built-in plugin exposing Pack-36 Composable Offline `.gitignore` Generator & Matcher.
pub struct GitignoreGenPlugin {
    enabled: bool,
}

impl GitignoreGenPlugin {
    /// Creates the plugin gated by `enabled`.
    #[must_use]
    pub const fn new(enabled: bool) -> Self {
        Self { enabled }
    }
}

impl Plugin for GitignoreGenPlugin {
    fn id(&self) -> u16 {
        PluginId::GITIGNORE_GEN
    }

    fn name(&self) -> &'static str {
        "gitignore_gen"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::GitignoreGen
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::GitignoreGen
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id.starts_with(COMPOSED_PREFIX)
            || stable_id.starts_with(PROFILE_PREFIX)
            || stable_id.starts_with(CHECK_PREFIX)
        {
            for action in &COMPOSED_ACTIONS {
                out.push(action.clone());
            }
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(GitignoreGenView {
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "gitignore_gen",
            });
        }
        if let Some(rest) = stable_id.strip_prefix(CHECK_PREFIX) {
            let (ids_csv, target) = rest.split_once('|').ok_or(Error::InvalidArgument {
                what: "gitignore_check",
            })?;
            let profiles = resolve_csv_profiles(ids_csv);
            let composed = compose_profiles(&profiles);
            let outcome = match_path(&composed.content, target);
            return match pick {
                Pick::Primary => Ok(Action::CopyText(composed.content)),
                Pick::Alternate => Ok(Action::CopyText(format!(
                    "Stack: {ids_csv} | Path: {} | Status: {} | Rule: {}",
                    outcome.path,
                    if outcome.ignored {
                        "IGNORED"
                    } else {
                        "TRACKED"
                    },
                    outcome.matched_rule.as_deref().unwrap_or("none"),
                ))),
                _ => Err(Error::InvalidArgument {
                    what: "gitignore_pick",
                }),
            };
        }

        let ids_csv = if let Some(csv) = stable_id.strip_prefix(COMPOSED_PREFIX) {
            csv
        } else if let Some(slug) = stable_id.strip_prefix(PROFILE_PREFIX) {
            slug
        } else {
            return Err(Error::NotFound {
                what: "gitignore_item",
            });
        };

        let profiles = resolve_csv_profiles(ids_csv);
        let composed = compose_profiles(&profiles);
        match pick {
            Pick::Primary => Ok(Action::CopyText(composed.content)),
            Pick::Alternate => Ok(Action::CopyText(format!(
                "Flash .gitignore Stack: {} ({} unique rules, {} duplicates removed)",
                composed.profile_ids.join(", "),
                composed.rule_count,
                composed.duplicates_removed,
            ))),
            _ => Err(Error::InvalidArgument {
                what: "gitignore_pick",
            }),
        }
    }
}

#[derive(Clone)]
struct PreparedGitignoreRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct GitignoreGenView {
    cached: Mutex<Option<(String, Vec<PreparedGitignoreRow>)>>,
}

impl GitignoreGenView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedGitignoreRow> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return rows.clone();
            }
        }
        let rows = build_rows(raw.trim());
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        rows
    }
}

fn build_rows(trimmed: &str) -> Vec<PreparedGitignoreRow> {
    let (selected, check_target) = parse_query(trimmed);

    if let Some(target) = check_target {
        let ids_csv = if selected.is_empty() {
            "rust,node,macos,windows,vscode".to_owned()
        } else {
            selected.iter().map(|p| p.id).collect::<Vec<_>>().join(",")
        };
        let profiles = resolve_csv_profiles(&ids_csv);
        let composed = compose_profiles(&profiles);
        let outcome = match_path(&composed.content, &target);
        let verdict = if outcome.ignored {
            "IGNORED"
        } else {
            "TRACKED"
        };
        let rule_note = outcome
            .matched_rule
            .as_deref()
            .map_or_else(|| "no matching rule".to_owned(), |r| format!("rule: {r}"));

        return vec![
            PreparedGitignoreRow {
                stable_id: format!("{CHECK_PREFIX}{ids_csv}|{target}"),
                title: format!("{verdict} \u{00B7} {}", outcome.path),
                subtitle: format!("Stack: {ids_csv} \u{00B7} {rule_note}"),
                accessory: verdict.to_owned(),
            },
            PreparedGitignoreRow {
                stable_id: format!("{COMPOSED_PREFIX}{ids_csv}"),
                title: format!("Compose .gitignore: {}", ids_csv.replace(',', " + ")),
                subtitle: format!(
                    "{} rules ({} duplicates removed) \u{00B7} Enter to copy",
                    composed.rule_count, composed.duplicates_removed,
                ),
                accessory: "Compose".to_owned(),
            },
        ];
    }

    let mut rows = Vec::with_capacity(PROFILES.len() + 1);
    if !selected.is_empty() {
        let ids_csv = selected.iter().map(|p| p.id).collect::<Vec<_>>().join(",");
        let composed = compose_profiles(&selected);
        rows.push(PreparedGitignoreRow {
            stable_id: format!("{COMPOSED_PREFIX}{ids_csv}"),
            title: format!("Compose .gitignore: {}", ids_csv.replace(',', " + ")),
            subtitle: format!(
                "{} rules ({} duplicates removed) \u{00B7} Enter to copy",
                composed.rule_count, composed.duplicates_removed,
            ),
            accessory: "Compose".to_owned(),
        });
    }

    let needle = trimmed.to_ascii_lowercase();
    for profile in PROFILES {
        let matches_filter = needle.is_empty()
            || selected.iter().any(|s| s.id == profile.id)
            || profile.id.contains(&needle)
            || profile.title.to_ascii_lowercase().contains(&needle)
            || profile.summary.to_ascii_lowercase().contains(&needle);
        if !matches_filter {
            continue;
        }
        rows.push(PreparedGitignoreRow {
            stable_id: format!("{PROFILE_PREFIX}{}", profile.id),
            title: profile.title.to_owned(),
            subtitle: format!("{} \u{00B7} {} rules", profile.summary, profile.rules.len()),
            accessory: "Profile".to_owned(),
        });
    }
    rows
}

impl PluginView for GitignoreGenView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::GITIGNORE_GEN,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: if idx == 0 {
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
        "dev.gitignore_gen".clone_into(&mut scratch.icon_key);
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

fn resolve_csv_profiles(ids_csv: &str) -> Vec<&'static super::profiles::IgnoreProfile> {
    ids_csv.split(',').filter_map(find_profile).collect()
}
