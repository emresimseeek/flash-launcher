//! Decoders for `flash-core` list blocks (`command_list`, `fallback_list`) and hotkey formatting.

use gtk4::gdk;

const LIST_HEADER_LEN: usize = 24;
const LIST_LAYOUT_VERSION: u32 = 1;
const FALLBACK_FLAG_HIDDEN: u32 = 1;

#[derive(Debug, Clone)]
pub struct CommandInfo {
    pub item_key: String,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct FallbackInfo {
    pub item_key: String,
    pub title: String,
    pub kind: u32,
    pub hidden: bool,
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn read_text(bytes: &[u8], text_offset: usize, field_offset: usize) -> Option<String> {
    let rel = read_u32(bytes, field_offset)? as usize;
    let len = read_u32(bytes, field_offset + 4)? as usize;
    let start = text_offset.checked_add(rel)?;
    let end = start.checked_add(len)?;
    let raw = bytes.get(start..end)?;
    Some(String::from_utf8_lossy(raw).into_owned())
}

pub fn decode_commands(bytes: &[u8]) -> Vec<CommandInfo> {
    if bytes.len() < LIST_HEADER_LEN || read_u32(bytes, 0) != Some(LIST_LAYOUT_VERSION) {
        return Vec::new();
    }
    let count = read_u32(bytes, 4).unwrap_or(0) as usize;
    let rec_size = read_u32(bytes, 8).unwrap_or(0) as usize;
    let text_offset = read_u32(bytes, 16).unwrap_or(0) as usize;
    if rec_size < 32 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (Some(item_key), Some(title)) = (
            read_text(bytes, text_offset, base),
            read_text(bytes, text_offset, base + 8),
        ) else {
            break;
        };
        out.push(CommandInfo { item_key, title });
    }
    out
}

pub fn decode_fallbacks(bytes: &[u8]) -> Vec<FallbackInfo> {
    if bytes.len() < LIST_HEADER_LEN || read_u32(bytes, 0) != Some(LIST_LAYOUT_VERSION) {
        return Vec::new();
    }
    let count = read_u32(bytes, 4).unwrap_or(0) as usize;
    let rec_size = read_u32(bytes, 8).unwrap_or(0) as usize;
    let text_offset = read_u32(bytes, 16).unwrap_or(0) as usize;
    if rec_size < 24 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (Some(item_key), Some(title), Some(kind), Some(flags)) = (
            read_text(bytes, text_offset, base),
            read_text(bytes, text_offset, base + 8),
            read_u32(bytes, base + 16),
            read_u32(bytes, base + 20),
        ) else {
            break;
        };
        out.push(FallbackInfo {
            item_key,
            title,
            kind,
            hidden: flags & FALLBACK_FLAG_HIDDEN != 0,
        });
    }
    out
}

/// Splits a core canonical hotkey combo (e.g. `"alt+Space"`, `"shift+cmd+KeyK"`) into display keycap tokens.
pub fn combo_tokens(combo: &str) -> Vec<String> {
    let trimmed = combo.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed
        .split('+')
        .filter(|s| !s.is_empty())
        .map(|part| match part {
            "ctrl" | "control" => "Ctrl".to_owned(),
            "alt" | "option" | "opt" => "Alt".to_owned(),
            "shift" => "Shift".to_owned(),
            "cmd" | "super" | "meta" | "command" => "Super".to_owned(),
            "Space" | "space" => "Space".to_owned(),
            "Enter" | "Return" | "enter" => "Enter".to_owned(),
            "Escape" | "esc" => "Esc".to_owned(),
            "Tab" | "tab" => "Tab".to_owned(),
            "Backspace" | "backspace" => "Backspace".to_owned(),
            "Delete" | "delete" => "Delete".to_owned(),
            "Insert" => "Insert".to_owned(),
            "Home" => "Home".to_owned(),
            "End" => "End".to_owned(),
            "PageUp" => "PgUp".to_owned(),
            "PageDown" => "PgDn".to_owned(),
            "ArrowUp" => "Up".to_owned(),
            "ArrowDown" => "Down".to_owned(),
            "ArrowLeft" => "Left".to_owned(),
            "ArrowRight" => "Right".to_owned(),
            "Minus" => "-".to_owned(),
            "Equal" => "=".to_owned(),
            "BracketLeft" => "[".to_owned(),
            "BracketRight" => "]".to_owned(),
            "Backslash" | "IntlBackslash" => "\\".to_owned(),
            "Semicolon" => ";".to_owned(),
            "Quote" => "'".to_owned(),
            "Backquote" => "`".to_owned(),
            "Comma" => ",".to_owned(),
            "Period" => ".".to_owned(),
            "Slash" => "/".to_owned(),
            "PrintScreen" => "PrtSc".to_owned(),
            "NumpadAdd" => "Num+".to_owned(),
            "NumpadSubtract" => "Num-".to_owned(),
            "NumpadMultiply" => "Num*".to_owned(),
            "NumpadDivide" => "Num/".to_owned(),
            "NumpadDecimal" => "Num.".to_owned(),
            "NumpadEnter" => "NumEnter".to_owned(),
            other if other.starts_with("Key") && other.len() == 4 => other[3..].to_owned(),
            other if other.starts_with("Digit") && other.len() == 6 => other[5..].to_owned(),
            other if other.starts_with("Numpad") && other.len() == 7 => {
                format!("Num{}", &other[6..])
            }
            other if other.len() == 1 => other.to_ascii_uppercase(),
            other => other.to_owned(),
        })
        .collect()
}

