//! Keycap rendering and GDK key matching for `flash_core::row_actions::Shortcut`.

use flash_core::row_actions::{
    SHORTCUT_MOD_ALT, SHORTCUT_MOD_CONTROL, SHORTCUT_MOD_PRIMARY, SHORTCUT_MOD_SHIFT, Shortcut,
    ShortcutKey,
};
use gtk4::gdk;

/// Keycap glyphs matching macOS `ShortcutText.swift`.
pub const PRIMARY_GLYPH: &str = "⌘";
pub const CTRL_GLYPH: &str = "⌃";
pub const ALT_GLYPH: &str = "⌥";
pub const SHIFT_GLYPH: &str = "⇧";
pub const ENTER_GLYPH: &str = "↵";
pub const BACKSPACE_GLYPH: &str = "⌫";
pub const TAB_GLYPH: &str = "⇥";
pub const SPACE_GLYPH: &str = "Space";

/// Renders a shortcut as individual keycap labels in macOS display order (`⌃ ⌥ ⇧ ⌘ Key`).
pub fn render_keycaps(shortcut: &Shortcut) -> Vec<String> {
    let mut caps = Vec::with_capacity(5);
    if shortcut.mods & SHORTCUT_MOD_CONTROL != 0 {
        caps.push(CTRL_GLYPH.to_owned());
    }
    if shortcut.mods & SHORTCUT_MOD_ALT != 0 {
        caps.push(ALT_GLYPH.to_owned());
    }
    if shortcut.mods & SHORTCUT_MOD_SHIFT != 0 {
        caps.push(SHIFT_GLYPH.to_owned());
    }
    if shortcut.mods & SHORTCUT_MOD_PRIMARY != 0 {
        caps.push(PRIMARY_GLYPH.to_owned());
    }
    caps.push(render_key(shortcut.key));
    caps
}

/// Renders the tertiary action shortcut (`⌥↵`).
pub fn tertiary_keycaps() -> Vec<String> {
    vec![ALT_GLYPH.to_owned(), ENTER_GLYPH.to_owned()]
}

fn render_key(key: ShortcutKey) -> String {
    match key {
        ShortcutKey::Enter => ENTER_GLYPH.to_owned(),
        ShortcutKey::Backspace => BACKSPACE_GLYPH.to_owned(),
        ShortcutKey::ArrowUp => "↑".to_owned(),
        ShortcutKey::ArrowDown => "↓".to_owned(),
        ShortcutKey::ArrowLeft => "←".to_owned(),
        ShortcutKey::ArrowRight => "→".to_owned(),
        ShortcutKey::BracketLeft => "[".to_owned(),
        ShortcutKey::BracketRight => "]".to_owned(),
        ShortcutKey::Tab => TAB_GLYPH.to_owned(),
        ShortcutKey::Space => SPACE_GLYPH.to_owned(),
        ShortcutKey::Digit(d) => char::from(d).to_string(),
        ShortcutKey::Function(n) => format!("F{n}"),
        ShortcutKey::Letter(l) => char::from(l).to_string(),
    }
}

/// Converts a GDK keyval into a `ShortcutKey` when it maps to one of the core's keys.
pub fn keyval_to_shortcut_key(keyval: gdk::Key) -> Option<ShortcutKey> {
    match keyval {
        gdk::Key::Return | gdk::Key::KP_Enter => Some(ShortcutKey::Enter),
        gdk::Key::BackSpace => Some(ShortcutKey::Backspace),
        gdk::Key::Up | gdk::Key::KP_Up => Some(ShortcutKey::ArrowUp),
        gdk::Key::Down | gdk::Key::KP_Down => Some(ShortcutKey::ArrowDown),
        gdk::Key::Left | gdk::Key::KP_Left => Some(ShortcutKey::ArrowLeft),
        gdk::Key::Right | gdk::Key::KP_Right => Some(ShortcutKey::ArrowRight),
        gdk::Key::bracketleft => Some(ShortcutKey::BracketLeft),
        gdk::Key::bracketright => Some(ShortcutKey::BracketRight),
        gdk::Key::Tab | gdk::Key::ISO_Left_Tab => Some(ShortcutKey::Tab),
        gdk::Key::space => Some(ShortcutKey::Space),
        gdk::Key::F1 => Some(ShortcutKey::Function(1)),
        gdk::Key::F2 => Some(ShortcutKey::Function(2)),
        gdk::Key::F3 => Some(ShortcutKey::Function(3)),
        gdk::Key::F4 => Some(ShortcutKey::Function(4)),
        gdk::Key::F5 => Some(ShortcutKey::Function(5)),
        gdk::Key::F6 => Some(ShortcutKey::Function(6)),
        gdk::Key::F7 => Some(ShortcutKey::Function(7)),
        gdk::Key::F8 => Some(ShortcutKey::Function(8)),
        gdk::Key::F9 => Some(ShortcutKey::Function(9)),
        gdk::Key::F10 => Some(ShortcutKey::Function(10)),
        gdk::Key::F11 => Some(ShortcutKey::Function(11)),
        gdk::Key::F12 => Some(ShortcutKey::Function(12)),
        other => {
            let ch = other.to_unicode()?;
            if ch.is_ascii_digit() {
                Some(ShortcutKey::Digit(ch as u8))
            } else if ch.is_ascii_alphabetic() {
                Some(ShortcutKey::Letter(ch.to_ascii_uppercase() as u8))
            } else {
                None
            }
        }
    }
}

