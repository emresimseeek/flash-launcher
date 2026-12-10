//! Immutable snapshot and scoped tag-filtered view of snippets.

use std::ops::Range;
use std::sync::Arc;

use flash_search::{
    ExpansionMode, Hit, KeySet, KeywordSet, NO_KEY, PasteFacts, Query, Sink, Tier, fold,
    paste_facts, search_keys,
};

use super::template::{ArgumentSpec, extract_arguments, has_valid_placeholder_with_args};
use super::{Snippet, preview};
use crate::abi::{PluginId, RecordKind};
use crate::plugin::{PluginView, Row, RowInput, RowScratch};
use crate::plugins::user_items::parse_id;
use crate::tags::folded_tags;

// One snippet's data, shared between views: only the text is large, and it is never copied.
#[derive(Clone)]
pub(super) struct Item {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) keyword: String,
    pub(super) text: Arc<str>,
    pub(super) tags: String,
    pub(super) sync_id: Option<String>,
}

pub(super) struct Entry {
    pub(super) item: Item,
    pub(super) stable_id: Arc<str>,
    pub(super) preview: Range<usize>,
    pub(super) paste: PasteFacts,
    pub(super) is_template: bool,
    pub(super) arguments: Vec<ArgumentSpec>,
    pub(super) folded_tags: Vec<String>,
}

/// One immutable snapshot of the snippets, sorted by id; root search and the key path read the
/// same one.
pub struct SnippetsView {
    pub(super) entries: Vec<Entry>,
    pub(super) keys: KeySet,
    pub(super) keywords: KeywordSet,
    // Slot indices sorted by folded name (then id) for empty-query Search Snippets browsing.
    pub(super) name_order: Vec<u32>,
}

impl SnippetsView {
    /// Builds a view from external snippet records (used by benchmarks to time the view build).
    #[must_use]
    pub fn from_snippets(rows: &[Snippet]) -> SnippetsView {
        let items = rows
            .iter()
            .map(|s| Item {
                id: s.id,
                name: s.name.clone(),
                keyword: s.keyword.clone(),
                text: Arc::from(s.text.as_str()),
                tags: s.tags.clone(),
                sync_id: None,
            })
            .collect();
        Self::build_with(items, ExpansionMode::Immediately, false)
    }

    pub(super) fn build_with(
        mut items: Vec<Item>,
        mode: ExpansionMode,
        allow_arguments: bool,
    ) -> SnippetsView {
        items.sort_by_key(|i| i.id);
        let any_braces = items.iter().any(|i| i.text.as_bytes().contains(&b'{'));
        let names: Vec<&str> = if any_braces {
            let mut list: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
            list.sort_unstable();
            list.dedup();
            list
        } else {
            Vec::new()
        };
        let mut builder = KeySet::builder();
        let mut entries = Vec::with_capacity(items.len());
        let mut name_sort: Vec<(String, i64, u32)> = Vec::with_capacity(items.len());
        for (slot, item) in (0_u32..).zip(&items) {
            if item.keyword.is_empty() {
                builder.push_item(&item.name, &[]);
            } else {
                builder.push_item(&item.name, &[item.keyword.as_str()]);
            }
            let is_template = any_braces
                && has_valid_placeholder_with_args(&item.text, allow_arguments, |name| {
                    names.binary_search(&name).is_ok()
                });
            let arguments = if any_braces && allow_arguments {
                extract_arguments(&item.text, false)
            } else {
                Vec::new()
            };
            name_sort.push((fold(&item.name), item.id, slot));
            entries.push(Entry {
                stable_id: Arc::from(item.id.to_string()),
                preview: preview(&item.text),
                paste: paste_facts(&item.text),
                is_template,
                arguments,
                folded_tags: folded_tags(&item.tags),
                item: item.clone(),
            });
        }
        name_sort.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let name_order = name_sort.into_iter().map(|(_, _, slot)| slot).collect();
        let keywords =
            KeywordSet::build_with_mode(entries.iter().map(|e| e.item.keyword.as_str()), mode);
        SnippetsView {
            entries,
            keys: builder.build(),
            keywords,
            name_order,
        }
    }