/// Converts a GTK key event into the core's canonical W3C hotkey grammar
/// (`ctrl+alt+shift+cmd+<Code>`, e.g. `"alt+Space"`, `"shift+cmd+KeyK"`).
/// Returns `None` for bare modifier presses or non-function keys without a modifier.
pub fn key_event_to_combo(keyval: gdk::Key, mods: gdk::ModifierType) -> Option<String> {
    let key_code = gdk_key_to_w3c_code(keyval)?;
    let mut parts = Vec::with_capacity(5);
    if mods.contains(gdk::ModifierType::CONTROL_MASK) {
        parts.push("ctrl");
    }
    if mods.contains(gdk::ModifierType::ALT_MASK) {
        parts.push("alt");
    }
    if mods.contains(gdk::ModifierType::SHIFT_MASK) {
        parts.push("shift");
    }
    if mods.contains(gdk::ModifierType::SUPER_MASK) || mods.contains(gdk::ModifierType::META_MASK) {
        parts.push("cmd");
    }
    parts.push(key_code);
    flash_core::hotkey::canonical(&parts.join("+")).ok()
}

fn gdk_key_to_w3c_code(keyval: gdk::Key) -> Option<&'static str> {
    match keyval {
        gdk::Key::Shift_L
        | gdk::Key::Shift_R
        | gdk::Key::Control_L
        | gdk::Key::Control_R
        | gdk::Key::Alt_L
        | gdk::Key::Alt_R
        | gdk::Key::Meta_L
        | gdk::Key::Meta_R
        | gdk::Key::Super_L
        | gdk::Key::Super_R
        | gdk::Key::Caps_Lock
        | gdk::Key::ISO_Level3_Shift => None,
        gdk::Key::space => Some("Space"),
        gdk::Key::Return => Some("Enter"),
        gdk::Key::KP_Enter => Some("NumpadEnter"),
        gdk::Key::Tab | gdk::Key::ISO_Left_Tab => Some("Tab"),
        gdk::Key::Escape => Some("Escape"),
        gdk::Key::BackSpace => Some("Backspace"),
        gdk::Key::Delete => Some("Delete"),
        gdk::Key::Insert => Some("Insert"),
        gdk::Key::Home => Some("Home"),
        gdk::Key::End => Some("End"),
        gdk::Key::Page_Up => Some("PageUp"),
        gdk::Key::Page_Down => Some("PageDown"),
        gdk::Key::Up | gdk::Key::KP_Up => Some("ArrowUp"),
        gdk::Key::Down | gdk::Key::KP_Down => Some("ArrowDown"),
        gdk::Key::Left | gdk::Key::KP_Left => Some("ArrowLeft"),
        gdk::Key::Right | gdk::Key::KP_Right => Some("ArrowRight"),
        gdk::Key::minus => Some("Minus"),
        gdk::Key::equal => Some("Equal"),
        gdk::Key::bracketleft => Some("BracketLeft"),
        gdk::Key::bracketright => Some("BracketRight"),
        gdk::Key::backslash => Some("Backslash"),
        gdk::Key::semicolon => Some("Semicolon"),
        gdk::Key::apostrophe => Some("Quote"),
        gdk::Key::grave => Some("Backquote"),
        gdk::Key::comma => Some("Comma"),
        gdk::Key::period => Some("Period"),
        gdk::Key::slash => Some("Slash"),
        gdk::Key::Print => Some("PrintScreen"),
        gdk::Key::KP_Add => Some("NumpadAdd"),
        gdk::Key::KP_Subtract => Some("NumpadSubtract"),
        gdk::Key::KP_Multiply => Some("NumpadMultiply"),
        gdk::Key::KP_Divide => Some("NumpadDivide"),
        gdk::Key::KP_Decimal => Some("NumpadDecimal"),
        gdk::Key::KP_0 => Some("Numpad0"),
        gdk::Key::KP_1 => Some("Numpad1"),
        gdk::Key::KP_2 => Some("Numpad2"),
        gdk::Key::KP_3 => Some("Numpad3"),
        gdk::Key::KP_4 => Some("Numpad4"),
        gdk::Key::KP_5 => Some("Numpad5"),
        gdk::Key::KP_6 => Some("Numpad6"),
        gdk::Key::KP_7 => Some("Numpad7"),
        gdk::Key::KP_8 => Some("Numpad8"),
        gdk::Key::KP_9 => Some("Numpad9"),
        gdk::Key::F1 => Some("F1"),
        gdk::Key::F2 => Some("F2"),
        gdk::Key::F3 => Some("F3"),
        gdk::Key::F4 => Some("F4"),
        gdk::Key::F5 => Some("F5"),
        gdk::Key::F6 => Some("F6"),
        gdk::Key::F7 => Some("F7"),
        gdk::Key::F8 => Some("F8"),
        gdk::Key::F9 => Some("F9"),
        gdk::Key::F10 => Some("F10"),
        gdk::Key::F11 => Some("F11"),
        gdk::Key::F12 => Some("F12"),
        gdk::Key::F13 => Some("F13"),
        gdk::Key::F14 => Some("F14"),
        gdk::Key::F15 => Some("F15"),
        gdk::Key::F16 => Some("F16"),
        gdk::Key::F17 => Some("F17"),
        gdk::Key::F18 => Some("F18"),
        gdk::Key::F19 => Some("F19"),
        gdk::Key::F20 => Some("F20"),
        gdk::Key::F21 => Some("F21"),
        gdk::Key::F22 => Some("F22"),
        gdk::Key::F23 => Some("F23"),
        gdk::Key::F24 => Some("F24"),
        gdk::Key::_0 => Some("Digit0"),
        gdk::Key::_1 => Some("Digit1"),
        gdk::Key::_2 => Some("Digit2"),
        gdk::Key::_3 => Some("Digit3"),
        gdk::Key::_4 => Some("Digit4"),
        gdk::Key::_5 => Some("Digit5"),
        gdk::Key::_6 => Some("Digit6"),
        gdk::Key::_7 => Some("Digit7"),
        gdk::Key::_8 => Some("Digit8"),
        gdk::Key::_9 => Some("Digit9"),
        other => match other.to_unicode().map(|c| c.to_ascii_uppercase()) {
            Some('A') => Some("KeyA"),
            Some('B') => Some("KeyB"),
            Some('C') => Some("KeyC"),
            Some('D') => Some("KeyD"),
            Some('E') => Some("KeyE"),
            Some('F') => Some("KeyF"),
            Some('G') => Some("KeyG"),
            Some('H') => Some("KeyH"),
            Some('I') => Some("KeyI"),
            Some('J') => Some("KeyJ"),
            Some('K') => Some("KeyK"),
            Some('L') => Some("KeyL"),
            Some('M') => Some("KeyM"),
            Some('N') => Some("KeyN"),
            Some('O') => Some("KeyO"),
            Some('P') => Some("KeyP"),
            Some('Q') => Some("KeyQ"),
            Some('R') => Some("KeyR"),
            Some('S') => Some("KeyS"),
            Some('T') => Some("KeyT"),
            Some('U') => Some("KeyU"),
            Some('V') => Some("KeyV"),
            Some('W') => Some("KeyW"),
            Some('X') => Some("KeyX"),
            Some('Y') => Some("KeyY"),
            Some('Z') => Some("KeyZ"),
            _ => None,
        },
    }
}

