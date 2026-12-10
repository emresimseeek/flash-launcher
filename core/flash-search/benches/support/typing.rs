//! The seeded key stream of the per-key budgets, shared by the flash-search typing
//! bench and the flash-core snippets bench so both time exactly the same keys.

use std::collections::HashSet;
use std::sync::Arc;

use flash_search::{
    DEFAULT_PASTE_THRESHOLD, Key, KeyWindow, KeywordSet, MAX_KEYWORD_CHARS, paste_facts,
};

use crate::support::SplitMix64;

/// Number of snippets generated for the 1k typing stream and worst-case keyword set.
pub const STREAM_SNIPPETS: usize = 1000;
/// Number of keys generated and replayed in the 1k typing benchmarks.
pub const STREAM_KEYS: usize = 1000;

const SEED: u64 = 0x5EED_F1A5_0000_0006;
const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const DIGITS: &[u8] = b"0123456789";
const SIGILS: [&str; 4] = ["@@", ";", ":", "//"];
const WORDS: [&str; 16] = [
    "the", "meeting", "notes", "are", "in", "shared", "folder", "please", "send", "review",
    "tomorrow", "morning", "thanks", "budget", "draft", "and",
];

/// One snippet of the stream workload.
pub struct Snippet {
    pub name: String,
    pub keyword: String,
    pub text: String,
}

/// The snippets and the 1000 keys typed over them.
pub struct Stream {
    pub snippets: Vec<Snippet>,
    pub keys: Vec<Key>,
}

/// True when the app pastes this text instead of typing it, at the default threshold.
pub fn pastes(text: &str) -> bool {
    flash_search::pastes(paste_facts(text), DEFAULT_PASTE_THRESHOLD)
}

/// 1000 conflict-free keywords of 2-12 scalars (a sigil, lowercase letters, one closing digit: a
/// digit occurs nowhere else, so no keyword can sit inside another before its end), and 1000 keys
/// of prose with ~5% backspaces, an Enter or Other every ~80 keys and one completed keyword per
/// ~100 keys with its echo fed back.
pub fn stream_1k() -> Stream {
    let mut rng = SplitMix64::new(SEED);
    let mut seen = HashSet::new();
    let mut snippets = Vec::with_capacity(STREAM_SNIPPETS);
    while snippets.len() < STREAM_SNIPPETS {
        let sigil = SIGILS[rng.below(SIGILS.len())];
        let letters = rng.below(12 - sigil.chars().count());
        let mut keyword = sigil.to_owned();
        for _ in 0..letters {
            keyword.push(char::from(LETTERS[rng.below(LETTERS.len())]));
        }
        keyword.push(char::from(DIGITS[rng.below(DIGITS.len())]));
        if !seen.insert(keyword.clone()) {
            continue;
        }
        let i = snippets.len();
        // Every tenth one pastes (a line break); the rest are typed back as their echo.
        let text = if i % 10 == 0 {
            format!("Line one of snippet {i}\nline two")
        } else {
            format!("Expansion text {i}.")
        };
        snippets.push(Snippet {
            name: format!("Snippet {i}"),
            keyword,
            text,
        });
    }
    let set = KeywordSet::build(snippets.iter().map(|s| s.keyword.as_str()));
    assert_eq!(
        set.disabled_count(),
        0,
        "the generator made conflicting keywords"
    );
    let texts: Vec<Arc<str>> = snippets
        .iter()
        .map(|s| Arc::from(s.text.as_str()))
        .collect();

    let mut keys = Vec::with_capacity(1100);
    let mut window = KeyWindow::new();
    let push = |keys: &mut Vec<Key>, window: &mut KeyWindow, key: Key| {
        keys.push(key);
        if let Some(fired) = window.key(&set, key) {
            let text = &texts[fired.index as usize];
            let paste = pastes(text);
            window.arm_echo(fired.erase, (!paste).then(|| Arc::clone(text)));
            for _ in 0..fired.erase {
                keys.push(Key::Backspace);
                assert_eq!(window.key(&set, Key::Backspace), None);
            }
            if paste {
                // The app's paste shortcut reaches the monitor as Other.
                keys.push(Key::Other);
                window.key(&set, Key::Other);
            } else {
                for c in text.chars() {
                    keys.push(Key::Char(c));
                    assert_eq!(window.key(&set, Key::Char(c)), None, "an echo re-fired");
                }
            }
        }
    };
    let mut next_fire = 90 + rng.below(20);
    let mut next_break = 70 + rng.below(20);
    while keys.len() < STREAM_KEYS {
        if keys.len() >= next_fire {
            let snippet = &snippets[rng.below(snippets.len())];
            // A word end first, so the keyword is not glued to a prose word.
            push(&mut keys, &mut window, Key::Char(' '));
            for c in snippet.keyword.chars() {
                push(&mut keys, &mut window, Key::Char(c));
            }
            next_fire = keys.len() + 90 + rng.below(20);
        } else if keys.len() >= next_break {
            let key = if rng.below(2) == 0 {
                Key::Enter
            } else {
                Key::Other
            };
            push(&mut keys, &mut window, key);
            next_break = keys.len() + 70 + rng.below(20);
        } else if rng.below(20) == 0 {
            push(&mut keys, &mut window, Key::Backspace);
        } else {
            let word = WORDS[rng.below(WORDS.len())];
            for c in word.chars().chain([' ']) {
                push(&mut keys, &mut window, Key::Char(c));
            }
        }
    }
    keys.truncate(STREAM_KEYS);
    Stream { snippets, keys }
}

/// The worst-case set: 1000 keywords of 64 scalars, `<distinct char> + "a" x 63`.
pub fn worst_keywords() -> Vec<String> {
    let tail = "a".repeat(MAX_KEYWORD_CHARS - 1);
    (0..u32::try_from(STREAM_SNIPPETS).unwrap_or(u32::MAX))
        .map(|i| {
            let lead = char::from_u32(0x4E00 + i).unwrap_or_else(|| panic!("U+{:X}", 0x4E00 + i));
            format!("{lead}{tail}")
        })
        .collect()
}
