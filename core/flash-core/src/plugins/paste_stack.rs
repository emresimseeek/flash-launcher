//! Paste Stack plugin (`Scope::PasteStack`, `PluginId::PASTE_STACK`).
//!
//! RAM-only FIFO / LIFO queue of text entries. Users queue entries from Clipboard History
//! (`Add to Paste Stack` row action) and pop them sequentially via the `Paste Next from Stack`
//! root command or directly inside the `Paste Stack` scope.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use flash_search::{
    Candidate, DefaultMatcher, FoldedQuery, Hit, Matcher, NO_KEY, Pass, Query, Sink, Tier,
};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowPlace, Shortcut,
};
use crate::search::Shared;
use crate::sync::lock;

/// Maximum items retained in the RAM-only paste stack.
pub const MAX_PASTE_STACK_ITEMS: usize = 200;

/// Maximum characters shown in one preview line.
const PREVIEW_MAX_CHARS: usize = 120;

const ACT_PASTE_NEXT: &str = "act:paste_next";
const ACT_TOGGLE_ORDER: &str = "act:toggle_order";
const ACT_CLEAR: &str = "act:clear";
const ITEM_PREFIX: &str = "item:";

const PASTE_NEXT_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Paste Next",
    "Paste Next",
)];

const TOGGLE_ORDER_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Toggle FIFO / LIFO",
    "Toggle FIFO / LIFO",
)];

const CLEAR_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Clear Paste Stack",
    "Clear Paste Stack",
)
.with_flags(ROW_ACTION_FLAG_DESTRUCTIVE)];

const ITEM_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Paste & Pop", "Paste & Pop"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Copy", "Copy"),
    RowAction::activate_unkeyed(Pick::Action3, "Remove from Stack", "Remove from Stack")
        .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE),
];

/// Popping order for the paste stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PasteStackOrder {
    /// First-In, First-Out: oldest queued entry is pasted first.
    #[default]
    Fifo,
    /// Last-In, First-Out: newest queued entry is pasted first.
    Lifo,
}

impl PasteStackOrder {
    /// Human-readable label for subtitles and toasts.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fifo => "FIFO (Oldest First)",
            Self::Lifo => "LIFO (Newest First)",
        }
    }

    /// Short badge for row accessories.
    #[must_use]
    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::Fifo => "FIFO",
            Self::Lifo => "LIFO",
        }
    }

    /// Returns the opposite order.
    #[must_use]
    pub const fn flipped(self) -> Self {
        match self {
            Self::Fifo => Self::Lifo,
            Self::Lifo => Self::Fifo,
        }
    }
}

/// One queued entry in the RAM-only paste stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteStackItem {
    /// Monotonic id unique within the process lifetime.
    pub id: u64,
    /// Full text payload to paste when popped.
    pub text: String,
    /// Single-line display preview for launcher rows.
    pub preview: String,
}

#[derive(Debug, Default)]
struct PasteStackInner {
    order: PasteStackOrder,
    next_id: u64,
    items: VecDeque<PasteStackItem>,
}

/// Shared RAM-only paste stack state accessed by [`PasteStackPlugin`], [`crate::plugins::clipboard::ClipboardPlugin`],
/// and [`crate::plugins::commands::CommandsPlugin`].
pub struct PasteStackState {
    inner: Mutex<PasteStackInner>,
    search: Arc<Shared>,
}

impl std::fmt::Debug for PasteStackState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = lock(&self.inner);
        f.debug_struct("PasteStackState")
            .field("order", &inner.order)
            .field("len", &inner.items.len())
            .finish_non_exhaustive()
    }
}

impl PasteStackState {
    /// Creates an empty RAM-only paste stack in FIFO mode.
    #[must_use]
    pub(crate) fn new(search: Arc<Shared>) -> Self {
        Self {
            inner: Mutex::new(PasteStackInner {
                order: PasteStackOrder::Fifo,
                next_id: 1,
                items: VecDeque::new(),
            }),
            search,
        }
    }