    pub(super) fn index_of(&self, id: i64) -> Option<usize> {
        self.entries.binary_search_by_key(&id, |e| e.item.id).ok()
    }

    pub(super) fn items(&self) -> impl Iterator<Item = Item> + '_ {
        self.entries.iter().map(|e| e.item.clone())
    }

    pub(super) fn list(&self) -> Vec<Snippet> {
        self.entries
            .iter()
            .enumerate()
            .map(|(i, e)| Snippet {
                id: e.item.id,
                name: e.item.name.clone(),
                keyword: e.item.keyword.clone(),
                text: e.item.text.to_string(),
                tags: e.item.tags.clone(),
                is_disabled: !e.item.keyword.is_empty() && !self.keywords.is_enabled(i),
            })
            .collect()
    }

    /// How many snippets never expand because their keyword conflicts with an older one.
    #[must_use]
    pub fn disabled_count(&self) -> usize {
        self.keywords.disabled_count()
    }
}

impl PluginView for SnippetsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.entries.is_empty() {
            return;
        }
        search_keys(&self.keys, PluginId::SNIPPETS, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::Snippet,
            title: &entry.item.name,
            subtitle: entry.item.text.get(entry.preview.clone()).unwrap_or(""),
            icon_key: "",
            accessory: &entry.item.keyword,
            stable_id: &entry.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        let i = self.index_of(parse_id(stable_id)?)?;
        u32::try_from(i).ok()
    }

    fn item_row<'a>(&'a self, slot: u32, _scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        let entry = self.entries.get(slot as usize)?;
        Some(Row {
            kind: RecordKind::Snippet,
            title: &entry.item.name,
            subtitle: entry.item.text.get(entry.preview.clone()).unwrap_or(""),
            icon_key: "",
            accessory: &entry.item.keyword,
            stable_id: &entry.stable_id,
            title_is_key: false,
            arg: "",
        })
    }
}

pub(super) struct ScopedSnippetsView {
    pub(super) inner: Arc<SnippetsView>,
    pub(super) tag: Option<Box<str>>,
}

impl PluginView for ScopedSnippetsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.inner.entries.is_empty() {
            return;
        }
        let tag = self.tag.as_deref();
        if q.folded.is_empty() {
            #[expect(
                clippy::cast_precision_loss,
                reason = "MAX_SNIPPETS is bounded well below 2^52"
            )]
            let mut rank = self.inner.name_order.len() as f64;
            for &slot in &self.inner.name_order {
                if out.cancelled() {
                    return;
                }
                let entry = &self.inner.entries[slot as usize];
                if let Some(t) = tag
                    && !entry.folded_tags.iter().any(|et| et == t)
                {
                    continue;
                }
                let key = self.inner.keys.key(self.inner.keys.title_key(slot));
                out.push(Hit {
                    tier: Tier::Exact,
                    score: 0,
                    title_len: self.inner.keys.title_len(slot),
                    key,
                    plugin: PluginId::SNIPPETS,
                    slot,
                    key_index: NO_KEY,
                    pick: f64::NEG_INFINITY,
                    frecency: rank,
                    exactness: 0,
                });
                rank -= 1.0;
            }
            return;
        }
        let Some(tag) = tag else {
            search_keys(&self.inner.keys, PluginId::SNIPPETS, q, out);
            return;
        };
        let mut temp = flash_search::Sink::new(self.inner.entries.len());
        search_keys(&self.inner.keys, PluginId::SNIPPETS, q, &mut temp);
        for hit in temp.finish() {
            if out.cancelled() {
                return;
            }
            if let Some(entry) = self.inner.entries.get(hit.slot as usize)
                && entry.folded_tags.iter().any(|et| et == tag)
            {
                out.push(*hit);
            }
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        self.inner.row(hit, input, scratch)
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.inner.slot_of(stable_id)
    }

    fn item_row<'a>(&'a self, slot: u32, scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        self.inner.item_row(slot, scratch)
    }
}
