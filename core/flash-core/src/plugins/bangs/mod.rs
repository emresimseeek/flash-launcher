//! Built-in and Quicklink-overridden `!bang` search shortcuts (`PluginId::BANGS`, `RecordKind::Bang`).
//!
//! Queries without `'!'` exit [`Plugin::runs_for`] in O(n) byte-scan with zero heap allocations.

mod parse;
pub mod table;
#[cfg(test)]
mod tests;

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use flash_http::{WebTargetKind, check_web_url};
use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier, fold};

use self::parse::{
    ParsedBang, eq_ignore_ascii_case, expand_url_into, is_valid_trigger, parse_bang_query,
    starts_with_ignore_ascii_case,
};
use self::table::{BANGS, find_exact};
use crate::abi::{Pick, PluginId, QUICKLINK_OPENS_IN_FLASH, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::plugins::quicklinks::{QuicklinksPlugin, is_panel_template};
use crate::plugins::quicklinks_link::{QuicklinkLinkKind, classify_link, expand_for_kind};
use crate::plugins::quicklinks_view::QuicklinksView;
use crate::plugins::user_items::parse_id;
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace,
    SHORTCUT_MOD_SHIFT, Shortcut, ShortcutKey, shortcuts_of,
};
use crate::shortcuts::{Shortcuts, ShortcutsSnapshot};

const QL_SLOT_BIT: u32 = 0x8000_0000;
const QL_TRIGGER_PREFIX: &str = "ql:";
const MAX_AUTOCOMPLETE_HITS: usize = 24;

const SCORE_OVERRIDE_EXACT: u16 = 6000;
const SCORE_BUILTIN_EXACT: u16 = 5000;
const SCORE_OVERRIDE_AUTOCOMPLETE: u16 = 2000;
const SCORE_FEATURED_AUTOCOMPLETE: u16 = 1000;
const SCORE_PREFIX_AUTOCOMPLETE: u16 = 500;

const COPY_URL: ActionSpec = ActionSpec::Fixed(RowAction::other(
    RowActionKind::CopyUrl,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'C'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Copy URL",
));

const PLAIN_ACTIONS: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Link",
        "Open Link",
    )),
    COPY_URL,
];

const PANEL_BROWSER_FIRST: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open in Browser",
        "Open in Browser",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Open in Flash",
        "Open in Flash",
    )),
    COPY_URL,
];

const PANEL_FLASH_FIRST: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open in Flash",
        "Open in Flash",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Open in Browser",
        "Open in Browser",
    )),
    COPY_URL,
];

struct QuicklinkBang {
    trigger: Box<str>,
    ql_slot: u32,
    link_id: i64,
    explicit: bool,
}

/// `!bang` shortcut plugin answering in `Scope::Root`.
pub struct BangsPlugin {
    enabled: bool,
    allow_web_panel: bool,
    quicklinks: Option<Arc<QuicklinksPlugin>>,
    shortcuts: OnceLock<Arc<Shortcuts>>,
}

impl BangsPlugin {
    /// Creates the bangs plugin wired to optional `QuicklinksPlugin` and `Shortcuts` snapshots.
    #[must_use]
    pub(crate) fn new(
        enabled: bool,
        allow_web_panel: bool,
        quicklinks: Option<Arc<QuicklinksPlugin>>,
        shortcuts: Option<Arc<Shortcuts>>,
    ) -> Self {
        let holder = OnceLock::new();
        if let Some(sc) = shortcuts {
            let _ = holder.set(sc);
        }
        Self {
            enabled,
            allow_web_panel,
            quicklinks,
            shortcuts: holder,
        }
    }

    /// Attaches the core's shared `Shortcuts` holder before threads start.
    pub(crate) fn attach_shortcuts(&self, shortcuts: Arc<Shortcuts>) {
        let _ = self.shortcuts.set(shortcuts);
    }

