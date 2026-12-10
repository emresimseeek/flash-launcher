//! C-compatible types for personal OS data feeds (`Scope::Contacts`, `Scope::Reminders`,
//! `Scope::ReminderAdd`, `Scope::AppNotes`, and `Scope::AppNoteCreate`).

use super::FlashStr;

/// Built-in plugin id for Contacts (`FLASH_SCOPE_CONTACTS`).
pub const FLASH_PLUGIN_CONTACTS: u16 = 53;
/// Built-in plugin id for Reminders (`FLASH_SCOPE_REMINDERS`).
pub const FLASH_PLUGIN_REMINDERS: u16 = 54;
/// Tail plugin id for the `Add Reminder` row appended in Reminders scopes.
pub const FLASH_PLUGIN_REMINDERS_TAIL: u16 = 55;
/// Built-in plugin id for OS notes (`FLASH_SCOPE_APP_NOTES`).
pub const FLASH_PLUGIN_APP_NOTES: u16 = 56;
/// Tail plugin id for the `Create Apple Note` / `Create Note` row; never learns or accepts shortcuts.
pub const FLASH_PLUGIN_APP_NOTES_TAIL: u16 = 57;

const _: () = assert!(FLASH_PLUGIN_CONTACTS == flash_core::abi::PluginId::CONTACTS);
const _: () = assert!(FLASH_PLUGIN_REMINDERS == flash_core::abi::PluginId::REMINDERS);
const _: () = assert!(FLASH_PLUGIN_REMINDERS_TAIL == flash_core::abi::PluginId::REMINDERS_TAIL);
const _: () = assert!(FLASH_PLUGIN_APP_NOTES == flash_core::abi::PluginId::APP_NOTES);
const _: () = assert!(FLASH_PLUGIN_APP_NOTES_TAIL == flash_core::abi::PluginId::APP_NOTES_TAIL);

/// `FlashContactRecord.value_kind` for an email address (`mailto:` / `facetime:`).
pub const FLASH_CONTACT_VALUE_EMAIL: u32 = 1;
/// `FlashContactRecord.value_kind` for a phone number (`tel:` / `facetime:`).
pub const FLASH_CONTACT_VALUE_PHONE: u32 = 2;

/// Maximum records accepted in one `flash_contacts_set` feed (`50_000`).
pub const FLASH_CONTACT_MAX_VALUES: u32 = 50_000;
/// Maximum UTF-8 byte length of any contact text field (`512`).
pub const FLASH_CONTACT_MAX_TEXT_BYTES: u32 = 512;
/// Maximum ASCII byte length of a per-show contact token (`32`).
pub const FLASH_CONTACT_MAX_TOKEN_BYTES: u32 = 32;

const _: () = assert!(FLASH_CONTACT_MAX_VALUES as usize == flash_core::MAX_CONTACT_VALUES);
const _: () = assert!(FLASH_CONTACT_MAX_TEXT_BYTES as usize == flash_core::MAX_CONTACT_TEXT_BYTES);
const _: () =
    assert!(FLASH_CONTACT_MAX_TOKEN_BYTES as usize == flash_core::MAX_CONTACT_TOKEN_BYTES);
const _: () = assert!(FLASH_CONTACT_VALUE_EMAIL == flash_core::ContactValueKind::Email as u32);
const _: () = assert!(FLASH_CONTACT_VALUE_PHONE == flash_core::ContactValueKind::Phone as u32);

/// Sentinel `due_local_day` meaning no due date is attached (`INT32_MIN`).
pub const FLASH_NO_LOCAL_DAY: i32 = i32::MIN;
/// Sentinel `due_local_minute` meaning a date has no time of day (`0xFFFF`).
pub const FLASH_NO_LOCAL_MINUTE: u32 = 0xFFFF;
/// `FlashReminderRecord.flags` bit marking a reminder completed while the panel remains open.
pub const FLASH_REMINDER_FLAG_COMPLETED: u16 = 1;

