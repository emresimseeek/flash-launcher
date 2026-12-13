//! Snippets: named texts with a typed keyword. Typing the keyword
//! anywhere expands it at once; in root search a snippet is found by name or keyword and pasted.
//!
//! The rows live in SQLite and are mirrored here. A write is committed by the writer thread before
//! the new view is published, so an error always means nothing changed.
//!
//! The key path (`KeyTyped`) takes one arc-swap load and the key-state mutex, which nothing else
//! ever locks. It allocates nothing: the expansion text is the stored `Arc<str>`, pinned until
//! the next key. Keys, keywords, names, texts and ids are never logged.

mod date;
mod sync;
pub mod template;
mod template_parse;
#[cfg(test)]
mod template_tests;
#[cfg(test)]
mod tests;
mod view;

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{ExpansionMode, KeyWindow, check_keyword};
use flash_store::{SnippetRow, WriteOp};

use crate::abi::{ExpandMode, Pick, PluginId, Scope, SettingKind};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Expansion, Plugin, PluginEvent, PluginView, Reply};
use crate::plugins::PREVIEW_CHARS;
use crate::plugins::user_items::{self, IdCounter, parse_id};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, RowAction, RowPlace, Shortcut, shortcuts_of,
};
use crate::settings::{Schema, SettingDescriptor, SyncRule, Table, Value};
use crate::tags::normalize_tags;

pub use self::date::{
    DATE_WORDS_LINE_COUNT, MAX_DATE_WORD_LINE_BYTES, MAX_DATE_WORDS_BYTES, MAX_UTC_OFFSET_S,
};
pub use self::template::{
    ARGUMENT_FLAG_REQUIRED, ArgumentSpec, MAX_ARGUMENT_NAME_BYTES, MAX_ARGUMENT_OPTION_BYTES,
    MAX_ARGUMENT_OPTIONS, MAX_ARGUMENT_VALUE_BYTES, MAX_ARGUMENTS, MAX_CLIPBOARD_OFFSET,
    MAX_CURSOR_TAIL_SCALARS, MAX_PLACEHOLDER_BYTES, MAX_RENDERED_BYTES, MIN_ARGUMENT_OPTIONS,
    RenderedSnippet, SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED, SNIPPET_RENDER_FLAGS_KNOWN,
    SnippetRenderRequest,
};
pub use self::view::SnippetsView;
use self::view::{Item, ScopedSnippetsView};

/// Longest name in UTF-8 bytes, after trimming: keeps row titles compact.
pub const MAX_NAME_BYTES: usize = user_items::MAX_NAME_BYTES;
/// Longest keyword in UTF-8 bytes; 64 scalars of 4 bytes fit exactly.
pub const MAX_KEYWORD_BYTES: usize = 256;
/// Longest text in UTF-8 bytes: caps expansion payloads and SQLite rows.
pub const MAX_TEXT_BYTES: usize = 65_536;
/// Most snippets one user may keep: keeps trie rebuilds and root searches instantaneous.
pub const MAX_SNIPPETS: usize = 10_000;
pub use flash_search::DEFAULT_PASTE_THRESHOLD;
use flash_search::pastes;
/// Highest `paste_threshold`: one above the most scalars a text can hold, so the top value types
/// every text without a line break or tab.
pub const MAX_PASTE_THRESHOLD: i64 = 65_537;
/// Default of `[snippets] expand`: keyword expansion is enabled out of the box.
pub const DEFAULT_EXPAND: bool = true;

// How item keys name a snippet: `snippets:<id>`.
const KEY_PREFIX: &str = "snippets:";
const NO_ID_LEFT: &str = "no snippet id left";
const PASTE_THRESHOLD_KEY: &str = "paste_threshold";
const EXPAND_KEY: &str = "expand";
const EXPANSION_KEY: &str = "expansion";
const WITHIN_WORDS_KEY: &str = "within_words";

/// Default `[snippets] expansion` value.
pub const DEFAULT_EXPANSION: &str = "immediately";
/// Default `[snippets] within_words` value.
pub const DEFAULT_WITHIN_WORDS: bool = true;

