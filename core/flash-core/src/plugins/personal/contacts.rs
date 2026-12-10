//! Built-in Contacts plugin (`Scope::Contacts`): RAM-only contact feed, search, and actions.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use super::links::{facetime_email_url, facetime_phone_url, mailto_url, tel_url};
use crate::abi::{MAX_WINDOW, Pick, PluginId, RecordKind, Scope, SettingKind};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch, Speed};
use crate::plugins::commands::CommandsPlugin;
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut, shortcuts_of,
};
use crate::search::Shared;
use crate::settings::{Schema, SettingDescriptor, SyncRule, Value};
use crate::sync::lock;

/// Maximum contact value records accepted in one feed (`flash_contacts_set`); bounds one copy
/// even on a very large address book (~10k people with several numbers and addresses each).
pub const MAX_CONTACT_VALUES: usize = 50_000;
/// Maximum UTF-8 byte length of any contact text field (`name`, `organization`, `nickname`,
/// `value`, `label`), keeping every match key inside frizbee's greedy path limit.
pub const MAX_CONTACT_TEXT_BYTES: usize = 512;
/// Maximum byte length of a per-show contact token (`[a-z0-9.]`, unique within one feed).
pub const MAX_CONTACT_TOKEN_BYTES: usize = 32;

const CONTACTS_ENABLED_KEY: &str = "enabled";
const ICON_EMAIL: &str = "contacts.email";
const ICON_PHONE: &str = "contacts.phone";
const MAX_BROWSE_HITS: usize = MAX_WINDOW as usize;

/// Documentation shared between `[contacts] enabled` and the native Store entry.
pub const CONTACTS_ENABLED_DOC: &str =
    "Lists the email addresses and phone numbers in Contacts in a Search Contacts scope.";

const CONTACTS_SETTINGS: [SettingDescriptor; 1] = [SettingDescriptor {
    key: CONTACTS_ENABLED_KEY,
    kind: SettingKind::Bool,
    default: "false",
    doc: CONTACTS_ENABLED_DOC,
    check: None,
    sync: SyncRule::Offer,
}];

/// `[contacts]` section schema in `config.toml`; off by default because macOS asks on first use.
pub static CONTACTS_SCHEMA: Schema = Schema {
    section: "contacts",
    settings: &CONTACTS_SETTINGS,
    check: None,
};

const EMAIL_ACTIONS: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Email Address",
        "Copy Email Address",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Send Email",
        "Send Email",
    )),
    ActionSpec::Fixed(RowAction::activate_unkeyed(Pick::Action3, "FaceTime", "")),
];

const PHONE_ACTIONS: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Phone Number",
        "Copy Phone Number",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Call",
        "Call",
    )),
    ActionSpec::Fixed(RowAction::activate_unkeyed(Pick::Action3, "FaceTime", "")),
];

const PHONE_COPY_ONLY: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Copy Phone Number",
    "Copy Phone Number",
))];

/// Whether a contact record represents an email address or a phone number.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactValueKind {
    /// An email address row (`mailto:`, `facetime:`).
    Email = 1,
    /// A phone number row (`tel:`, `facetime:`).
    Phone = 2,
}

impl ContactValueKind {
    /// Returns the enum value for its ABI integer, or `None` when unknown.
    #[must_use]
    pub const fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            1 => Some(Self::Email),
            2 => Some(Self::Phone),
            _ => None,
        }
    }
}

/// One validated email or phone value of a contact supplied through `Core::set_contacts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContactInput<'a> {
    /// Ephemeral per-show handle (`1..=32` ASCII bytes of `[a-z0-9.]`, unique per feed).
    pub token: &'a str,
    /// Display name (non-empty, `<= MAX_CONTACT_TEXT_BYTES`).
    pub name: &'a str,
    /// Organization name (may be empty, `<= MAX_CONTACT_TEXT_BYTES`).
    pub organization: &'a str,
    /// Nickname (may be empty, `<= MAX_CONTACT_TEXT_BYTES`).
    pub nickname: &'a str,
    /// Email address or phone number as formatted by Contacts (non-empty, `<= MAX_CONTACT_TEXT_BYTES`).
    pub value: &'a str,
    /// OS-localized label for the value (may be empty, `<= MAX_CONTACT_TEXT_BYTES`).
    pub label: &'a str,
    /// Whether this entry is an email address or a phone number.
    pub kind: ContactValueKind,
}

struct ContactEntry {
    token: Arc<str>,
    name: String,
    subtitle: String,
    value: String,
    kind: ContactValueKind,
}

/// Read-only snapshot of the current contact feed and its prebuilt `KeySet`.
pub struct ContactsView {
    entries: Vec<ContactEntry>,
    keys: KeySet,
    by_token: HashMap<Arc<str>, usize>,
}

