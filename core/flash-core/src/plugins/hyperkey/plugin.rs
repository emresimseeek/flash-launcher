//! Launcher plugin for Hyper Key (`Scope::HyperKey`).

use std::sync::{Arc, Mutex};

use flash_search::{
    Candidate, DefaultMatcher, FoldedQuery, Hit, Matcher, NO_KEY, Pass, Query, Sink, Tier,
};

use super::store::{HyperBinding, HyperKeyState, HyperTargetKind, normalize_hyper_key};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowPlace, Shortcut,
};
use crate::sync::lock;

const ACT_TOGGLE: &str = "act:toggle";
const BIND_PREFIX: &str = "bind:";
const KEY_PREFIX: &str = "key:";

const TOGGLE_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Toggle Hyper Key",
    "Toggle",
)];

const BIND_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Save Hyper Binding",
    "Save Binding",
)];

const ITEM_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Run Binding", "Run"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Copy Target", "Copy Target"),
    RowAction::activate_unkeyed(Pick::Action3, "Remove Binding", "Remove")
        .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE),
];

/// Built-in plugin serving Hyper Key toggle and chord-to-target bindings.
pub struct HyperKeyPlugin {
    enabled: bool,
    state: Arc<HyperKeyState>,
}

impl std::fmt::Debug for HyperKeyPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HyperKeyPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl HyperKeyPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub(crate) fn new(enabled: bool, state: Arc<HyperKeyState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for HyperKeyPlugin {
    fn id(&self) -> u16 {
        PluginId::HYPER_KEY
    }

    fn name(&self) -> &'static str {
        "hyperkey"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::HyperKey
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::HyperKey
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let table: &[RowAction] = if stable_id == ACT_TOGGLE {
            &TOGGLE_ACTIONS
        } else if stable_id.starts_with(BIND_PREFIX) {
            &BIND_ACTIONS
        } else if stable_id.starts_with(KEY_PREFIX) {
            &ITEM_ACTIONS
        } else {
            return;
        };
        for action in table {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(HyperKeyView {
            hyper_enabled: self.state.is_enabled(),
            bindings: self.state.list(),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "hyper_binding",
            });
        }
        if stable_id == ACT_TOGGLE {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let next = self.state.toggle_enabled()?;
            return Ok(Action::ShowMessage(if next {
                "Hyper Key enabled (hold Caps Lock + key)".to_owned()
            } else {
                "Hyper Key disabled".to_owned()
            }));
        }
        if let Some(payload) = stable_id.strip_prefix(BIND_PREFIX) {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let mut parts = payload.splitn(4, '\n');
            let key = parts.next().ok_or(Error::InvalidArgument {
                what: "hyper_binding",
            })?;
            let kind_str = parts.next().ok_or(Error::InvalidArgument {
                what: "hyper_binding",
            })?;
            let target = parts.next().ok_or(Error::InvalidArgument {
                what: "hyper_binding",
            })?;
            let label = parts.next().filter(|s| !s.is_empty());
            let kind = HyperTargetKind::parse(kind_str)
                .ok_or(Error::InvalidArgument { what: "hyper_kind" })?;
            let saved = self.state.upsert(key, kind, target, label)?;
            return Ok(Action::ShowMessage(format!(
                "Bound Hyper+{} -> {}",
                saved.key, saved.label
            )));
        }
        let Some(key) = stable_id.strip_prefix(KEY_PREFIX) else {
            return Err(Error::NotFound {
                what: "hyper_binding",
            });
        };
        match pick {
            Pick::Primary => {
                let Some(binding) = self.state.get(key) else {
                    return Err(Error::NotFound {
                        what: "hyper_binding",
                    });
                };
                Ok(binding.to_action())
            }
            Pick::Alternate => {
                let Some(binding) = self.state.get(key) else {
                    return Err(Error::NotFound {
                        what: "hyper_binding",
                    });
                };
                Ok(Action::CopyText(binding.target))
            }
            Pick::Action3 => {
                self.state.remove(key)?;
                Ok(Action::ShowMessage(format!("Removed Hyper+{key} binding")))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

/// Parses inline `bind <key> [app|url|command|snippet] <target> [label]`.
fn parse_inline_bind(raw: &str) -> Option<(String, HyperTargetKind, String, String)> {
    let rest = raw.trim().strip_prefix("bind ")?.trim();
    let (raw_key, after_key) = rest.split_once(char::is_whitespace)?;
    let key = normalize_hyper_key(raw_key).ok()?;
    let after_key = after_key.trim();
    if after_key.is_empty() {
        return None;
    }
    let (first_tok, remainder) = match after_key.split_once(char::is_whitespace) {
        Some((a, b)) => (a, b.trim()),
        None => (after_key, ""),
    };
    let (kind, target, label) = if let Some(explicit_kind) = HyperTargetKind::parse(first_tok) {
        if remainder.is_empty() {
            return None;
        }
        if explicit_kind == HyperTargetKind::Snippet {
            (explicit_kind, remainder.to_owned(), remainder.to_owned())
        } else {
            let (t, l) = match remainder.split_once(char::is_whitespace) {
                Some((t, l)) => (t.trim(), l.trim()),
                None => (remainder, ""),
            };
            let lbl = if l.is_empty() { t } else { l };
            (explicit_kind, t.to_owned(), lbl.to_owned())
        }
    } else if first_tok.starts_with("https://") || first_tok.starts_with("http://") {
        let lbl = if remainder.is_empty() {
            first_tok
        } else {
            remainder
        };
        (HyperTargetKind::Url, first_tok.to_owned(), lbl.to_owned())
    } else {
        let lbl = if remainder.is_empty() {
            first_tok
        } else {
            remainder
        };
        (HyperTargetKind::App, first_tok.to_owned(), lbl.to_owned())
    };
    if target.is_empty() {
        return None;
    }
    Some((key, kind, target, label))
}

#[derive(Clone)]
struct PreparedHyperRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
    tier: Tier,
    score: u16,
}

struct HyperKeyView {
    hyper_enabled: bool,
    bindings: Vec<HyperBinding>,
    cached: Mutex<Option<(String, Vec<PreparedHyperRow>)>>,
}

impl HyperKeyView {
    fn evaluate(&self, raw: &str) -> Vec<PreparedHyperRow> {
        let trimmed = raw.trim();
        let mut rows = Vec::with_capacity(self.bindings.len() + 2);

        if let Some((key, kind, target, label)) = parse_inline_bind(trimmed) {
            rows.push(PreparedHyperRow {
                stable_id: format!("{BIND_PREFIX}{key}\n{}\n{target}\n{label}", kind.as_str()),
                title: format!("Bind Hyper+{key} -> {label}"),
                subtitle: format!("{}: {target}", kind.label()),
                accessory: "Bind".to_owned(),
                tier: Tier::Exact,
                score: u16::MAX,
            });
        }

        let has_filter = !trimmed.is_empty() && !trimmed.starts_with("bind ");
        if !has_filter {
            rows.push(PreparedHyperRow {
                stable_id: ACT_TOGGLE.to_owned(),
                title: if self.hyper_enabled {
                    "Disable Hyper Key (Caps Lock)".to_owned()
                } else {
                    "Enable Hyper Key (Caps Lock)".to_owned()
                },
                subtitle: "Hold Caps Lock + key for Hyper chord; quick tap toggles Caps Lock"
                    .to_owned(),
                accessory: if self.hyper_enabled {
                    "Enabled".to_owned()
                } else {
                    "Disabled".to_owned()
                },
                tier: Tier::Exact,
                score: u16::MAX - 1,
            });
        }

        let mut folded = FoldedQuery::new();
        let mut matcher = DefaultMatcher::new();
        if has_filter {
            folded.set(trimmed);
            matcher.prepare(&folded);
        }
        let mut cand_buf: Vec<Candidate> = Vec::with_capacity(3);

        for (idx, b) in self.bindings.iter().enumerate() {
            let score = if has_filter {
                let k_low = format!("hyper+{}", b.key.to_ascii_lowercase());
                let l_low = b.label.to_ascii_lowercase();
                let t_low = b.target.to_ascii_lowercase();
                cand_buf.clear();
                matcher.match_batch(
                    &[k_low.as_str(), l_low.as_str(), t_low.as_str()],
                    0,
                    Pass::Exact,
                    &mut cand_buf,
                );
                let Some(best) = cand_buf.iter().map(|c| c.score).max() else {
                    continue;
                };
                best
            } else {
                u16::MAX
                    .saturating_sub(10)
                    .saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX))
            };
            rows.push(PreparedHyperRow {
                stable_id: format!("{KEY_PREFIX}{}", b.key),
                title: format!("Hyper+{} · {}", b.key, b.label),
                subtitle: b.target.clone(),
                accessory: b.kind.label().to_owned(),
                tier: Tier::Prefix,
                score,
            });
        }
        rows
    }
}

impl PluginView for HyperKeyView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let mut guard = lock(&self.cached);
        let rows = match guard.as_ref() {
            Some((cached_raw, rows)) if cached_raw == q.raw => rows,
            _ => {
                let evaluated = self.evaluate(q.raw);
                &guard.insert((q.raw.to_owned(), evaluated)).1
            }
        };
        for (idx, row) in rows.iter().enumerate() {
            out.push(Hit {
                plugin: PluginId::HYPER_KEY,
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
        let mut guard = lock(&self.cached);
        if guard
            .as_ref()
            .is_none_or(|(cached_raw, _)| cached_raw != input.raw)
        {
            let evaluated = self.evaluate(input.raw);
            *guard = Some((input.raw.to_owned(), evaluated));
        }
        let item = guard.as_ref()?.1.get(hit.slot as usize)?.clone();
        drop(guard);

        scratch.title = item.title;
        scratch.subtitle = item.subtitle;
        scratch.accessory = item.accessory;
        "hyper.key".clone_into(&mut scratch.icon_key);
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
