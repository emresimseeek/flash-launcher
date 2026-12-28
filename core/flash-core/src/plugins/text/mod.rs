//! The text plugin: transforms and counts on the core's held text input, answering in
//! [`Scope::Text`].

pub(crate) mod actions;
pub(crate) mod counts;
pub(crate) mod devtools;
pub(crate) mod sort;
pub(crate) mod title_form;
pub(crate) mod transforms;

#[cfg(test)]
mod dev_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use self::actions::{ACTIONS, ActionEntry, CopyOnlyAction, TextActionKind, TextFlags, find_action};
use self::counts::count_all;
use crate::abi::{Pick, PluginId, RecordKind, Scope, SettingKind, TextSource};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, RowAction, RowPlace, Shortcut, ShortcutKey, shortcuts_of,
};
use crate::settings::{Schema, SettingDescriptor, SyncRule};
use crate::sync::lock;
use crate::text_input::{TextInput, TextInputHolder};

/// The plugin's `[text]` settings section. Exists on every core so `flash_setting_describe`
/// always lists it.
pub const TEXT_SCHEMA: Schema = Schema {
    section: "text",
    settings: &[SettingDescriptor {
        key: "copy_fallback",
        kind: SettingKind::Bool,
        default: "false",
        doc: if cfg!(target_os = "linux") {
            "Copy the selection when an app does not share it. The copy may appear in other clipboard histories."
        } else {
            "Copy the selection when an app does not share it. The copy may appear in other clipboard histories, such as Spotlight's, and on your other Apple devices through Universal Clipboard."
        },
        check: None,
        sync: SyncRule::PLAIN,
    }],
    check: None,
};

const ALT_ENTER: Shortcut = Shortcut::primary(ShortcutKey::Enter, 0);

const TRANSFORM_SELECTION_ACTIONS: [ActionSpec; 2] = [
    ActionSpec::Fixed(
        RowAction::activate(Pick::Primary, ENTER, "Replace Text", "Replace Text")
            .names_front_app("Replace Text in {app}", "Replace Text in {app}"),
    ),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        ALT_ENTER,
        "Copy Result",
        "Copy Result",
    )),
];

const TRANSFORM_HISTORY_ACTIONS: [ActionSpec; 2] = [
    ActionSpec::Fixed(
        RowAction::activate(Pick::Primary, ENTER, "Paste", "Paste")
            .names_front_app("Paste to {app}", "Paste to {app}"),
    ),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        ALT_ENTER,
        "Copy Result",
        "Copy Result",
    )),
];

const TRANSFORM_SELECTION_NOT_EDITABLE_ACTIONS: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Result",
        "Copy Result",
    )),
    ActionSpec::Fixed(
        RowAction::activate(Pick::Alternate, ALT_ENTER, "Replace Text", "Replace Text")
            .names_front_app("Replace Text in {app}", "Replace Text in {app}"),
    ),
];

const TRANSFORM_HISTORY_NOT_EDITABLE_ACTIONS: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Result",
        "Copy Result",
    )),
    ActionSpec::Fixed(
        RowAction::activate(Pick::Alternate, ALT_ENTER, "Paste", "Paste")
            .names_front_app("Paste to {app}", "Paste to {app}"),
    ),
];

const COUNT_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Copy Count",
    "Copy Count",
))];

const COPY_JWT_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Copy Decoded JWT",
    "Copy Decoded JWT",
))];

const COPY_HASH_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Copy Hash",
    "Copy Hash",
))];

const VIEW_QR_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Show QR Code",
    "Show QR Code",
))];

#[cfg(test)]
impl crate::core::Core {
    pub(crate) fn test_text_rows_built(&self) -> usize {
        self.text.as_ref().map_or(0, |t| t.rows_built_count())
    }
}

struct BuiltRow {
    entry: &'static ActionEntry,
    title: Box<str>,
    subtitle: Box<str>,
}

#[cfg(test)]
pub(crate) fn built_titles_for_test(
    input: &TextInput,
    dev_tools: bool,
    now_ms: i64,
) -> Vec<String> {
    BuiltRows::build(input, dev_tools, false, now_ms)
        .rows
        .into_iter()
        .map(|row| row.title.into_string())
        .collect()
}

struct BuiltRows {
    generation: u64,
    generation_arg: Box<str>,
    rows: Vec<BuiltRow>,
    keys: KeySet,
}