    /// Pushes one text entry onto the stack; evicts the oldest entry when at capacity.
    ///
    /// Returns the new queue length.
    pub fn push(&self, text: String) -> Result<usize, Error> {
        if text.is_empty() {
            return Err(Error::InvalidArgument {
                what: "paste_stack_text",
            });
        }
        let preview = build_preview(&text);
        let len = {
            let mut inner = lock(&self.inner);
            if inner.items.len() >= MAX_PASTE_STACK_ITEMS {
                inner.items.pop_front();
            }
            let id = inner.next_id;
            inner.next_id = inner.next_id.saturating_add(1);
            inner.items.push_back(PasteStackItem { id, text, preview });
            inner.items.len()
        };
        self.search.mark_stale();
        Ok(len)
    }

    /// Pops the next item according to the current FIFO / LIFO order.
    pub fn pop_next(&self) -> Option<PasteStackItem> {
        let popped = {
            let mut inner = lock(&self.inner);
            match inner.order {
                PasteStackOrder::Fifo => inner.items.pop_front(),
                PasteStackOrder::Lifo => inner.items.pop_back(),
            }
        };
        if popped.is_some() {
            self.search.mark_stale();
        }
        popped
    }

    /// Pops the item with `id` regardless of order.
    pub fn pop_by_id(&self, id: u64) -> Option<PasteStackItem> {
        let popped = {
            let mut inner = lock(&self.inner);
            let pos = inner.items.iter().position(|item| item.id == id)?;
            inner.items.remove(pos)
        };
        if popped.is_some() {
            self.search.mark_stale();
        }
        popped
    }

    /// Returns a clone of the item with `id` without removing it.
    #[must_use]
    pub fn get_by_id(&self, id: u64) -> Option<PasteStackItem> {
        let inner = lock(&self.inner);
        inner.items.iter().find(|item| item.id == id).cloned()
    }

    /// Removes the item with `id` without returning its payload.
    pub fn remove_by_id(&self, id: u64) -> bool {
        let removed = {
            let mut inner = lock(&self.inner);
            let Some(pos) = inner.items.iter().position(|item| item.id == id) else {
                return false;
            };
            inner.items.remove(pos).is_some()
        };
        if removed {
            self.search.mark_stale();
        }
        removed
    }

    /// Switches between FIFO and LIFO ordering and returns the new order.
    pub fn toggle_order(&self) -> PasteStackOrder {
        let next = {
            let mut inner = lock(&self.inner);
            inner.order = inner.order.flipped();
            inner.order
        };
        self.search.mark_stale();
        next
    }

    /// Clears all queued items and returns how many were removed.
    pub fn clear(&self) -> usize {
        let count = {
            let mut inner = lock(&self.inner);
            let count = inner.items.len();
            inner.items.clear();
            count
        };
        if count > 0 {
            self.search.mark_stale();
        }
        count
    }

    /// Pops the next item and returns `Action::PasteText`, or a toast when empty.
    #[must_use]
    pub fn paste_next_action(&self) -> Action {
        match self.pop_next() {
            Some(item) => Action::PasteText(item.text),
            None => Action::ShowMessage("Paste stack is empty".to_owned()),
        }
    }

    /// Returns the current order and a snapshot of items sorted in next-to-paste order.
    #[must_use]
    pub fn snapshot(&self) -> (PasteStackOrder, Vec<PasteStackItem>) {
        let inner = lock(&self.inner);
        let items: Vec<PasteStackItem> = match inner.order {
            PasteStackOrder::Fifo => inner.items.iter().cloned().collect(),
            PasteStackOrder::Lifo => inner.items.iter().rev().cloned().collect(),
        };
        (inner.order, items)
    }

    /// Number of queued items.
    #[must_use]
    pub fn len(&self) -> usize {
        lock(&self.inner).items.len()
    }