/// The snippets plugin's `[snippets]` section.
pub static SNIPPETS_SCHEMA: Schema = Schema {
    section: "snippets",
    settings: &[
        SettingDescriptor {
            key: PASTE_THRESHOLD_KEY,
            kind: SettingKind::Integer,
            default: "100",
            doc: "Snippets with at least this many characters are pasted instead of typed; snippets with a line break or tab are always pasted.",
            check: Some(check_threshold),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: EXPAND_KEY,
            kind: SettingKind::Bool,
            default: "true",
            doc: "Expand snippet keywords as you type. When off, snippets stay searchable and pasteable from the panel, and Flash does not watch the keyboard.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: EXPANSION_KEY,
            kind: SettingKind::String,
            default: "\"immediately\"",
            doc: "When a typed keyword expands: at once, or at the next space or punctuation mark, which is kept or removed.",
            check: Some(check_expansion_mode),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: WITHIN_WORDS_KEY,
            kind: SettingKind::Bool,
            default: "true",
            doc: "Expand a keyword typed inside a longer word. When off, a keyword expands only after a space, punctuation or the start of a line.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

fn check_threshold(value: &Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(1..=MAX_PASTE_THRESHOLD) => Ok(()),
        _ => Err("must be between 1 and 65537"),
    }
}

fn check_expansion_mode(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some("immediately" | "after_delimiter_keep" | "after_delimiter_discard") => Ok(()),
        _ => {
            Err("must be \"immediately\", \"after_delimiter_keep\", or \"after_delimiter_discard\"")
        }
    }
}

fn parse_expansion_mode(raw: &str) -> ExpansionMode {
    match raw {
        "after_delimiter_keep" => ExpansionMode::AfterDelimiterKeep,
        "after_delimiter_discard" => ExpansionMode::AfterDelimiterDiscard,
        _ => ExpansionMode::Immediately,
    }
}

const fn expansion_mode_to_u8(mode: ExpansionMode) -> u8 {
    match mode {
        ExpansionMode::Immediately => 0,
        ExpansionMode::AfterDelimiterKeep => 1,
        ExpansionMode::AfterDelimiterDiscard => 2,
    }
}

const fn expansion_mode_from_u8(v: u8) -> ExpansionMode {
    match v {
        1 => ExpansionMode::AfterDelimiterKeep,
        2 => ExpansionMode::AfterDelimiterDiscard,
        _ => ExpansionMode::Immediately,
    }
}

/// Input for adding or updating a snippet through `Core::put_snippet`.
#[derive(Debug, Clone, Copy)]
pub struct SnippetInput<'a> {
    /// `0` adds a new snippet; any other id updates that snippet.
    pub id: i64,
    /// Display name, trimmed.
    pub name: &'a str,
    /// Typed trigger; may be empty for a keyword-less snippet.
    pub keyword: &'a str,
    /// Expansion text.
    pub text: &'a str,
    /// LF-joined tags; may be empty.
    pub tags: &'a str,
}

/// One snippet as the bridge lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    /// Never reused.
    pub id: i64,
    /// What the user calls it.
    pub name: String,
    /// The typed trigger; empty for a keyword-less snippet.
    pub keyword: String,
    /// The expansion text.
    pub text: String,
    /// LF-joined tags; empty when none.
    pub tags: String,
    /// True when its keyword conflicts with an older snippet's: listed and searchable,
    /// but it never expands. Never true for a keyword-less snippet.
    pub is_disabled: bool,
}

/// Checks a keyword: the matcher's shape rules and at most [`MAX_KEYWORD_BYTES`] bytes.
pub fn check_keyword_field(keyword: &str) -> Result<(), Error> {
    if keyword.len() > MAX_KEYWORD_BYTES || check_keyword(keyword).is_err() {
        return Err(Error::InvalidArgument {
            what: "snippet keyword",
        });
    }
    Ok(())
}

/// Checks a text: non-empty, at most [`MAX_TEXT_BYTES`] bytes, control chars only `\n`, `\r` and
/// `\t`.
pub fn check_text(text: &str) -> Result<(), Error> {
    if text.is_empty()
        || text.len() > MAX_TEXT_BYTES
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Error::InvalidArgument {
            what: "snippet text",
        });
    }
    Ok(())
}

