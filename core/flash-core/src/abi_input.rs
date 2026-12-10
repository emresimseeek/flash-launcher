//! Text-input and key-expansion ABI enums and constants shared with the C bridge.
//! All values are append-only.

/// Where the held text input came from. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextSource {
    /// Text the app read from the front app's selection.
    Selection = 1,
    /// The core takes its newest text clip; the caller passes empty text.
    ClipboardHistory = 2,
}

impl TextSource {
    /// The source with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<TextSource> {
        match value {
            1 => Some(TextSource::Selection),
            2 => Some(TextSource::ClipboardHistory),
            _ => None,
        }
    }
}

/// The most UTF-8 bytes a text input may hold (1 MiB): covers ~500 pages of prose while keeping
/// the heaviest transform (Sort Lines) in milliseconds.
pub const TEXT_INPUT_MAX_BYTES: usize = 1_048_576;
/// The most UTF-8 bytes a text transform result may produce (3 MiB): three times the input cap,
/// matching the largest UTF-8 byte growth of any Unicode case mapping (U+0390, 2 bytes -> 6 bytes).
pub const TEXT_RESULT_MAX_BYTES: usize = 3 * TEXT_INPUT_MAX_BYTES;
/// Text-input flag: the user prefers Turkish or Azerbaijani, so include the Turkish case rows.
pub const TEXT_INPUT_FLAG_TURKISH: u32 = 1;
/// Text-input flag: the selection cannot take a paste, so a transform's Primary action copies.
pub const TEXT_INPUT_FLAG_NOT_EDITABLE: u32 = 2;
/// Every known text-input flag bit.
pub const TEXT_INPUT_FLAGS_KNOWN: u32 = TEXT_INPUT_FLAG_TURKISH | TEXT_INPUT_FLAG_NOT_EDITABLE;

/// The kind of one typed key. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyKind {
    /// A Unicode scalar, in `ch`.
    Char = 1,
    /// Backspace.
    Backspace = 2,
    /// Return or Enter.
    Enter = 3,
    /// A caret move, a click, IME marked text: anything that ends a word.
    Other = 4,
}

impl KeyKind {
    /// The key kind with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<KeyKind> {
        match value {
            1 => Some(KeyKind::Char),
            2 => Some(KeyKind::Backspace),
            3 => Some(KeyKind::Enter),
            4 => Some(KeyKind::Other),
            _ => None,
        }
    }
}

/// What `flash_key_typed` decided.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DecisionKind {
    /// The key changes nothing for the app.
    None = 0,
    /// The app erases and inserts the expansion.
    Expand = 1,
    /// The app erases `erase` chars, renders `text` with `flash_snippet_render`, and inserts it.
    ExpandTemplate = 2,
    /// Like [`DecisionKind::Expand`], then re-inserts the kept delimiter character.
    ExpandThenKey = 3,
    /// Like [`DecisionKind::ExpandTemplate`], then re-inserts the kept delimiter character.
    ExpandTemplateThenKey = 4,
    /// Opens the arguments prompt for the snippet whose decimal id is in `text`.
    ExpandArguments = 5,
    /// Like [`DecisionKind::ExpandArguments`], then re-inserts the kept delimiter character.
    ExpandArgumentsThenKey = 6,
}

impl DecisionKind {
    /// The decision kind with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<DecisionKind> {
        match value {
            0 => Some(DecisionKind::None),
            1 => Some(DecisionKind::Expand),
            2 => Some(DecisionKind::ExpandTemplate),
            3 => Some(DecisionKind::ExpandThenKey),
            4 => Some(DecisionKind::ExpandTemplateThenKey),
            5 => Some(DecisionKind::ExpandArguments),
            6 => Some(DecisionKind::ExpandArgumentsThenKey),
            _ => None,
        }
    }
}

/// How the app inserts an expansion.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExpandMode {
    /// Only with [`DecisionKind::None`]; an expansion never carries it.
    None = 0,
    /// By synthetic key presses.
    Type = 1,
    /// By a clipboard paste.
    Paste = 2,
}

impl ExpandMode {
    /// The mode with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<ExpandMode> {
        match value {
            0 => Some(ExpandMode::None),
            1 => Some(ExpandMode::Type),
            2 => Some(ExpandMode::Paste),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DecisionKind, ExpandMode, KeyKind, TEXT_INPUT_FLAG_NOT_EDITABLE, TEXT_INPUT_FLAG_TURKISH,
        TEXT_INPUT_MAX_BYTES, TextSource,
    };

    #[test]
    fn text_and_key_numbers_are_fixed() {
        assert_eq!(TextSource::Selection as u32, 1);
        assert_eq!(TextSource::ClipboardHistory as u32, 2);
        assert_eq!(TEXT_INPUT_MAX_BYTES, 1_048_576);
        assert_eq!(TEXT_INPUT_FLAG_TURKISH, 1);
        assert_eq!(TEXT_INPUT_FLAG_NOT_EDITABLE, 2);
        let keys = [
            KeyKind::Char,
            KeyKind::Backspace,
            KeyKind::Enter,
            KeyKind::Other,
        ];
        let numbers: Vec<u32> = keys.iter().map(|k| *k as u32).collect();
        assert_eq!(numbers, (1..=4).collect::<Vec<u32>>());
        assert_eq!(
            (
                DecisionKind::None as u32,
                DecisionKind::Expand as u32,
                DecisionKind::ExpandTemplate as u32
            ),
            (0, 1, 2)
        );
        assert_eq!(
            (
                ExpandMode::None as u32,
                ExpandMode::Type as u32,
                ExpandMode::Paste as u32
            ),
            (0, 1, 2)
        );
    }

    #[test]
    fn text_and_key_from_u32_rejects_unknown() {
        assert_eq!(TextSource::from_u32(0), None);
        assert_eq!(TextSource::from_u32(1), Some(TextSource::Selection));
        assert_eq!(TextSource::from_u32(2), Some(TextSource::ClipboardHistory));
        assert_eq!(TextSource::from_u32(3), None);
        assert_eq!(KeyKind::from_u32(0), None);
        assert_eq!(KeyKind::from_u32(1), Some(KeyKind::Char));
        assert_eq!(KeyKind::from_u32(4), Some(KeyKind::Other));
        assert_eq!(KeyKind::from_u32(5), None);
        assert_eq!(DecisionKind::from_u32(0), Some(DecisionKind::None));
        assert_eq!(
            DecisionKind::from_u32(6),
            Some(DecisionKind::ExpandArgumentsThenKey)
        );
        assert_eq!(DecisionKind::from_u32(7), None);
        assert_eq!(ExpandMode::from_u32(0), Some(ExpandMode::None));
        assert_eq!(ExpandMode::from_u32(1), Some(ExpandMode::Type));
        assert_eq!(ExpandMode::from_u32(2), Some(ExpandMode::Paste));
        assert_eq!(ExpandMode::from_u32(3), None);
    }
}