/// Returns `true` when `(keyval, mods)` matches `shortcut`.
///
/// On Linux both `Super` and `Ctrl` serve as `SHORTCUT_MOD_PRIMARY`, matching `input.rs`.
/// When a shortcut explicitly requires `SHORTCUT_MOD_CONTROL` as well as `PRIMARY`, both
/// `Super` and `Ctrl` must be held.
pub fn matches_shortcut(keyval: gdk::Key, mods: gdk::ModifierType, shortcut: &Shortcut) -> bool {
    let Some(key) = keyval_to_shortcut_key(keyval) else {
        return false;
    };
    if key != shortcut.key {
        return false;
    }

    let super_held = mods.contains(gdk::ModifierType::SUPER_MASK);
    let ctrl_held = mods.contains(gdk::ModifierType::CONTROL_MASK);
    let alt_held = mods.contains(gdk::ModifierType::ALT_MASK);
    let shift_held = mods.contains(gdk::ModifierType::SHIFT_MASK);

    let want_primary = shortcut.mods & SHORTCUT_MOD_PRIMARY != 0;
    let want_ctrl = shortcut.mods & SHORTCUT_MOD_CONTROL != 0;
    let want_alt = shortcut.mods & SHORTCUT_MOD_ALT != 0;
    let want_shift = shortcut.mods & SHORTCUT_MOD_SHIFT != 0;

    if alt_held != want_alt || shift_held != want_shift {
        return false;
    }

    match (want_primary, want_ctrl) {
        (true, true) => super_held && ctrl_held,
        (true, false) => super_held || ctrl_held,
        (false, true) => ctrl_held && !super_held,
        (false, false) => !super_held && !ctrl_held,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_primary_with_super_or_ctrl_and_respects_shift_alt() {
        let copy_name = Shortcut::primary(ShortcutKey::Letter(b'C'), SHORTCUT_MOD_SHIFT);
        assert!(matches_shortcut(
            gdk::Key::C,
            gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK,
            &copy_name
        ));
        assert!(matches_shortcut(
            gdk::Key::c,
            gdk::ModifierType::SUPER_MASK | gdk::ModifierType::SHIFT_MASK,
            &copy_name
        ));
        assert!(!matches_shortcut(
            gdk::Key::c,
            gdk::ModifierType::CONTROL_MASK,
            &copy_name
        ));
        assert!(!matches_shortcut(
            gdk::Key::c,
            gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::SHIFT_MASK
                | gdk::ModifierType::ALT_MASK,
            &copy_name
        ));

        let both = Shortcut::primary(ShortcutKey::Letter(b'X'), SHORTCUT_MOD_CONTROL);
        assert!(!matches_shortcut(
            gdk::Key::x,
            gdk::ModifierType::CONTROL_MASK,
            &both
        ));
        assert!(matches_shortcut(
            gdk::Key::x,
            gdk::ModifierType::SUPER_MASK | gdk::ModifierType::CONTROL_MASK,
            &both
        ));
    }

    #[test]
    fn renders_keycaps_in_macos_order() {
        let sc = Shortcut::primary(
            ShortcutKey::Letter(b'P'),
            SHORTCUT_MOD_SHIFT | SHORTCUT_MOD_ALT,
        );
        assert_eq!(render_keycaps(&sc), vec!["⌥", "⇧", "⌘", "P"]);
    }
}