// The first line with a non-space char, trimmed and cut at 200 chars, as a byte range of the
// text, so a preview is never a second copy. A range cannot fold a control char
// into a space as the clip preview does, so a lone '\r' ends the line and the range stops at the
// first tab: a one-line subtitle never shows either.
fn preview(text: &str) -> Range<usize> {
    let mut at = 0;
    for line in text.split_inclusive(['\n', '\r']) {
        let start = at;
        at += line.len();
        let body = line.trim_end_matches(['\n', '\r']);
        let trimmed = body.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lead = body.len() - body.trim_start().len();
        let begin = start + lead;
        // Never empty: `trimmed` starts with a non-space char.
        let trimmed = trimmed.split('\t').next().unwrap_or(trimmed);
        let cut = trimmed
            .char_indices()
            .nth(PREVIEW_CHARS)
            .map_or(trimmed.len(), |(i, _)| i);
        let end = begin + trimmed.get(..cut).map_or(0, |t| t.trim_end().len());
        return begin..end;
    }
    0..0
}

// The key stream's own state: nothing but the key path ever locks it.
#[derive(Default)]
struct KeyState {
    window: KeyWindow,
    // The text of the last expansion, kept alive until the next key.
    pinned: Option<Arc<str>>,
}

pub(in crate::plugins::snippets) fn put_op(item: &Item) -> WriteOp {
    WriteOp::SnippetPut {
        id: item.id,
        name: item.name.clone(),
        keyword: item.keyword.clone(),
        text: item.text.to_string(),
        tags: item.tags.clone(),
        sync_id: item.sync_id.clone(),
    }
}

/// Feature flags passed to [`SnippetsPlugin::with_features`].
#[derive(Debug, Clone, Copy, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent ABI feature flags"
)]
pub struct SnippetsFeatures {
    /// Enable template placeholder expansion and rendering.
    pub snippet_templates: bool,
    /// Enable the Search Snippets scope.
    pub text_records: bool,
    /// Enable `[snippets] expansion` and `within_words` settings.
    pub expansion_modes: bool,
    /// Enable `{argument}` placeholders in snippets.
    pub arguments: bool,
}

/// The snippets plugin.
pub struct SnippetsPlugin {
    // Readers load lock-free; a write builds a new view and swaps it in after its commit.
    current: ArcSwap<SnippetsView>,
    // The next id, and the write lock: held across validate, commit and publish.
    pub(crate) ids: IdCounter,
    keys: Mutex<KeyState>,
    // Read on every expansion, so it is an atomic and never the settings lock.
    paste_threshold: AtomicU32,
    // Read on every key: one relaxed load, so the switch costs the key path nothing measurable.
    is_expanding: AtomicBool,
    // Expansion mode (0=Immediately, 1=AfterDelimiterKeep, 2=AfterDelimiterDiscard).
    expansion_mode: AtomicU8,
    // Whether keywords expand inside longer words.
    within_words: AtomicBool,
    features: SnippetsFeatures,
    sync_random: std::sync::OnceLock<Arc<crate::devtools::random::RandomStream>>,
}

impl Default for SnippetsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl SnippetsPlugin {
    /// No snippets; the next id is 1.
    #[must_use]
    pub fn new() -> Self {
        Self::with_features(SnippetsFeatures::default())
    }

    /// Creates the plugin with template placeholder expansion/picks enabled when
    /// `snippet_templates` is true.
    #[must_use]
    pub fn with_templates(snippet_templates: bool) -> Self {
        Self::with_features(SnippetsFeatures {
            snippet_templates,
            ..SnippetsFeatures::default()
        })
    }