pub fn kind_label(kind: u32) -> &'static str {
    match kind {
        0 => "Application",
        1 => "File",
        2 => "Command",
        3 => "Clipboard",
        4 => "Snippet",
        5 => "Calculator",
        6 => "Quicklink",
        7 => "Folder",
        8 => "Plugin",
        _ => "Item",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_encodes_hotkey_combos() {
        assert_eq!(combo_tokens("alt+Space"), vec!["Alt", "Space"]);
        assert_eq!(combo_tokens("shift+cmd+KeyK"), vec!["Shift", "Super", "K"]);
        assert_eq!(
            key_event_to_combo(gdk::Key::space, gdk::ModifierType::ALT_MASK).as_deref(),
            Some("alt+Space")
        );
        assert_eq!(
            key_event_to_combo(
                gdk::Key::k,
                gdk::ModifierType::SUPER_MASK | gdk::ModifierType::SHIFT_MASK
            )
            .as_deref(),
            Some("shift+cmd+KeyK")
        );
        assert_eq!(
            key_event_to_combo(gdk::Key::F12, gdk::ModifierType::empty()).as_deref(),
            Some("F12")
        );
        assert_eq!(
            key_event_to_combo(gdk::Key::a, gdk::ModifierType::empty()),
            None
        );
    }
}