impl ContactsView {
    /// Returns an empty snapshot holding no contact entries or match keys.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            entries: Vec::new(),
            keys: KeySet::builder().build(),
            by_token: HashMap::new(),
        }
    }

    /// Validates `records` and compiles their match keys once for allocation-free searches.
    pub fn build(records: &[ContactInput<'_>]) -> Result<Self, Error> {
        validate_records(records)?;
        Ok(Self::from_validated(records))
    }

    fn from_validated(records: &[ContactInput<'_>]) -> Self {
        let mut entries = Vec::with_capacity(records.len());
        let mut by_token = HashMap::with_capacity(records.len());
        let mut builder = KeySet::builder();
        let mut digits = String::new();
        for (idx, rec) in records.iter().enumerate() {
            let token: Arc<str> = Arc::from(rec.token);
            let mut alts = [""; 4];
            let mut n = 0;
            for extra in [rec.organization, rec.nickname, rec.value] {
                if !extra.is_empty() {
                    alts[n] = extra;
                    n += 1;
                }
            }
            digits.clear();
            if rec.kind == ContactValueKind::Phone {
                for b in rec.value.bytes().filter(u8::is_ascii_digit) {
                    digits.push(char::from(b));
                }
                if !digits.is_empty() && digits != rec.value {
                    alts[n] = digits.as_str();
                    n += 1;
                }
            }
            builder.push_item(rec.name, &alts[..n]);
            by_token.insert(Arc::clone(&token), idx);
            entries.push(ContactEntry {
                token,
                name: rec.name.to_owned(),
                subtitle: format_subtitle(rec.value, rec.label),
                value: rec.value.to_owned(),
                kind: rec.kind,
            });
        }
        Self {
            entries,
            keys: builder.build(),
            by_token,
        }
    }

    /// Runs one contact search using prebuilt keys and without per-item allocation.
    pub fn search_loaded<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            let total = self.entries.len();
            for idx in 0..total.min(MAX_BROWSE_HITS) {
                let Ok(slot) = u32::try_from(idx) else {
                    break;
                };
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "MAX_CONTACT_VALUES is 50_000, well within f64 exact integer range"
                )]
                let recency = (total - idx) as f64;
                out.push(Hit {
                    plugin: PluginId::CONTACTS,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Exact,
                    score: u16::MAX,
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: recency,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys(&self.keys, PluginId::CONTACTS, q, out);
    }
}

impl PluginView for ContactsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        self.search_loaded(q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        let icon_key = match entry.kind {
            ContactValueKind::Email => ICON_EMAIL,
            ContactValueKind::Phone => ICON_PHONE,
        };
        Some(Row {
            kind: RecordKind::Contact,
            title: &entry.name,
            subtitle: &entry.subtitle,
            icon_key,
            accessory: "",
            stable_id: &entry.token,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: &entry.token,
        })
    }
}

/// Built-in contacts search plugin (`PluginId::CONTACTS`, `Scope::Contacts`).
pub struct ContactsPlugin {
    shared: Arc<Shared>,
    empty_view: Arc<ContactsView>,
    view: ArcSwap<ContactsView>,
    view_lock: Mutex<()>,
    commands: OnceLock<Arc<CommandsPlugin>>,
    bit: bool,
    enabled: AtomicBool,
}

impl ContactsPlugin {
    /// Builds the contacts plugin holding an empty RAM view until a feed arrives.
    #[must_use]
    pub(crate) fn new(shared: Arc<Shared>, bit: bool) -> Self {
        let empty_view = Arc::new(ContactsView::empty());
        Self {
            shared,
            empty_view: Arc::clone(&empty_view),
            view: ArcSwap::from(empty_view),
            view_lock: Mutex::new(()),
            commands: OnceLock::new(),
            bit,
            enabled: AtomicBool::new(false),
        }
    }

    pub(crate) fn attach_commands(&self, commands: Arc<CommandsPlugin>) {
        let _ = self.commands.set(commands);
    }