    /// Creates the plugin with the given opt-in feature bits.
    #[must_use]
    pub fn with_features(features: SnippetsFeatures) -> Self {
        Self {
            current: ArcSwap::from_pointee(SnippetsView::build_with(
                Vec::new(),
                ExpansionMode::Immediately,
                features.arguments,
            )),
            ids: IdCounter::new(),
            keys: Mutex::new(KeyState::default()),
            paste_threshold: AtomicU32::new(DEFAULT_PASTE_THRESHOLD),
            is_expanding: AtomicBool::new(DEFAULT_EXPAND),
            expansion_mode: AtomicU8::new(expansion_mode_to_u8(ExpansionMode::Immediately)),
            within_words: AtomicBool::new(DEFAULT_WITHIN_WORDS),
            features,
            sync_random: std::sync::OnceLock::new(),
        }
    }

    /// Attaches the core's random stream so newly added snippets receive a 128-bit `sync_id`.
    pub(crate) fn set_sync_random(&self, random: Arc<crate::devtools::random::RandomStream>) {
        let _ = self.sync_random.set(random);
    }

    fn next_sync_id(&self) -> Option<String> {
        self.sync_random
            .get()
            .map(|r| crate::sync_engine::ids::next_record_id(r))
    }

    /// Current effective expansion mode.
    #[must_use]
    pub(crate) fn current_expansion_mode(&self) -> ExpansionMode {
        expansion_mode_from_u8(self.expansion_mode.load(Ordering::Relaxed))
    }

    /// Returns the stored text of the oldest (lowest id) snippet whose name equals `name`.
    pub(crate) fn snippet_text_by_name(&self, name: &str) -> Option<Arc<str>> {
        let view = self.current.load();
        view.entries
            .iter()
            .find(|e| e.item.name == name)
            .map(|e| Arc::clone(&e.item.text))
    }

    /// Returns the argument specifications of snippet `id`, or `NotFound`.
    pub(crate) fn item_arguments(&self, id: i64) -> Result<Vec<ArgumentSpec>, Error> {
        let view = self.current.load();
        let entry = view
            .index_of(id)
            .and_then(|i| view.entries.get(i))
            .ok_or(Error::NotFound { what: "snippet" })?;
        Ok(entry.arguments.clone())
    }

    /// Current `[snippets] paste_threshold`.
    pub(crate) fn paste_threshold(&self) -> u32 {
        self.paste_threshold.load(Ordering::Relaxed)
    }

    /// The rows loaded at start-up or after a backup restore. Returns how many are disabled by a
    /// conflicting older keyword, so the core can log the count.
    pub(crate) fn load(&self, rows: Vec<SnippetRow>, next_id: i64) -> usize {
        let items = rows
            .into_iter()
            .map(|r| Item {
                id: r.id,
                name: r.name,
                keyword: r.keyword,
                text: Arc::from(r.text),
                tags: r.tags,
                sync_id: r.sync_id,
            })
            .collect();
        let mode = self.current_expansion_mode();
        let view = SnippetsView::build_with(items, mode, self.features.arguments);
        let disabled = view.disabled_count();
        self.current.store(Arc::new(view));
        self.ids.store_loaded(next_id);
        disabled
    }

