//! Arena-backed view, search, and row actions for the 1Password and Bitwarden plugins.

use std::ops::Range;

use flash_search::{KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{Pick, RecordKind};
use crate::action::Action;
use crate::plugin::{PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{
    ADD_ALIAS, ActionsOut, RowAction, RowPlace, SET_HOTKEY, SHORTCUT_MOD_SHIFT, Shortcut,
    ShortcutKey, shortcuts_of_actions,
};

use super::words;
use super::{MAX_VAULT_ITEMS, Provider};

/// Stable id for the 1Password root entry command.
pub const OP_SEARCH_ID: &str = "onepassword.search";
/// Stable id for the Bitwarden root entry command.
pub const BW_SEARCH_ID: &str = "bitwarden.search";
/// Stable id for the Bitwarden root lock command.
pub const BW_LOCK_ID: &str = "bitwarden.lock";
/// Stable id for the scope's status row (row 0).
pub const STATUS_ID: &str = "status";

const STATUS_SLOT: u32 = u32::MAX;
const ENTRY_SEARCH_SLOT: u32 = 0;
const ENTRY_LOCK_SLOT: u32 = 1;

const ENTRY_ACTION: RowAction = RowAction::activate(
    Pick::Primary,
    Shortcut::bare(ShortcutKey::Enter),
    "Open",
    "Open",
);

const ITEM_PASSWORD_ACTION: RowAction = RowAction::activate(
    Pick::Primary,
    Shortcut::bare(ShortcutKey::Enter),
    "Copy Password",
    "Copy Password",
);
const ITEM_OTP_ACTION: RowAction = RowAction::activate(
    Pick::Alternate,
    Shortcut::primary(ShortcutKey::Enter, 0),
    "Copy One-Time Code",
    "Copy Code",
);
const ITEM_USERNAME_ACTION: RowAction = RowAction::activate(
    Pick::Username,
    Shortcut::primary(ShortcutKey::Letter(b'C'), SHORTCUT_MOD_SHIFT),
    "Copy Username",
    "",
);
const ALL_ITEM_SHORTCUTS: [RowAction; 3] =
    [ITEM_PASSWORD_ACTION, ITEM_OTP_ACTION, ITEM_USERNAME_ACTION];

/// Parsed login metadata before packing into the view's string arena.
#[derive(Debug, Clone)]
pub(crate) struct ParsedItem {
    pub(crate) account_id: String,
    pub(crate) vault_id: String,
    pub(crate) vault_name: String,
    pub(crate) item_id: String,
    pub(crate) title: String,
    pub(crate) username: String,
    pub(crate) is_favourite: bool,
    pub(crate) has_code: bool,
    pub(crate) asks_master_password: bool,
}

/// Action performed when activating a scope status row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StatusAction {
    None,
    OpenSettings,
    OpenUrl(&'static str),
    Retry,
    AskMasterPassword,
    CopyLoginCommand,
}

/// Status row shown at position 0 of a password scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatusRow {
    pub(crate) title: String,
    pub(crate) action: StatusAction,
}

impl StatusRow {
    pub(crate) fn activate(&self, provider: Provider) -> Action {
        match self.action {
            StatusAction::None => Action::None,
            StatusAction::OpenSettings => Action::FlashCommand("settings".to_owned()),
            StatusAction::OpenUrl(url) => Action::OpenUrl(url.to_owned()),
            StatusAction::Retry => Action::ShowList(provider.name().to_owned()),
            StatusAction::AskMasterPassword => {
                Action::AskMasterPassword(provider.name().to_owned())
            }
            StatusAction::CopyLoginCommand => Action::CopyText("bw login".to_owned()),
        }
    }

    pub(crate) fn footer_label(&self) -> &'static str {
        match self.action {
            StatusAction::None => "",
            StatusAction::OpenSettings => "Open Settings",
            StatusAction::OpenUrl(_) => "Open",
            StatusAction::Retry => "Try Again",
            StatusAction::AskMasterPassword => "Unlock",
            StatusAction::CopyLoginCommand => "Copy Command",
        }
    }
}

