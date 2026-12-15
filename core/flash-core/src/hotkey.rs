//! Hotkey combos: fixed-order modifiers plus one W3C `KeyboardEvent.code`, so the same
//! physical key is named the same on every layout and both OSes.

/// Longest combo text in UTF-8 bytes; keeps persisted combos bounded.
pub const MAX_COMBO_BYTES: usize = 64;
/// Highest W3C function key number (F1-F24); covers standard and extended keyboards.
pub const MAX_FUNCTION_KEY: u8 = 24;

/// Modifiers in canonical order: ctrl, alt, shift, cmd (the macOS ⌃⌥⇧⌘ order, which is also
/// Windows' Ctrl+Alt+Shift+Win). `cmd` is Command on macOS and the Windows key on Windows.
const MODIFIERS: [&str; 4] = ["ctrl", "alt", "shift", "cmd"];

const NAMED: &[&str] = &[
    "Space",
    "Enter",
    "Tab",
    "Escape",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Minus",
    "Equal",
    "BracketLeft",
    "BracketRight",
    "Backslash",
    "Semicolon",
    "Quote",
    "Backquote",
    "Comma",
    "Period",
    "Slash",
    "IntlBackslash",
    "NumpadAdd",
    "NumpadSubtract",
    "NumpadMultiply",
    "NumpadDivide",
    "NumpadDecimal",
    "NumpadEnter",
    PRINT_SCREEN,
];

/// The one named key that may stand alone, as the function keys do: it is the screen-capture key on Windows.
const PRINT_SCREEN: &str = "PrintScreen";

fn function_key(code: &str) -> bool {
    code.strip_prefix('F')
        .and_then(|n| (!n.starts_with('0')).then_some(n))
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=MAX_FUNCTION_KEY).contains(&n))
}

fn one_char(rest: Option<&str>, accept: impl Fn(u8) -> bool) -> bool {
    rest.is_some_and(|r| r.len() == 1 && r.bytes().all(&accept))
}

fn known_code(code: &str) -> bool {
    one_char(code.strip_prefix("Key"), |b| b.is_ascii_uppercase())
        || one_char(code.strip_prefix("Digit"), |b| b.is_ascii_digit())
        || one_char(code.strip_prefix("Numpad"), |b| b.is_ascii_digit())
        || function_key(code)
        || NAMED.contains(&code)
}

/// The canonical text of `combo`, or why it is refused. The reason never contains the combo.
///
/// `mod+…+code`: lowercase modifiers in any order, each at most once, then exactly one code from
/// the fixed list (case-sensitive). At least one modifier unless the key is F1-F24 or `PrintScreen`; at most 64
/// bytes; no whitespace.
pub fn canonical(combo: &str) -> Result<String, &'static str> {
    if combo.is_empty() || combo.len() > MAX_COMBO_BYTES {
        return Err("a shortcut is 1 to 64 bytes");
    }
    if combo.chars().any(char::is_whitespace) {
        return Err("a shortcut has no spaces");
    }
    let (mods, code) = combo.rsplit_once('+').unwrap_or(("", combo));
    if !known_code(code) {
        return Err("unknown key code");
    }
    let mut held = [false; MODIFIERS.len()];
    if !mods.is_empty() {
        for name in mods.split('+') {
            let i = MODIFIERS
                .iter()
                .position(|m| *m == name)
                .ok_or("unknown modifier")?;
            if std::mem::replace(&mut held[i], true) {
                return Err("a modifier appears twice");
            }
        }
    }
    if !held.contains(&true) && !function_key(code) && code != PRINT_SCREEN {
        return Err("a shortcut needs a modifier unless it is F1-F24 or PrintScreen");
    }
    let mut out = String::with_capacity(combo.len());
    for (name, on) in MODIFIERS.iter().zip(held) {
        if on {
            out.push_str(name);
            out.push('+');
        }
    }
    out.push_str(code);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::canonical;

    #[test]
    fn modifiers_take_the_canonical_order() {
        assert_eq!(canonical("shift+cmd+KeyK").unwrap(), "shift+cmd+KeyK");
        assert_eq!(canonical("cmd+shift+KeyK").unwrap(), "shift+cmd+KeyK");
        assert_eq!(
            canonical("cmd+shift+alt+ctrl+Digit1").unwrap(),
            "ctrl+alt+shift+cmd+Digit1"
        );
        assert_eq!(canonical("alt+Space").unwrap(), "alt+Space");
        assert_eq!(canonical("ctrl+Numpad7").unwrap(), "ctrl+Numpad7");
        assert_eq!(canonical("alt+NumpadEnter").unwrap(), "alt+NumpadEnter");
    }

    #[test]
    fn function_keys_need_no_modifier() {
        assert_eq!(canonical("F5").unwrap(), "F5");
        assert_eq!(canonical("F24").unwrap(), "F24");
        assert_eq!(canonical("F25"), Err("unknown key code"));
        assert_eq!(canonical("F0"), Err("unknown key code"));
        assert_eq!(canonical("F05"), Err("unknown key code"));
        assert_eq!(
            canonical("KeyK"),
            Err("a shortcut needs a modifier unless it is F1-F24 or PrintScreen")
        );
    }

    #[test]
    fn print_screen_may_stand_alone_or_take_modifiers() {
        assert_eq!(canonical("PrintScreen").unwrap(), "PrintScreen");
        assert_eq!(
            canonical("shift+ctrl+PrintScreen").unwrap(),
            "ctrl+shift+PrintScreen"
        );
        assert_eq!(canonical("Printscreen"), Err("unknown key code"));
    }

    #[test]
    fn bad_combos_are_refused() {
        for (bad, reason) in [
            ("", "a shortcut is 1 to 64 bytes"),
            ("cmd+cmd+KeyK", "a modifier appears twice"),
            ("cmd+KeyKK", "unknown key code"),
            ("cmd+k", "unknown key code"),
            ("Cmd+KeyK", "unknown modifier"),
            ("cmd+Keyk", "unknown key code"),
            ("cmd+Hyper", "unknown key code"),
            ("meta+KeyK", "unknown modifier"),
            ("cmd+", "unknown key code"),
            (
                "+KeyK",
                "a shortcut needs a modifier unless it is F1-F24 or PrintScreen",
            ),
            ("cmd++KeyK", "unknown modifier"),
            ("cmd + KeyK", "a shortcut has no spaces"),
            ("cmd+shift", "unknown key code"),
        ] {
            assert_eq!(canonical(bad), Err(reason), "{bad:?}");
        }
        let long = format!("{}KeyK", "ctrl+".repeat(13));
        assert!(long.len() > 64);
        assert_eq!(canonical(&long), Err("a shortcut is 1 to 64 bytes"));
    }

    #[test]
    fn sixty_five_bytes_are_refused_by_length() {
        let combo = format!("ctrl+{}", "x".repeat(60));
        assert_eq!(combo.len(), 65);
        assert_eq!(canonical(&combo), Err("a shortcut is 1 to 64 bytes"));
    }
}