    /// Applies the effective `[snippets]` values: the start-up delivery and every change.
    pub(crate) fn apply_settings(&self, values: &Table) {
        let threshold = values
            .get(PASTE_THRESHOLD_KEY)
            .and_then(Value::as_integer)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(DEFAULT_PASTE_THRESHOLD);
        self.paste_threshold.store(threshold, Ordering::Relaxed);
        let expand = values
            .get(EXPAND_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(DEFAULT_EXPAND);
        self.is_expanding.store(expand, Ordering::Relaxed);
        if self.features.expansion_modes {
            let new_mode = values
                .get(EXPANSION_KEY)
                .and_then(Value::as_str)
                .map_or(ExpansionMode::Immediately, parse_expansion_mode);
            let within = values
                .get(WITHIN_WORDS_KEY)
                .and_then(Value::as_bool)
                .unwrap_or(DEFAULT_WITHIN_WORDS);
            self.within_words.store(within, Ordering::Relaxed);
            let prev = expansion_mode_from_u8(
                self.expansion_mode
                    .swap(expansion_mode_to_u8(new_mode), Ordering::Relaxed),
            );
            if prev.is_after_delimiter() != new_mode.is_after_delimiter() {
                let _guard = self.ids.lock();
                let current = self.current.load_full();
                let items: Vec<Item> = current.items().collect();
                let rebuilt = SnippetsView::build_with(items, new_mode, self.features.arguments);
                self.current.store(Arc::new(rebuilt));
            }
        }
    }

    /// Every snippet in id order.
    #[must_use]
    pub fn list(&self) -> Vec<Snippet> {
        self.current.load().list()
    }

    /// Adds or updates a snippet through [`SnippetInput`]; allows an empty keyword and tags.
    pub(crate) fn put<'k>(
        &self,
        input: SnippetInput<'_>,
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<i64, Error> {
        let name = user_items::check_name(input.name, "snippet name")?;
        if !input.keyword.is_empty() {
            check_keyword_field(input.keyword)?;
        }
        check_text(input.text)?;
        let tags = normalize_tags(input.tags, "snippet tags")?;
        let mode = self.current_expansion_mode();
        if input.id == 0 {
            let mut next = self.ids.lock();
            let current = self.current.load_full();
            if current.entries.len() >= MAX_SNIPPETS {
                return Err(Error::InvalidArgument {
                    what: "too many snippets",
                });
            }
            let id = (*next).max(user_items::id_floor(named, KEY_PREFIX, NO_ID_LEFT)?);
            let after = user_items::next_after(id, NO_ID_LEFT)?;
            let item = Item {
                id,
                name: name.to_owned(),
                keyword: input.keyword.to_owned(),
                text: Arc::from(input.text),
                tags,
                sync_id: self.next_sync_id(),
            };
            let op = put_op(&item);
            let mut items: Vec<Item> = current.items().collect();
            items.push(item);
            let candidate = SnippetsView::build_with(items, mode, self.features.arguments);
            if !input.keyword.is_empty()
                && candidate
                    .keywords
                    .is_conflicted(candidate.entries.len() - 1)
            {
                return Err(Error::InvalidArgument {
                    what: "snippet keyword",
                });
            }
            commit(vec![op])?;
            self.current.store(Arc::new(candidate));
            *next = after;
            Ok(id)
        } else {
            let _next = self.ids.lock();
            let current = self.current.load_full();
            let index = current
                .index_of(input.id)
                .ok_or(Error::NotFound { what: "snippet" })?;
            let keyword_changed = current.entries[index].item.keyword != input.keyword;
            let existing_sync_id = current.entries[index].item.sync_id.clone();
            let updated = Item {
                id: input.id,
                name: name.to_owned(),
                keyword: input.keyword.to_owned(),
                text: Arc::from(input.text),
                tags,
                sync_id: existing_sync_id,
            };
            let op = put_op(&updated);
            let items = current
                .items()
                .map(|item| {
                    if item.id == input.id {
                        updated.clone()
                    } else {
                        item
                    }
                })
                .collect();
            let candidate = SnippetsView::build_with(items, mode, self.features.arguments);
            if keyword_changed
                && !input.keyword.is_empty()
                && candidate.keywords.is_conflicted(index)
            {
                return Err(Error::InvalidArgument {
                    what: "snippet keyword",
                });
            }
            commit(vec![op])?;
            self.current.store(Arc::new(candidate));
            Ok(input.id)
        }
    }

    /// Adds a snippet and returns its id (legacy path: empty keyword refused).
    pub(crate) fn add<'k>(
        &self,
        name: &str,
        keyword: &str,
        text: &str,
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<i64, Error> {
        check_keyword_field(keyword)?;
        self.put(
            SnippetInput {
                id: 0,
                name,
                keyword,
                text,
                tags: "",
            },
            named,
            commit,
        )
    }

    /// Replaces snippet `id`'s fields (legacy path: empty keyword refused, existing tags kept).
    pub(crate) fn update(
        &self,
        id: i64,
        name: &str,
        keyword: &str,
        text: &str,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let name = user_items::check_name(name, "snippet name")?;
        check_keyword_field(keyword)?;
        check_text(text)?;
        let _next = self.ids.lock();
        let current = self.current.load_full();
        let index = current
            .index_of(id)
            .ok_or(Error::NotFound { what: "snippet" })?;
        let keyword_changed = current.entries[index].item.keyword != keyword;
        let existing_tags = current.entries[index].item.tags.clone();
        let existing_sync_id = current.entries[index].item.sync_id.clone();
        let updated = Item {
            id,
            name: name.to_owned(),
            keyword: keyword.to_owned(),
            text: Arc::from(text),
            tags: existing_tags,
            sync_id: existing_sync_id,
        };
        let op = put_op(&updated);
        let items = current
            .items()
            .map(|item| if item.id == id { updated.clone() } else { item })
            .collect();
        let mode = self.current_expansion_mode();
        let candidate = SnippetsView::build_with(items, mode, self.features.arguments);
        if keyword_changed && candidate.keywords.is_conflicted(index) {
            return Err(Error::InvalidArgument {
                what: "snippet keyword",
            });
        }
        commit(vec![op])?;
        self.current.store(Arc::new(candidate));
        Ok(())
    }

    /// Appends multiple pre-validated snippets in one writer commit (used by import apply).
    pub(crate) fn add_batch<'k>(
        &self,
        batch: Vec<(String, String, String, String)>,
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if batch.is_empty() {
            return Ok(());
        }
        let mut next = self.ids.lock();
        let current = self.current.load_full();
        let floor = user_items::id_floor(named, KEY_PREFIX, NO_ID_LEFT)?;
        let mut id = (*next).max(floor);
        let mut ops = Vec::with_capacity(batch.len());
        let mut items: Vec<Item> = current.items().collect();
        for (name, keyword, text, tags) in batch {
            let after = user_items::next_after(id, NO_ID_LEFT)?;
            let item = Item {
                id,
                name,
                keyword,
                text: Arc::from(text),
                tags,
                sync_id: self.next_sync_id(),
            };
            ops.push(put_op(&item));
            items.push(item);
            id = after;
        }
        let mode = self.current_expansion_mode();
        let candidate = SnippetsView::build_with(items, mode, self.features.arguments);
        commit(ops)?;
        self.current.store(Arc::new(candidate));
        *next = id;
        Ok(())
    }