    fn collect_overrides(
        quicklinks: Option<&QuicklinksView>,
        shortcuts: Option<&ShortcutsSnapshot>,
    ) -> Vec<QuicklinkBang> {
        let Some(ql) = quicklinks else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (ql_slot, link) in ql.slots_and_links() {
            let folded_name = fold(link.name.trim());
            if let Some(trig) = folded_name.strip_prefix('!')
                && is_valid_trigger(trig)
            {
                out.push(QuicklinkBang {
                    trigger: trig.into(),
                    ql_slot,
                    link_id: link.id,
                    explicit: true,
                });
            } else if !folded_name.contains(' ')
                && is_valid_trigger(&folded_name)
                && find_exact(&folded_name).is_some()
            {
                out.push(QuicklinkBang {
                    trigger: folded_name.into_boxed_str(),
                    ql_slot,
                    link_id: link.id,
                    explicit: false,
                });
            }
        }
        if let Some(sc) = shortcuts {
            for (folded_alias, stable_id) in sc.quicklink_aliases() {
                let Some(ql_slot) = ql.slot_of(stable_id) else {
                    continue;
                };
                let Some(entry) = ql.by_slot(ql_slot) else {
                    continue;
                };
                if let Some(trig) = folded_alias.strip_prefix('!')
                    && is_valid_trigger(trig)
                {
                    out.push(QuicklinkBang {
                        trigger: trig.into(),
                        ql_slot,
                        link_id: entry.link.id,
                        explicit: true,
                    });
                } else if is_valid_trigger(folded_alias) && find_exact(folded_alias).is_some() {
                    out.push(QuicklinkBang {
                        trigger: folded_alias.into(),
                        ql_slot,
                        link_id: entry.link.id,
                        explicit: false,
                    });
                }
            }
        }
        out.sort_unstable_by(|a, b| {
            a.trigger
                .cmp(&b.trigger)
                .then_with(|| b.explicit.cmp(&a.explicit))
                .then_with(|| a.link_id.cmp(&b.link_id))
        });
        out.dedup_by(|b, a| a.trigger == b.trigger);
        out
    }
}

struct BangsView {
    text_records: bool,
    home_dir: std::path::PathBuf,
    quicklinks: Option<Arc<QuicklinksView>>,
    overrides: Vec<QuicklinkBang>,
}

impl BangsView {
    fn is_overridden(&self, trigger: &str) -> bool {
        self.overrides
            .binary_search_by(|o| o.trigger.as_ref().cmp(trigger))
            .is_ok()
    }

    fn find_override(&self, trigger: &str) -> Option<(usize, &QuicklinkBang)> {
        self.overrides
            .iter()
            .enumerate()
            .find(|(_, o)| eq_ignore_ascii_case(&o.trigger, trigger))
    }