impl BuiltRows {
    fn build(input: &TextInput, dev_tools: bool, qr_codes: bool, now_ms: i64) -> Self {
        let turkish = input.is_turkish();
        let flags = TextFlags { now_ms };
        let counts = count_all(&input.text);
        let mut rows = Vec::with_capacity(ACTIONS.len());
        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();

        for entry in ACTIONS {
            if entry.turkish_only && !turkish {
                continue;
            }
            if entry.dev_tools_only && !dev_tools {
                continue;
            }
            if entry.kind == TextActionKind::ViewQr && !qr_codes {
                continue;
            }
            let (title, subtitle) = match entry.kind {
                TextActionKind::Transform
                | TextActionKind::CopyOnly(_)
                | TextActionKind::ViewQr => {
                    let Ok(preview) = (entry.preview)(&input.text, flags) else {
                        continue;
                    };
                    (
                        entry.title.to_owned().into_boxed_str(),
                        preview.into_boxed_str(),
                    )
                }
                TextActionKind::Count(field) => {
                    let count = field.value(counts);
                    (field.title(count).into_boxed_str(), Box::from(""))
                }
            };
            builder.push_item(&title, entry.alt_names);
            rows.push(BuiltRow {
                entry,
                title,
                subtitle,
            });
        }

        Self {
            generation: input.generation,
            generation_arg: input.generation.to_string().into_boxed_str(),
            rows,
            keys: builder.build(),
        }
    }
}

/// The text plugin: transforms and counts on the held text input.
pub struct TextPlugin {
    holder: Arc<TextInputHolder>,
    enabled: bool,
    dev_tools: bool,
    qr_codes: bool,
    clock: Arc<CoreClock>,
    cache: Mutex<Option<Arc<BuiltRows>>>,
    #[cfg(test)]
    rows_built: AtomicUsize,
}

impl TextPlugin {
    /// Creates the text plugin sharing `holder` with the core and fallbacks plugin.
    #[must_use]
    pub fn new(
        holder: Arc<TextInputHolder>,
        enabled: bool,
        dev_tools: bool,
        clock: Arc<CoreClock>,
    ) -> Self {
        Self::with_features(holder, enabled, dev_tools, false, clock)
    }

    /// Creates the text plugin with explicit feature flags.
    #[must_use]
    pub fn with_features(
        holder: Arc<TextInputHolder>,
        enabled: bool,
        dev_tools: bool,
        qr_codes: bool,
        clock: Arc<CoreClock>,
    ) -> Self {
        Self {
            holder,
            enabled,
            dev_tools,
            qr_codes,
            clock,
            cache: Mutex::new(None),
            #[cfg(test)]
            rows_built: AtomicUsize::new(0),
        }
    }

    #[cfg(test)]
    pub(crate) fn rows_built_count(&self) -> usize {
        self.rows_built.load(Ordering::Relaxed)
    }

    fn built_for_current(&self) -> Option<Arc<BuiltRows>> {
        let input = self.holder.snapshot()?;
        {
            let guard = lock(&self.cache);
            if let Some(cached) = guard.as_ref()
                && cached.generation == input.generation
            {
                return Some(Arc::clone(cached));
            }
        }
        #[cfg(test)]
        self.rows_built.fetch_add(1, Ordering::Relaxed);
        let built = Arc::new(BuiltRows::build(
            &input,
            self.dev_tools,
            self.qr_codes,
            self.clock.now_ms(),
        ));
        let mut guard = lock(&self.cache);
        // Only overwrite if still newer or empty; avoids regressing under concurrent calls.
        if guard
            .as_ref()
            .is_none_or(|cached| cached.generation != input.generation)
        {
            *guard = Some(Arc::clone(&built));
        }
        Some(built)
    }
}

struct TextView {
    built: Option<Arc<BuiltRows>>,
}