#[derive(Debug, Clone)]
struct Span(u32, u32);

impl Span {
    fn range(&self) -> Range<usize> {
        self.0 as usize..self.1 as usize
    }
}

fn push_span(arena: &mut String, text: &str) -> Span {
    let start = u32::try_from(arena.len()).unwrap_or(u32::MAX);
    arena.push_str(text);
    let end = u32::try_from(arena.len()).unwrap_or(u32::MAX);
    Span(start, end)
}

#[derive(Debug, Clone)]
pub(crate) struct ItemEntry {
    account_id: Span,
    vault_id: Span,
    item_id: Span,
    title: Span,
    username: Span,
    subtitle: Span,
    stable_id: Span,
    pub(crate) has_code: bool,
    pub(crate) asks_master_password: bool,
}

/// Immutable snapshot of one password provider's items and status row.
pub(crate) struct PasswordCatalog {
    pub(crate) provider: Provider,
    pub(crate) status: Option<StatusRow>,
    arena: String,
    items: Vec<ItemEntry>,
    keys: KeySet,
    entry_keys: KeySet,
    entry_keys_unlocked: KeySet,
}

impl PasswordCatalog {
    pub(crate) fn empty(provider: Provider, status: Option<StatusRow>) -> Self {
        Self {
            provider,
            status,
            arena: String::new(),
            items: Vec::new(),
            keys: KeySet::builder().build(),
            entry_keys: build_entry_keys(provider, false),
            entry_keys_unlocked: build_entry_keys(provider, true),
        }
    }

    pub(crate) fn build(
        provider: Provider,
        status: Option<StatusRow>,
        mut parsed: Vec<ParsedItem>,
    ) -> Self {
        parsed.truncate(MAX_VAULT_ITEMS);
        parsed.sort_by(|a, b| {
            b.is_favourite
                .cmp(&a.is_favourite)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                .then_with(|| a.item_id.cmp(&b.item_id))
        });

        let mut arena = String::new();
        let mut items = Vec::with_capacity(parsed.len());
        let mut key_texts = Vec::with_capacity(parsed.len());

        for item in parsed {
            let stable = match provider {
                Provider::OnePassword => format!("item.{}.{}", item.account_id, item.item_id),
                Provider::Bitwarden => format!("item.{}", item.item_id),
            };
            let subtitle = if item.asks_master_password {
                words::BW_REPROMPT_SUBTITLE.to_owned()
            } else if provider == Provider::OnePassword && !item.vault_name.is_empty() {
                if item.username.is_empty() {
                    item.vault_name.clone()
                } else {
                    format!("{} \u{00B7} {}", item.username, item.vault_name)
                }
            } else {
                item.username.clone()
            };
            let search_key = if item.username.is_empty() {
                item.title.clone()
            } else {
                format!("{} {}", item.title, item.username)
            };
            let entry = ItemEntry {
                account_id: push_span(&mut arena, &item.account_id),
                vault_id: push_span(&mut arena, &item.vault_id),
                item_id: push_span(&mut arena, &item.item_id),
                title: push_span(&mut arena, &item.title),
                username: push_span(&mut arena, &item.username),
                subtitle: push_span(&mut arena, &subtitle),
                stable_id: push_span(&mut arena, &stable),
                has_code: item.has_code,
                asks_master_password: item.asks_master_password,
            };
            items.push(entry);
            key_texts.push(search_key);
        }

        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();
        for text in &key_texts {
            let _ = builder.push_item(text, &[]);
        }
        let keys = builder.build();

        Self {
            provider,
            status,
            arena,
            items,
            keys,
            entry_keys: build_entry_keys(provider, false),
            entry_keys_unlocked: build_entry_keys(provider, true),
        }
    }