    fn push_hit<'v>(out: &mut Sink<'v>, slot: u32, key: &'v str, tier: Tier, score: u16) {
        out.push(Hit {
            tier,
            score,
            title_len: 0,
            key,
            plugin: PluginId::BANGS,
            slot,
            key_index: NO_KEY,
            pick: f64::NEG_INFINITY,
            frecency: f64::NEG_INFINITY,
            exactness: 0,
        });
    }

    fn search_exact<'v>(&'v self, trigger: &str, out: &mut Sink<'v>) {
        if let Some((idx, ov)) = self.find_override(trigger)
            && let Ok(idx_u32) = u32::try_from(idx)
        {
            Self::push_hit(
                out,
                QL_SLOT_BIT | idx_u32,
                &ov.trigger,
                Tier::Pinned,
                SCORE_OVERRIDE_EXACT,
            );
            return;
        }
        if let Some((idx, entry)) = find_exact(trigger)
            && let Ok(idx_u32) = u32::try_from(idx)
        {
            Self::push_hit(
                out,
                idx_u32,
                entry.trigger,
                Tier::Pinned,
                SCORE_BUILTIN_EXACT,
            );
        }
    }

    fn search_prefix<'v>(&'v self, prefix: &str, out: &mut Sink<'v>) {
        let mut emitted = 0usize;
        for (idx, ov) in self.overrides.iter().enumerate() {
            if out.cancelled() {
                return;
            }
            if !starts_with_ignore_ascii_case(&ov.trigger, prefix) {
                continue;
            }
            let Ok(idx_u32) = u32::try_from(idx) else {
                continue;
            };
            let is_exact = eq_ignore_ascii_case(&ov.trigger, prefix);
            let tier = if is_exact { Tier::Pinned } else { Tier::Exact };
            let score = if is_exact {
                SCORE_OVERRIDE_EXACT
            } else {
                SCORE_OVERRIDE_AUTOCOMPLETE
            };
            Self::push_hit(out, QL_SLOT_BIT | idx_u32, &ov.trigger, tier, score);
            emitted += 1;
            if emitted >= MAX_AUTOCOMPLETE_HITS {
                return;
            }
        }
        for (idx, entry) in BANGS.iter().enumerate() {
            if out.cancelled() {
                return;
            }
            if !starts_with_ignore_ascii_case(entry.trigger, prefix)
                || self.is_overridden(entry.trigger)
            {
                continue;
            }
            let Ok(idx_u32) = u32::try_from(idx) else {
                continue;
            };
            let is_exact = eq_ignore_ascii_case(entry.trigger, prefix);
            let tier = if is_exact { Tier::Pinned } else { Tier::Exact };
            let len_penalty = u16::try_from(entry.trigger.len()).unwrap_or(0);
            let base = if entry.featured {
                SCORE_FEATURED_AUTOCOMPLETE
            } else {
                SCORE_PREFIX_AUTOCOMPLETE
            };
            let score = if is_exact {
                SCORE_BUILTIN_EXACT
            } else {
                base.saturating_sub(len_penalty)
            };
            Self::push_hit(out, idx_u32, entry.trigger, tier, score);
            emitted += 1;
            if emitted >= MAX_AUTOCOMPLETE_HITS {
                break;
            }
        }
    }

    fn search_browse<'v>(&'v self, out: &mut Sink<'v>) {
        let mut emitted = 0usize;
        for (idx, ov) in self.overrides.iter().enumerate() {
            if out.cancelled() {
                return;
            }
            if !ov.explicit && !find_exact(&ov.trigger).is_some_and(|(_, e)| e.featured) {
                continue;
            }
            let Ok(idx_u32) = u32::try_from(idx) else {
                continue;
            };
            Self::push_hit(
                out,
                QL_SLOT_BIT | idx_u32,
                &ov.trigger,
                Tier::Exact,
                SCORE_OVERRIDE_AUTOCOMPLETE,
            );
            emitted += 1;
            if emitted >= MAX_AUTOCOMPLETE_HITS {
                return;
            }
        }
        for (idx, entry) in BANGS.iter().enumerate() {
            if out.cancelled() {
                return;
            }
            if !entry.featured || self.is_overridden(entry.trigger) {
                continue;
            }
            let Ok(idx_u32) = u32::try_from(idx) else {
                continue;
            };
            Self::push_hit(
                out,
                idx_u32,
                entry.trigger,
                Tier::Exact,
                SCORE_FEATURED_AUTOCOMPLETE,
            );
            emitted += 1;
            if emitted >= MAX_AUTOCOMPLETE_HITS {
                break;
            }
        }
    }
}

impl PluginView for BangsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let Some(parsed) = parse_bang_query(q.raw) else {
            return;
        };
        match parsed {
            ParsedBang::Exact { trigger, .. } => self.search_exact(trigger, out),
            ParsedBang::Prefix { prefix } => self.search_prefix(prefix, out),
            ParsedBang::Browse { .. } => self.search_browse(out),
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let query_arg = match parse_bang_query(input.raw)? {
            ParsedBang::Exact { query, .. } | ParsedBang::Browse { query } => query,
            ParsedBang::Prefix { .. } => "",
        };
        if hit.slot & QL_SLOT_BIT != 0 {
            let ov = self.overrides.get((hit.slot & !QL_SLOT_BIT) as usize)?;
            let ql = self.quicklinks.as_ref()?;
            let entry = ql.by_slot(ov.ql_slot)?;
            scratch.accessory.push('!');
            scratch.accessory.push_str(&ov.trigger);
            let _ = write!(scratch.stable_id, "{QL_TRIGGER_PREFIX}{}", entry.link.id);
            let link_kind = classify_link(&entry.link.url_template, self.text_records)
                .unwrap_or(QuicklinkLinkKind::Url);
            let target = expand_for_kind(
                &entry.link.url_template,
                query_arg,
                link_kind,
                &self.home_dir,
            );
            scratch.icon_key.push_str(&target);
            if query_arg.is_empty() {
                scratch.subtitle.push_str(&entry.link.url_template);
            } else {
                scratch.subtitle.push_str(&target);
            }
            scratch.arg.push_str(query_arg);
            let RowScratch {
                subtitle,
                icon_key,
                accessory,
                stable_id,
                arg,
                ..
            } = scratch;
            return Some(Row {
                kind: RecordKind::Bang,
                title: &entry.link.name,
                subtitle,
                icon_key,
                accessory,
                stable_id,
                title_is_key: false,
                arg,
            });
        }
        let entry = BANGS.get(hit.slot as usize)?;
        scratch.accessory.push('!');
        scratch.accessory.push_str(entry.trigger);
        expand_url_into(entry.url_template, query_arg, &mut scratch.icon_key);
        scratch.arg.push_str(&scratch.icon_key);
        let RowScratch {
            icon_key,
            accessory,
            arg,
            ..
        } = scratch;
        let icon_key: &'a str = icon_key;
        let subtitle: &'a str = if query_arg.is_empty() {
            entry.url_template
        } else {
            icon_key
        };
        Some(Row {
            kind: RecordKind::Bang,
            title: entry.title,
            subtitle,
            icon_key,
            accessory,
            stable_id: entry.trigger,
            title_is_key: false,
            arg,
        })
    }
}