/// Maximum reminder records accepted in one `flash_reminders_set` feed (`20_000`).
pub const FLASH_REMINDER_MAX_COUNT: u32 = 20_000;
/// Maximum UTF-8 byte length of a reminder title (`1024`).
pub const FLASH_REMINDER_MAX_TITLE_BYTES: u32 = 1024;
/// Maximum UTF-8 byte length of a reminder list name or `default_list` (`512`).
pub const FLASH_REMINDER_MAX_LIST_BYTES: u32 = 512;
/// Maximum ASCII byte length of a per-show reminder token (`32`).
pub const FLASH_REMINDER_MAX_TOKEN_BYTES: u32 = 32;
/// Maximum day offset from `today_local_day` (`36_525` days, ~100 years).
pub const FLASH_REMINDER_MAX_DAY_DISTANCE: i32 = 36_525;

const _: () = assert!(FLASH_NO_LOCAL_DAY == flash_core::NO_LOCAL_DAY);
const _: () = assert!(FLASH_NO_LOCAL_MINUTE == flash_core::NO_LOCAL_MINUTE_U32);
const _: () = assert!(FLASH_REMINDER_FLAG_COMPLETED == flash_core::REMINDER_FLAG_COMPLETED);

/// `FlashAppNoteRecord.flags` bit marking a password-protected note.
pub const FLASH_APP_NOTE_FLAG_LOCKED: u16 = 1;
/// Maximum note records accepted in one `flash_app_notes_set` feed (`50_000`).
pub const FLASH_APP_NOTE_MAX_COUNT: u32 = 50_000;
/// Maximum UTF-8 byte length of a note title or typed create text (`1024`).
pub const FLASH_APP_NOTE_MAX_TEXT_BYTES: u32 = 1024;
/// Maximum UTF-8 byte length of a note folder name or `default_folder` (`512`).
pub const FLASH_APP_NOTE_MAX_LIST_BYTES: u32 = 512;
/// Maximum ASCII byte length of a per-show note token (`32`).
pub const FLASH_APP_NOTE_MAX_TOKEN_BYTES: u32 = 32;
/// Maximum day offset from `today_local_day` (`36_525` days, ~100 years).
pub const FLASH_APP_NOTE_MAX_DAY_DISTANCE: i32 = 36_525;

const _: () = assert!(FLASH_APP_NOTE_FLAG_LOCKED == flash_core::APP_NOTE_FLAG_LOCKED);
const _: () = assert!(FLASH_APP_NOTE_MAX_COUNT as usize == flash_core::MAX_APP_NOTES);
const _: () =
    assert!(FLASH_APP_NOTE_MAX_TEXT_BYTES as usize == flash_core::MAX_APP_NOTE_TEXT_BYTES);
const _: () =
    assert!(FLASH_APP_NOTE_MAX_LIST_BYTES as usize == flash_core::MAX_APP_NOTE_LIST_BYTES);
const _: () =
    assert!(FLASH_APP_NOTE_MAX_TOKEN_BYTES as usize == flash_core::MAX_APP_NOTE_TOKEN_BYTES);
const _: () = assert!(FLASH_APP_NOTE_MAX_DAY_DISTANCE == flash_core::MAX_DAY_DISTANCE);
const _: () = assert!(FLASH_REMINDER_MAX_COUNT as usize == flash_core::MAX_REMINDERS);
const _: () =
    assert!(FLASH_REMINDER_MAX_TITLE_BYTES as usize == flash_core::MAX_REMINDER_TITLE_BYTES);
const _: () =
    assert!(FLASH_REMINDER_MAX_LIST_BYTES as usize == flash_core::MAX_REMINDER_LIST_BYTES);
const _: () =
    assert!(FLASH_REMINDER_MAX_TOKEN_BYTES as usize == flash_core::MAX_REMINDER_TOKEN_BYTES);
const _: () = assert!(FLASH_REMINDER_MAX_DAY_DISTANCE == flash_core::MAX_DAY_DISTANCE);