    /// Removes snippet `id`; the id is never handed out again. The core then cleans its aliases
    /// and hotkey.
    pub(crate) fn remove(
        &self,
        id: i64,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let _next = self.ids.lock();
        let current = self.current.load_full();
        current
            .index_of(id)
            .ok_or(Error::NotFound { what: "snippet" })?;
        commit(vec![WriteOp::SnippetDelete { id }])?;
        let items = current.items().filter(|i| i.id != id).collect();
        let mode = self.current_expansion_mode();
        self.current.store(Arc::new(SnippetsView::build_with(
            items,
            mode,
            self.features.arguments,
        )));
        Ok(())
    }

    // The key path. No allocation: the `Arc` clones are reference counts
    // of text allocated when the view was built.
    fn key_typed(&self, key: flash_search::Key) -> Reply {
        let mut state = match self.keys.lock() {
            Ok(state) => state,
            Err(poisoned) => {
                // A panic left the window in an unknown state; a reset can only miss one
                // expansion, never fire a wrong one.
                let mut state = poisoned.into_inner();
                state.window.reset();
                self.keys.clear_poison();
                state
            }
        };
        // Ends the validity of the previous expansion's text.
        state.pinned = None;
        // Off: the window is wiped on every key and stays empty, so keys typed while off can
        // never complete a keyword once it is on again, and a stray key path cannot expand.
        if !self.is_expanding.load(Ordering::Relaxed) {
            state.window.reset();
            return Reply::None;
        }
        let exp_mode = self.current_expansion_mode();
        let within_words = self.within_words.load(Ordering::Relaxed);
        let view = self.current.load();
        let Some(fired) = state
            .window
            .key_with_mode(&view.keywords, key, exp_mode, within_words)
        else {
            return Reply::None;
        };
        let Some(entry) = view.entries.get(fired.index as usize) else {
            return Reply::None;
        };
        let keep_char = if exp_mode == ExpansionMode::AfterDelimiterKeep {
            match key {
                flash_search::Key::Char(c) => Some(c),
                _ => None,
            }
        } else {
            None
        };
        if self.features.snippet_templates && self.features.arguments && !entry.arguments.is_empty()
        {
            state.window.arm_template_echo(fired.erase);
            state.pinned = Some(Arc::clone(&entry.stable_id));
            return if keep_char.is_some() {
                Reply::ExpandArgumentsThenKey {
                    erase: fired.erase,
                    snippet_id: Arc::clone(&entry.stable_id),
                }
            } else {
                Reply::ExpandArguments {
                    erase: fired.erase,
                    snippet_id: Arc::clone(&entry.stable_id),
                }
            };
        }
        if self.features.snippet_templates && entry.is_template {
            state.window.arm_template_echo(fired.erase);
            state.pinned = Some(Arc::clone(&entry.item.text));
            return if keep_char.is_some() {
                Reply::ExpandTemplateThenKey {
                    erase: fired.erase,
                    text: Arc::clone(&entry.item.text),
                }
            } else {
                Reply::ExpandTemplate {
                    erase: fired.erase,
                    text: Arc::clone(&entry.item.text),
                }
            };
        }
        let mode = if pastes(entry.paste, self.paste_threshold.load(Ordering::Relaxed)) {
            ExpandMode::Paste
        } else {
            ExpandMode::Type
        };
        let typed = (mode == ExpandMode::Type).then(|| Arc::clone(&entry.item.text));
        state
            .window
            .arm_echo_with_tail(fired.erase, typed, keep_char);
        state.pinned = Some(Arc::clone(&entry.item.text));
        let expansion = Expansion {
            erase: fired.erase,
            text: Arc::clone(&entry.item.text),
            mode,
        };
        if keep_char.is_some() {
            Reply::ExpandThenKey(expansion)
        } else {
            Reply::Expand(expansion)
        }
    }
}