    pub(crate) fn find_by_stable_id(&self, stable_id: &str) -> Option<ItemRef<'_>> {
        self.items
            .iter()
            .find(|e| &self.arena[e.stable_id.range()] == stable_id)
            .map(|e| self.item_ref(e))
    }

    pub(crate) fn slot_of_item(&self, stable_id: &str) -> Option<u32> {
        self.items
            .iter()
            .position(|e| &self.arena[e.stable_id.range()] == stable_id)
            .and_then(|idx| u32::try_from(idx).ok())
    }

    fn item_ref<'a>(&'a self, entry: &'a ItemEntry) -> ItemRef<'a> {
        ItemRef {
            account_id: &self.arena[entry.account_id.range()],
            vault_id: &self.arena[entry.vault_id.range()],
            item_id: &self.arena[entry.item_id.range()],
            title: &self.arena[entry.title.range()],
            username: &self.arena[entry.username.range()],
            subtitle: &self.arena[entry.subtitle.range()],
            stable_id: &self.arena[entry.stable_id.range()],
            has_code: entry.has_code,
            asks_master_password: entry.asks_master_password,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ItemRef<'a> {
    pub(crate) account_id: &'a str,
    pub(crate) vault_id: &'a str,
    pub(crate) item_id: &'a str,
    pub(crate) title: &'a str,
    pub(crate) username: &'a str,
    pub(crate) subtitle: &'a str,
    pub(crate) stable_id: &'a str,
    pub(crate) has_code: bool,
    pub(crate) asks_master_password: bool,
}

fn build_entry_keys(provider: Provider, include_lock: bool) -> KeySet {
    let mut builder = KeySet::builder();
    match provider {
        Provider::OnePassword => {
            let _ = builder.push_item("Search 1Password", &["1Password", "Passwords", "Logins"]);
        }
        Provider::Bitwarden => {
            let _ = builder.push_item("Search Bitwarden", &["Bitwarden", "Passwords", "Vault"]);
            if include_lock {
                let _ = builder.push_item("Lock Bitwarden", &["Lock Vault"]);
            }
        }
    }
    builder.build()
}

/// View pinned for a single search query in either Root or the provider's own scope.
pub(crate) struct PasswordView {
    pub(crate) catalog: std::sync::Arc<PasswordCatalog>,
    pub(crate) in_scope: bool,
    pub(crate) enabled: bool,
    pub(crate) bw_unlocked: bool,
}

impl PasswordView {
    fn plugin_id(&self) -> u16 {
        self.catalog.provider.plugin_id()
    }

    fn search_root<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if !self.enabled || q.folded.is_empty() {
            return;
        }
        let keys = if self.bw_unlocked {
            &self.catalog.entry_keys_unlocked
        } else {
            &self.catalog.entry_keys
        };
        search_keys(keys, self.plugin_id(), q, out);
    }

    fn search_scope<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let plugin = self.plugin_id();
        if self.catalog.status.is_some() {
            out.push(flash_search::Hit {
                tier: Tier::Exact,
                score: u16::MAX,
                title_len: 0,
                key: "",
                plugin,
                slot: STATUS_SLOT,
                key_index: NO_KEY,
                pick: f64::INFINITY,
                frecency: f64::INFINITY,
                exactness: u8::MAX,
            });
        }
        if !self.enabled || self.catalog.items.is_empty() {
            return;
        }
        if q.folded.is_empty() {
            for (idx, entry) in self.catalog.items.iter().enumerate() {
                let slot = u32::try_from(idx).unwrap_or(u32::MAX);
                let title = &self.catalog.arena[entry.title.range()];
                let (_, frecency) = q.boosts.get(slot);
                let order_score = u16::MAX
                    .saturating_sub(1)
                    .saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX.saturating_sub(2)));
                out.push(flash_search::Hit {
                    tier: Tier::Exact,
                    score: order_score,
                    title_len: u16::try_from(title.len()).unwrap_or(u16::MAX),
                    key: title,
                    plugin,
                    slot,
                    key_index: NO_KEY,
                    pick: f64::NEG_INFINITY,
                    frecency,
                    exactness: 0,
                });
            }
        } else {
            search_keys(&self.catalog.keys, plugin, q, out);
        }
    }

    fn entry_row(&self, slot: u32) -> Option<Row<'_>> {
        match (self.catalog.provider, slot) {
            (Provider::OnePassword, ENTRY_SEARCH_SLOT) => Some(Row {
                kind: RecordKind::Command,
                title: "Search 1Password",
                subtitle: "1Password",
                icon_key: "passwords.onepassword",
                accessory: "",
                stable_id: OP_SEARCH_ID,
                title_is_key: true,
                arg: "",
            }),
            (Provider::Bitwarden, ENTRY_SEARCH_SLOT) => Some(Row {
                kind: RecordKind::Command,
                title: "Search Bitwarden",
                subtitle: "Bitwarden",
                icon_key: "passwords.bitwarden",
                accessory: "",
                stable_id: BW_SEARCH_ID,
                title_is_key: true,
                arg: "",
            }),
            (Provider::Bitwarden, ENTRY_LOCK_SLOT) if self.bw_unlocked => Some(Row {
                kind: RecordKind::Command,
                title: "Lock Bitwarden",
                subtitle: "Bitwarden",
                icon_key: "passwords.lock",
                accessory: "",
                stable_id: BW_LOCK_ID,
                title_is_key: true,
                arg: "",
            }),
            _ => None,
        }
    }
}