/// One contact value record handed to `flash_contacts_set` (`104` bytes, align `8`; callers pass
/// `sizeof(FlashContactRecord)` as `record_size`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashContactRecord {
    /// Ephemeral per-show handle (`1..=32` ASCII bytes of `[a-z0-9.]`, unique in one feed); the
    /// first `.`-separated segment identifies the person.
    pub token: FlashStr,
    /// Display name, UTF-8, `1..=512` bytes.
    pub name: FlashStr,
    /// Organization name, UTF-8, `0..=512` bytes.
    pub organization: FlashStr,
    /// Nickname, UTF-8, `0..=512` bytes.
    pub nickname: FlashStr,
    /// Email address or phone number as entered, UTF-8, `1..=512` bytes.
    pub value: FlashStr,
    /// Value label as localized by the OS, UTF-8, `0..=512` bytes.
    pub label: FlashStr,
    /// A `FLASH_CONTACT_VALUE_*` constant; followed by 4 bytes of tail padding.
    pub value_kind: u32,
}

const _: () = assert!(std::mem::size_of::<FlashContactRecord>() == 104);
const _: () = assert!(std::mem::align_of::<FlashContactRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashContactRecord, token) == 0);
const _: () = assert!(std::mem::offset_of!(FlashContactRecord, name) == 16);
const _: () = assert!(std::mem::offset_of!(FlashContactRecord, organization) == 32);
const _: () = assert!(std::mem::offset_of!(FlashContactRecord, nickname) == 48);
const _: () = assert!(std::mem::offset_of!(FlashContactRecord, value) == 64);
const _: () = assert!(std::mem::offset_of!(FlashContactRecord, label) == 80);
const _: () = assert!(std::mem::offset_of!(FlashContactRecord, value_kind) == 96);

/// One reminder record handed inside `FlashReminderFeed` (`56` bytes, align `8`; readers stride
/// by `record_size`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashReminderRecord {
    /// Ephemeral per-show handle (`1..=32` ASCII bytes of `[a-z0-9.]`, unique in one feed).
    pub token: FlashStr,
    /// Reminder title, UTF-8, `0..=1024` bytes; empty displays as `"Untitled Reminder"`.
    pub title: FlashStr,
    /// List name, UTF-8, `1..=512` bytes.
    pub list_name: FlashStr,
    /// Days since 1970-01-01 in the user's current calendar/time zone, or `FLASH_NO_LOCAL_DAY`.
    pub due_local_day: i32,
    /// Minute of day (`0..=1439`), or `FLASH_NO_LOCAL_MINUTE` (`0xFFFF`).
    pub due_local_minute: u16,
    /// Bitmask of `FLASH_REMINDER_FLAG_*`.
    pub flags: u16,
}

const _: () = assert!(std::mem::size_of::<FlashReminderRecord>() == 56);
const _: () = assert!(std::mem::align_of::<FlashReminderRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashReminderRecord, token) == 0);
const _: () = assert!(std::mem::offset_of!(FlashReminderRecord, title) == 16);
const _: () = assert!(std::mem::offset_of!(FlashReminderRecord, list_name) == 32);
const _: () = assert!(std::mem::offset_of!(FlashReminderRecord, due_local_day) == 48);
const _: () = assert!(std::mem::offset_of!(FlashReminderRecord, due_local_minute) == 52);
const _: () = assert!(std::mem::offset_of!(FlashReminderRecord, flags) == 54);

/// Replacement reminders feed passed to `flash_reminders_set` (`56` bytes, align `8`; grows only
/// at its end, led by `struct_size`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashReminderFeed {
    /// `sizeof(FlashReminderFeed)`; must be at least `56`.
    pub struct_size: u32,
    /// App's local civil day (days since 1970-01-01; never `FLASH_NO_LOCAL_DAY`).
    pub today_local_day: i32,
    /// App's local minute of day (`0..=1439`), followed by 4 bytes of padding on 64-bit targets.
    pub now_local_minute: u32,
    /// Default reminder list name (`0..=512` UTF-8 bytes) shown under Add Reminder.
    pub default_list: FlashStr,
    /// Pointer to `count` records laid out `record_size` bytes apart; may be NULL when `count == 0`.
    pub records: *const FlashReminderRecord,
    /// Number of records (`0..=20_000`).
    pub count: usize,
    /// Byte stride per record; must be at least `sizeof(FlashReminderRecord)` (`56`).
    pub record_size: usize,
}