pub(crate) const ACTIONS: &[ActionSpec] = &[ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Paste Snippet",
    "Paste Snippet",
))];

impl Plugin for SnippetsPlugin {
    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend(ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(ACTIONS, out);
    }

    fn id(&self) -> u16 {
        PluginId::SNIPPETS
    }

    fn name(&self) -> &'static str {
        "snippets"
    }

    fn source_title(&self) -> Option<&'static str> {
        Some("Snippets")
    }

    fn linkable(&self) -> bool {
        true
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::Root || (self.features.text_records && scope == Scope::Snippets)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.current.load_full()
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        if scope == Scope::Snippets {
            return Arc::new(ScopedSnippetsView {
                inner: self.current.load_full(),
                tag: (!tag.is_empty()).then(|| tag.into()),
            });
        }
        self.current.load_full()
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&SNIPPETS_SCHEMA)
    }

    fn hears_keys(&self) -> bool {
        true
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::KeyTyped(key) => Ok(self.key_typed(*key)),
            PluginEvent::SettingsChanged { section, values }
                if *section == SNIPPETS_SCHEMA.section =>
            {
                self.apply_settings(values);
                // The threshold only matters for the next expansion, never for a shown row.
                Ok(Reply::None)
            }
            PluginEvent::AppsSync(_)
            | PluginEvent::AppsChanged { .. }
            | PluginEvent::ClipboardChanged(_)
            | PluginEvent::SettingsChanged { .. } => Ok(Reply::None),
        }
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        let _ = arg;
        if matches!(
            pick,
            Pick::PlainText
                | Pick::PasteRtf
                | Pick::PasteHtml
                | Pick::PasteHtmlSource
                | Pick::PastePaths
                | Pick::ImageText
        ) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let view = self.current.load();
        let entry = parse_id(stable_id)
            .and_then(|id| view.index_of(id))
            .and_then(|i| view.entries.get(i))
            .ok_or(Error::NotFound { what: "snippet" })?;
        // Disabled snippets still paste by name: only their keyword is off.
        let text = entry.item.text.to_string();
        if self.features.snippet_templates && entry.is_template {
            return Ok(if pick == Pick::Alternate {
                Action::CopySnippet(text)
            } else {
                Action::PasteSnippet(text)
            });
        }
        Ok(if pick == Pick::Alternate {
            Action::CopyText(text)
        } else {
            Action::PasteText(text)
        })
    }
}