impl PluginView for PasswordView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.in_scope {
            self.search_scope(q, out);
        } else {
            self.search_root(q, out);
        }
    }

    fn row<'a>(
        &'a self,
        hit: &flash_search::Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if !self.in_scope {
            return self.entry_row(hit.slot);
        }
        if hit.slot == STATUS_SLOT {
            let status = self.catalog.status.as_ref()?;
            return Some(Row {
                kind: RecordKind::Command,
                title: &status.title,
                subtitle: "",
                icon_key: "passwords.status",
                accessory: "",
                stable_id: STATUS_ID,
                title_is_key: false,
                arg: "",
            });
        }
        let entry = self.catalog.items.get(hit.slot as usize)?;
        let item = self.catalog.item_ref(entry);
        Some(Row {
            kind: RecordKind::PasswordItem,
            title: item.title,
            subtitle: item.subtitle,
            icon_key: "passwords.item",
            accessory: "",
            stable_id: item.stable_id,
            title_is_key: true,
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        if !self.enabled {
            return None;
        }
        if self.in_scope {
            self.catalog.slot_of_item(stable_id)
        } else {
            match (self.catalog.provider, stable_id) {
                (Provider::OnePassword, OP_SEARCH_ID) | (Provider::Bitwarden, BW_SEARCH_ID) => {
                    Some(ENTRY_SEARCH_SLOT)
                }
                (Provider::Bitwarden, BW_LOCK_ID) => Some(ENTRY_LOCK_SLOT),
                _ => None,
            }
        }
    }

    fn item_row<'a>(&'a self, slot: u32, _scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        if !self.enabled {
            return None;
        }
        self.entry_row(slot)
    }
}

pub(crate) fn entry_row_actions(place: RowPlace, out: &mut ActionsOut) {
    let _ = place;
    out.push(ENTRY_ACTION);
    out.push(ADD_ALIAS);
    out.push(SET_HOTKEY);
}

pub(crate) fn status_row_actions(catalog: &PasswordCatalog, out: &mut ActionsOut) {
    let Some(status) = &catalog.status else {
        return;
    };
    let label = status.footer_label();
    if !label.is_empty() {
        out.push(RowAction::activate(
            Pick::Primary,
            Shortcut::bare(ShortcutKey::Enter),
            label,
            label,
        ));
    }
}

pub(crate) fn item_row_actions(catalog: &PasswordCatalog, stable_id: &str, out: &mut ActionsOut) {
    let Some(item) = catalog.find_by_stable_id(stable_id) else {
        return;
    };
    if item.asks_master_password {
        return;
    }
    out.push(ITEM_PASSWORD_ACTION);
    if item.has_code {
        out.push(ITEM_OTP_ACTION);
    }
    if !item.username.is_empty() {
        out.push(ITEM_USERNAME_ACTION);
    }
}

pub(crate) fn push_password_shortcuts(out: &mut Vec<Shortcut>) {
    shortcuts_of_actions(&ALL_ITEM_SHORTCUTS, out);
}