const _: () = assert!(std::mem::size_of::<FlashReminderFeed>() == 56);
const _: () = assert!(std::mem::align_of::<FlashReminderFeed>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashReminderFeed, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashReminderFeed, today_local_day) == 4);
const _: () = assert!(std::mem::offset_of!(FlashReminderFeed, now_local_minute) == 8);
const _: () = assert!(std::mem::offset_of!(FlashReminderFeed, default_list) == 16);
const _: () = assert!(std::mem::offset_of!(FlashReminderFeed, records) == 32);
const _: () = assert!(std::mem::offset_of!(FlashReminderFeed, count) == 40);
const _: () = assert!(std::mem::offset_of!(FlashReminderFeed, record_size) == 48);

/// One note record handed inside `FlashAppNoteFeed` (`56` bytes, align `8`; readers stride by
/// `record_size`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashAppNoteRecord {
    /// Ephemeral per-show handle (`1..=32` ASCII bytes of `[a-z0-9.]`, unique in one feed).
    pub token: FlashStr,
    /// Note title, UTF-8, `0..=1024` bytes; empty displays as `"Untitled Note"`.
    pub title: FlashStr,
    /// Folder name, UTF-8, `0..=512` bytes; may be empty.
    pub folder: FlashStr,
    /// Days since 1970-01-01 in the user's current calendar/time zone, or `FLASH_NO_LOCAL_DAY`.
    pub modified_local_day: i32,
    /// Minute of day (`0..=1439`), or `FLASH_NO_LOCAL_MINUTE` (`0xFFFF`).
    pub modified_local_minute: u16,
    /// Bitmask of `FLASH_APP_NOTE_FLAG_*`.
    pub flags: u16,
}

const _: () = assert!(std::mem::size_of::<FlashAppNoteRecord>() == 56);
const _: () = assert!(std::mem::align_of::<FlashAppNoteRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteRecord, token) == 0);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteRecord, title) == 16);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteRecord, folder) == 32);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteRecord, modified_local_day) == 48);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteRecord, modified_local_minute) == 52);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteRecord, flags) == 54);

/// Replacement notes feed passed to `flash_app_notes_set` (`56` bytes, align `8`; grows only at its
/// end, led by `struct_size`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashAppNoteFeed {
    /// `sizeof(FlashAppNoteFeed)`; must be at least `56`.
    pub struct_size: u32,
    /// App's local civil day (days since 1970-01-01; never `FLASH_NO_LOCAL_DAY`).
    pub today_local_day: i32,
    /// App's local minute of day (`0..=1439`), followed by 4 bytes of padding on 64-bit targets.
    pub now_local_minute: u32,
    /// Default folder name (`0..=512` UTF-8 bytes) shown under Create Apple Note.
    pub default_folder: FlashStr,
    /// Pointer to `count` records laid out `record_size` bytes apart; may be NULL when `count == 0`.
    pub records: *const FlashAppNoteRecord,
    /// Number of records (`0..=50_000`).
    pub count: usize,
    /// Byte stride per record; must be at least `sizeof(FlashAppNoteRecord)` (`56`).
    pub record_size: usize,
}

const _: () = assert!(std::mem::size_of::<FlashAppNoteFeed>() == 56);
const _: () = assert!(std::mem::align_of::<FlashAppNoteFeed>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteFeed, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteFeed, today_local_day) == 4);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteFeed, now_local_minute) == 8);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteFeed, default_folder) == 16);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteFeed, records) == 32);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteFeed, count) == 40);
const _: () = assert!(std::mem::offset_of!(FlashAppNoteFeed, record_size) == 48);