    /// Whether the stack is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Builds a compact single-line preview suitable for a launcher row title.
fn build_preview(text: &str) -> String {
    let mut out = String::new();
    let mut chars = 0usize;
    let mut prev_space = false;
    let mut truncated = false;
    for ch in text.trim().chars() {
        let mapped = if ch.is_whitespace() { ' ' } else { ch };
        if mapped == ' ' {
            if prev_space {
                continue;
            }
            prev_space = true;
        } else {
            prev_space = false;
        }
        if chars >= PREVIEW_MAX_CHARS {
            truncated = true;
            break;
        }
        out.push(mapped);
        chars += 1;
    }
    if truncated {
        out.push('\u{2026}');
    }
    if out.is_empty() {
        "(whitespace)".to_owned()
    } else {
        out
    }
}

/// Paste Stack scope plugin (`Scope::PasteStack`).
pub struct PasteStackPlugin {
    enabled: bool,
    state: Arc<PasteStackState>,
}

impl std::fmt::Debug for PasteStackPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasteStackPlugin")
            .field("enabled", &self.enabled)
            .field("state", &self.state)
            .finish()
    }
}

impl PasteStackPlugin {
    /// Creates the Paste Stack plugin backed by `state`.
    #[must_use]
    pub(crate) fn new(enabled: bool, state: Arc<PasteStackState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for PasteStackPlugin {
    fn id(&self) -> u16 {
        PluginId::PASTE_STACK
    }

    fn name(&self) -> &'static str {
        "paste_stack"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::PasteStack
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::PasteStack
    }

    fn view(&self) -> Arc<dyn PluginView> {
        let (order, items) = self.state.snapshot();
        Arc::new(PasteStackView {
            order,
            items,
            cached: Mutex::new(None),
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let table: &[RowAction] = match stable_id {
            ACT_PASTE_NEXT => &PASTE_NEXT_ACTIONS,
            ACT_TOGGLE_ORDER => &TOGGLE_ORDER_ACTIONS,
            ACT_CLEAR => &CLEAR_ACTIONS,
            id if id.starts_with(ITEM_PREFIX) => &ITEM_ACTIONS,
            _ => return,
        };
        for action in table {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "paste_stack",
            });
        }
        match stable_id {
            ACT_PASTE_NEXT => {
                if pick != Pick::Primary {
                    return Err(Error::InvalidArgument { what: "pick" });
                }
                Ok(self.state.paste_next_action())
            }
            ACT_TOGGLE_ORDER => {
                if pick != Pick::Primary {
                    return Err(Error::InvalidArgument { what: "pick" });
                }
                let next = self.state.toggle_order();
                Ok(Action::ShowMessage(format!(
                    "Paste stack order: {}",
                    next.label()
                )))
            }
            ACT_CLEAR => {
                if pick != Pick::Primary {
                    return Err(Error::InvalidArgument { what: "pick" });
                }
                let removed = self.state.clear();
                if removed == 0 {
                    Ok(Action::ShowMessage(
                        "Paste stack is already empty".to_owned(),
                    ))
                } else {
                    Ok(Action::ShowMessage(format!(
                        "Cleared {removed} items from paste stack"
                    )))
                }
            }
            id => {
                let Some(raw_id) = id.strip_prefix(ITEM_PREFIX) else {
                    return Err(Error::NotFound {
                        what: "paste_stack_item",
                    });
                };
                let item_id = raw_id.parse::<u64>().map_err(|_| Error::InvalidArgument {
                    what: "paste_stack_item",
                })?;
                match pick {
                    Pick::Primary => {
                        let Some(item) = self.state.pop_by_id(item_id) else {
                            return Err(Error::NotFound {
                                what: "paste_stack_item",
                            });
                        };
                        Ok(Action::PasteText(item.text))
                    }
                    Pick::Alternate => {
                        let Some(item) = self.state.get_by_id(item_id) else {
                            return Err(Error::NotFound {
                                what: "paste_stack_item",
                            });
                        };
                        Ok(Action::CopyText(item.text))
                    }
                    Pick::Action3 => {
                        if self.state.remove_by_id(item_id) {
                            Ok(Action::ShowMessage(
                                "Removed item from paste stack".to_owned(),
                            ))
                        } else {
                            Err(Error::NotFound {
                                what: "paste_stack_item",
                            })
                        }
                    }
                    _ => Err(Error::InvalidArgument { what: "pick" }),
                }
            }
        }
    }
}

#[derive(Clone)]
struct PreparedStackRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
    tier: Tier,
    score: u16,
}