impl PluginView for TextView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let Some(built) = self.built.as_deref() else {
            return;
        };
        if q.folded.is_empty() {
            let total = built.rows.len();
            for idx in 0..total {
                if out.cancelled() {
                    return;
                }
                let slot = u32::try_from(idx).unwrap_or(u32::MAX);
                // Descending score keeps table order in the sink without changing the ranking
                // rules.
                let score = u16::try_from(total.saturating_sub(idx)).unwrap_or(1);
                out.push(Hit {
                    tier: Tier::Prefix,
                    score,
                    title_len: 0,
                    key: "",
                    plugin: PluginId::TEXT,
                    slot,
                    key_index: NO_KEY,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys(&built.keys, PluginId::TEXT, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let built = self.built.as_deref()?;
        let row = built.rows.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::TextAction,
            title: &row.title,
            subtitle: &row.subtitle,
            icon_key: row.entry.icon_key,
            accessory: "",
            stable_id: row.entry.id,
            title_is_key: hit.key_index != NO_KEY
                && hit.key_index == built.keys.title_key(hit.slot),
            arg: &built.generation_arg,
        })
    }
}

impl Plugin for TextPlugin {
    fn id(&self) -> u16 {
        PluginId::TEXT
    }

    fn name(&self) -> &'static str {
        "text"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn scope(&self) -> Scope {
        Scope::Text
    }

    fn answers_in(&self, scope: Scope) -> bool {
        self.enabled && scope == Scope::Text
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::Text && self.holder.has_input()
    }

    fn learns(&self) -> bool {
        false
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&TEXT_SCHEMA)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(TextView {
            built: self.built_for_current(),
        })
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let Some(entry) = find_action(stable_id) else {
            return Err(Error::NotFound {
                what: "text action",
            });
        };
        let Ok(expected_gen) = arg.parse::<u64>() else {
            return Err(Error::NotFound { what: "text input" });
        };
        let Some(input) = self.holder.snapshot() else {
            return Err(Error::NotFound { what: "text input" });
        };
        if input.generation != expected_gen {
            return Err(Error::NotFound { what: "text input" });
        }
        if entry.turkish_only && !input.is_turkish() {
            return Err(Error::NotFound {
                what: "text action",
            });
        }
        if entry.dev_tools_only && !self.dev_tools {
            return Err(Error::NotFound {
                what: "text action",
            });
        }
        if entry.kind == TextActionKind::ViewQr && !self.qr_codes {
            return Err(Error::NotFound {
                what: "text action",
            });
        }
        let flags = TextFlags {
            now_ms: self.clock.now_ms(),
        };
        let Ok(result) = (entry.apply)(&input.text, flags) else {
            return Err(Error::NotFound {
                what: "text action",
            });
        };
        match entry.kind {
            TextActionKind::Count(_) | TextActionKind::CopyOnly(_) => Ok(Action::CopyText(result)),
            TextActionKind::ViewQr => Ok(Action::ShowQrCode(result)),
            TextActionKind::Transform => {
                let copy = if input.is_not_editable() {
                    pick == Pick::Primary
                } else {
                    pick == Pick::Alternate
                };
                if copy {
                    Ok(Action::CopyText(result))
                } else {
                    Ok(Action::PasteText(result))
                }
            }
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let Some(entry) = find_action(stable_id) else {
            return;
        };
        if entry.dev_tools_only && !self.dev_tools {
            return;
        }
        match entry.kind {
            TextActionKind::Count(_) => {
                out.extend(&COUNT_ACTIONS);
                return;
            }
            TextActionKind::CopyOnly(CopyOnlyAction::Jwt) => {
                out.extend(&COPY_JWT_ACTIONS);
                return;
            }
            TextActionKind::CopyOnly(CopyOnlyAction::Hash) => {
                out.extend(&COPY_HASH_ACTIONS);
                return;
            }
            TextActionKind::ViewQr => {
                if self.qr_codes {
                    out.extend(&VIEW_QR_ACTIONS);
                }
                return;
            }
            TextActionKind::Transform => {}
        }
        let (source, not_editable) = self
            .holder
            .snapshot()
            .map_or((TextSource::Selection, false), |input| {
                (input.source, input.is_not_editable())
            });
        let table = match (source, not_editable) {
            (TextSource::Selection, false) => &TRANSFORM_SELECTION_ACTIONS,
            (TextSource::ClipboardHistory, false) => &TRANSFORM_HISTORY_ACTIONS,
            (TextSource::Selection, true) => &TRANSFORM_SELECTION_NOT_EDITABLE_ACTIONS,
            (TextSource::ClipboardHistory, true) => &TRANSFORM_HISTORY_NOT_EDITABLE_ACTIONS,
        };
        out.extend(table);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&TRANSFORM_SELECTION_ACTIONS, out);
    }
}