impl Plugin for BangsPlugin {
    fn id(&self) -> u16 {
        PluginId::BANGS
    }

    fn name(&self) -> &'static str {
        "bangs"
    }

    fn learns(&self) -> bool {
        false
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        scope == Scope::Root && self.enabled && folded.text().as_bytes().contains(&b'!')
    }

    fn view(&self) -> Arc<dyn PluginView> {
        let ql = self.quicklinks.as_ref().map(|q| q.snapshot());
        let sc = self.shortcuts.get().map(|s| s.snapshot());
        let overrides = Self::collect_overrides(ql.as_deref(), sc.as_deref());
        Arc::new(BangsView {
            text_records: self
                .quicklinks
                .as_ref()
                .is_some_and(|q| q.text_records_enabled()),
            home_dir: self
                .quicklinks
                .as_ref()
                .and_then(|q| q.home_dir().map(std::path::Path::to_path_buf))
                .unwrap_or_default(),
            quicklinks: ql,
            overrides,
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if let Some(id_str) = stable_id.strip_prefix(QL_TRIGGER_PREFIX)
            && let Some(ql) = &self.quicklinks
        {
            let snap = ql.snapshot();
            if let Some(entry) = parse_id(id_str).and_then(|id| snap.by_id(id)) {
                if self.allow_web_panel
                    && entry.link.open_with.is_empty()
                    && is_panel_template(&entry.link.url_template)
                {
                    let table = if entry.link.opens_in == QUICKLINK_OPENS_IN_FLASH {
                        &PANEL_FLASH_FIRST
                    } else {
                        &PANEL_BROWSER_FIRST
                    };
                    out.extend(table);
                    return;
                }
                out.extend(&PLAIN_ACTIONS);
                return;
            }
        }
        if self.allow_web_panel {
            out.extend(&PANEL_BROWSER_FIRST);
        } else {
            out.extend(&PLAIN_ACTIONS);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        if self.allow_web_panel {
            shortcuts_of(&PANEL_BROWSER_FIRST, out);
        } else {
            shortcuts_of(&PLAIN_ACTIONS, out);
        }
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if let Some(id_str) = stable_id.strip_prefix(QL_TRIGGER_PREFIX) {
            let ql = self
                .quicklinks
                .as_ref()
                .ok_or(Error::NotFound { what: "quicklink" })?;
            let view = ql.snapshot();
            let entry = parse_id(id_str)
                .and_then(|id| view.by_id(id))
                .ok_or(Error::NotFound { what: "quicklink" })?;
            return Ok(ql.activate_entry(
                entry.link.id,
                &entry.link.url_template,
                &entry.link.open_with,
                entry.link.opens_in,
                entry.link.prefer_existing_tab,
                arg,
                pick,
            ));
        }
        let (_, entry) = find_exact(stable_id).ok_or(Error::NotFound { what: "bang" })?;
        let url = if !arg.is_empty() && arg.starts_with("https://") {
            arg.to_owned()
        } else {
            let mut out = String::new();
            expand_url_into(entry.url_template, "", &mut out);
            out
        };
        if pick == Pick::Alternate
            && self.allow_web_panel
            && check_web_url(&url).target == WebTargetKind::Panel
        {
            return Ok(Action::OpenWebPanel(url));
        }
        Ok(Action::OpenUrl(url))
    }
}