struct PasteStackView {
    order: PasteStackOrder,
    items: Vec<PasteStackItem>,
    cached: Mutex<Option<(String, Vec<PreparedStackRow>)>>,
}

impl PasteStackView {
    fn evaluate(&self, raw: &str) -> Vec<PreparedStackRow> {
        let trimmed = raw.trim();
        let has_filter = !trimmed.is_empty();
        let mut folded = FoldedQuery::new();
        let mut matcher = DefaultMatcher::new();
        if has_filter {
            folded.set(trimmed);
            matcher.prepare(&folded);
        }
        let mut cand_buf: Vec<Candidate> = Vec::with_capacity(1);
        let mut rows = Vec::with_capacity(self.items.len() + 3);

        if self.items.is_empty() {
            if !has_filter {
                rows.push(PreparedStackRow {
                    stable_id: ACT_TOGGLE_ORDER.to_owned(),
                    title: format!("Switch to {}", self.order.flipped().label()),
                    subtitle: "Paste stack is empty; add entries from Clipboard History".to_owned(),
                    accessory: self.order.short_badge().to_owned(),
                    tier: Tier::Exact,
                    score: u16::MAX,
                });
            }
            return rows;
        }

        if !has_filter {
            let first_preview = self.items.first().map_or("", |item| item.preview.as_str());
            rows.push(PreparedStackRow {
                stable_id: ACT_PASTE_NEXT.to_owned(),
                title: "Paste Next from Stack".to_owned(),
                subtitle: format!("Next ({}): {first_preview}", self.order.short_badge()),
                accessory: format!("{} queued", self.items.len()),
                tier: Tier::Exact,
                score: u16::MAX,
            });
            rows.push(PreparedStackRow {
                stable_id: ACT_TOGGLE_ORDER.to_owned(),
                title: format!("Switch to {}", self.order.flipped().label()),
                subtitle: format!("Current order: {}", self.order.label()),
                accessory: self.order.short_badge().to_owned(),
                tier: Tier::Exact,
                score: u16::MAX - 1,
            });
            rows.push(PreparedStackRow {
                stable_id: ACT_CLEAR.to_owned(),
                title: "Clear Paste Stack".to_owned(),
                subtitle: format!("Remove all {} queued items", self.items.len()),
                accessory: "Clear".to_owned(),
                tier: Tier::Exact,
                score: u16::MAX - 2,
            });
        }

        for (idx, item) in self.items.iter().enumerate() {
            let score = if has_filter {
                let lowered = item.text.to_ascii_lowercase();
                cand_buf.clear();
                matcher.match_batch(&[lowered.as_str()], 0, Pass::Exact, &mut cand_buf);
                let Some(c) = cand_buf.first() else {
                    continue;
                };
                c.score
            } else {
                u16::MAX
                    .saturating_sub(10)
                    .saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX))
            };
            let rank = idx + 1;
            let accessory = if rank == 1 {
                "Next".to_owned()
            } else {
                format!("#{rank}")
            };
            rows.push(PreparedStackRow {
                stable_id: format!("{ITEM_PREFIX}{}", item.id),
                title: item.preview.clone(),
                subtitle: format!(
                    "#{rank} in {} order ({} chars)",
                    self.order.short_badge(),
                    item.text.chars().count()
                ),
                accessory,
                tier: if has_filter {
                    Tier::Exact
                } else {
                    Tier::Prefix
                },
                score,
            });
        }
        rows
    }
}

impl PluginView for PasteStackView {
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
                plugin: PluginId::PASTE_STACK,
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
        "clipboard.paste_stack".clone_into(&mut scratch.icon_key);
        scratch.accessory = item.accessory;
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
