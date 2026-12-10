//! Row formatting, item-key parsing, and row actions for calculator history entries.

use crate::abi::{Pick, RecordKind};
use crate::clock::age_of;
use crate::error::Error;
use crate::plugin::{Row, RowScratch};
use crate::plugins::clipboard::{hex, parse_hex};
use crate::row_actions::{
    ActionSpec, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowActionKind,
    Shortcut, ShortcutKey,
};

use super::mirror::CalcHistoryEntry;

/// Prefix of every calculator history stable id (`history:<64-char lowercase hex>`).
pub(crate) const STABLE_ID_PREFIX: &str = "history:";
/// Prefix of every calculator history item key (`calc_history:history:<64-char lowercase hex>`).
const ITEM_KEY_PREFIX: &str = "calc_history:history:";

/// Row actions for a calculator history entry: Copy Answer, Paste, and Delete Entry.
pub(crate) const ACTIONS: &[ActionSpec] = &[
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Answer",
        "Copy Answer",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Paste",
        "Paste",
    )),
    ActionSpec::Fixed(
        RowAction::other(
            RowActionKind::DeleteCalcEntry,
            Some(Shortcut::primary(ShortcutKey::Backspace, 0)),
            "Delete Entry",
        )
        .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE),
    ),
];

/// Builds the stable id `"history:<64-char lowercase hex>"` for `hash`.
pub(crate) fn format_stable_id(hash: &[u8; 32]) -> String {
    let mut id = String::with_capacity(STABLE_ID_PREFIX.len() + 64);
    id.push_str(STABLE_ID_PREFIX);
    id.push_str(&hex(hash));
    id
}

/// Parses a full calculator history item key (`"calc_history:history:<64-char lowercase hex>"`).
/// Any other prefix, length, or non-lowercase-hex byte is [`Error::InvalidArgument`].
pub(crate) fn parse_item_key(item_key: &str) -> Result<[u8; 32], Error> {
    let hex_part = item_key
        .strip_prefix(ITEM_KEY_PREFIX)
        .ok_or(Error::InvalidArgument { what: "item_key" })?;
    parse_hex(hex_part).ok_or(Error::InvalidArgument { what: "item_key" })
}

/// Formats one history entry into `scratch` and returns a borrowed [`Row`].
pub(crate) fn build_row<'a>(
    entry: &'a CalcHistoryEntry,
    now_ms: i64,
    scratch: &'a mut RowScratch,
) -> Row<'a> {
    age_of(now_ms, entry.used_at, &mut scratch.accessory);
    scratch.arg.clear();
    scratch.arg.push_str(&entry.answer);
    scratch.arg.push('\n');
    scratch.arg.push_str(&entry.expression);
    Row {
        kind: RecordKind::Calc,
        title: &entry.answer,
        subtitle: &entry.expression,
        icon_key: "",
        accessory: &scratch.accessory,
        stable_id: &entry.stable_id,
        title_is_key: false,
        arg: &scratch.arg,
    }
}