    pub(crate) fn apply_settings(&self, values: &crate::settings::Table) -> bool {
        let requested = values
            .get(CONTACTS_ENABLED_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let active = self.bit && requested;
        let prev = self.enabled.swap(active, Ordering::AcqRel);
        if let Some(commands) = self.commands.get() {
            commands.set_contacts_enabled(active);
        }
        if !active {
            self.clear_view();
        }
        prev != active
    }

    /// Replaces the RAM-only contact feed; an empty slice drops all entries and posts
    /// `ResultsStale` once when previously non-empty.
    pub(crate) fn set(&self, records: &[ContactInput<'_>]) -> Result<(), Error> {
        if records.is_empty() {
            let _guard = lock(&self.view_lock);
            let was_empty = self.view.load().entries.is_empty();
            if !was_empty {
                self.view.store(Arc::new(ContactsView::empty()));
                self.shared.mark_stale();
            }
            return Ok(());
        }
        let next = Arc::new(ContactsView::build(records)?);
        let _guard = lock(&self.view_lock);
        self.view.store(next);
        self.shared.mark_stale();
        Ok(())
    }

    /// Empties held contact entries from RAM without posting `ResultsStale`.
    pub(crate) fn clear_view(&self) {
        let _guard = lock(&self.view_lock);
        if !self.view.load().entries.is_empty() {
            self.view.store(Arc::new(ContactsView::empty()));
        }
    }

    /// Returns whether any contact entries are currently held in RAM (test helper).
    #[cfg(test)]
    pub(crate) fn has_entries(&self) -> bool {
        !self.view.load().entries.is_empty()
    }
}

impl Plugin for ContactsPlugin {
    fn id(&self) -> u16 {
        PluginId::CONTACTS
    }

    fn name(&self) -> &'static str {
        "contacts"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn scope(&self) -> Scope {
        Scope::Contacts
    }

    fn learns(&self) -> bool {
        false
    }

    fn runs_for(&self, scope: Scope, _folded: &flash_search::FoldedQuery) -> bool {
        scope == Scope::Contacts
            && self.bit
            && self.enabled.load(Ordering::Acquire)
            && !self.view.load().entries.is_empty()
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&CONTACTS_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == CONTACTS_SCHEMA.section
        {
            let changed = self.apply_settings(values);
            return Ok(if changed { Reply::Changed } else { Reply::None });
        }
        Ok(Reply::None)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        if !self.bit || !self.enabled.load(Ordering::Acquire) {
            return Arc::clone(&self.empty_view) as Arc<dyn PluginView>;
        }
        self.view.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let view = self.view.load();
        let Some(&idx) = view.by_token.get(stable_id) else {
            return Err(Error::NotFound { what: "contact" });
        };
        let entry = &view.entries[idx];
        match (entry.kind, pick) {
            (_, Pick::Primary) => Ok(Action::CopyText(entry.value.clone())),
            (ContactValueKind::Email, Pick::Alternate) => {
                Ok(Action::OpenUrl(mailto_url(&entry.value)))
            }
            (ContactValueKind::Email, Pick::Action3) => {
                Ok(Action::OpenUrl(facetime_email_url(&entry.value)))
            }
            (ContactValueKind::Phone, Pick::Alternate) => tel_url(&entry.value)
                .map(Action::OpenUrl)
                .ok_or(Error::NotFound {
                    what: "contact action",
                }),
            (ContactValueKind::Phone, Pick::Action3) => facetime_phone_url(&entry.value)
                .map(Action::OpenUrl)
                .ok_or(Error::NotFound {
                    what: "contact action",
                }),
            _ => Err(Error::NotFound {
                what: "contact action",
            }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let view = self.view.load();
        let Some(&idx) = view.by_token.get(stable_id) else {
            return;
        };
        let entry = &view.entries[idx];
        match entry.kind {
            ContactValueKind::Email => out.extend(&EMAIL_ACTIONS),
            ContactValueKind::Phone => {
                if tel_url(&entry.value).is_some() {
                    out.extend(&PHONE_ACTIONS);
                } else {
                    out.extend(&PHONE_COPY_ONLY);
                }
            }
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&EMAIL_ACTIONS, out);
        shortcuts_of(&PHONE_ACTIONS, out);
    }

    fn scope_left(&self, scope: Scope) {
        if scope == Scope::Contacts {
            self.clear_view();
        }
    }
}

fn format_subtitle(value: &str, label: &str) -> String {
    if label.is_empty() {
        value.to_owned()
    } else {
        format!("{value} \u{00B7} {label}")
    }
}

fn validate_records(records: &[ContactInput<'_>]) -> Result<(), Error> {
    if records.len() > MAX_CONTACT_VALUES {
        return Err(Error::InvalidArgument {
            what: "contacts count",
        });
    }
    let mut seen_tokens = HashSet::with_capacity(records.len());
    for rec in records {
        if !valid_token(rec.token) || !seen_tokens.insert(rec.token) {
            return Err(Error::InvalidArgument {
                what: "contact token",
            });
        }
        if rec.name.is_empty() || rec.name.len() > MAX_CONTACT_TEXT_BYTES {
            return Err(Error::InvalidArgument {
                what: "contact name",
            });
        }
        if rec.organization.len() > MAX_CONTACT_TEXT_BYTES {
            return Err(Error::InvalidArgument {
                what: "contact organization",
            });
        }
        if rec.nickname.len() > MAX_CONTACT_TEXT_BYTES {
            return Err(Error::InvalidArgument {
                what: "contact nickname",
            });
        }
        if rec.value.is_empty() || rec.value.len() > MAX_CONTACT_TEXT_BYTES {
            return Err(Error::InvalidArgument {
                what: "contact value",
            });
        }
        if rec.label.len() > MAX_CONTACT_TEXT_BYTES {
            return Err(Error::InvalidArgument {
                what: "contact label",
            });
        }
    }
    Ok(())
}

fn valid_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= MAX_CONTACT_TOKEN_BYTES
        && token
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.')
}
