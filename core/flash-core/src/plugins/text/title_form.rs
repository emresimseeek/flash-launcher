//! Unicode titlecase mapping for the first letter of a word.
//!
//! Covers the four classes where Unicode titlecase differs from `char::to_uppercase` (Georgian
//! Mkhedruli, Serbo-Croatian digraphs, Greek iota-subscript vowels, and `SpecialCasing` multi-char
//! expansions such as `ß` and ligatures), generated from Unicode 18.0.0 (`char::UNICODE_VERSION`).
//! Once the pinned Rust toolchain stabilizes `char::to_titlecase`, this table can be replaced with
//! the standard method directly.

/// One to three output scalars from a single character's titlecase mapping.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TitleChars {
    chars: [char; 3],
    len: u8,
}

impl TitleChars {
    const fn one(a: char) -> Self {
        Self {
            chars: [a, '\0', '\0'],
            len: 1,
        }
    }

    const fn two(a: char, b: char) -> Self {
        Self {
            chars: [a, b, '\0'],
            len: 2,
        }
    }

    const fn three(a: char, b: char, c: char) -> Self {
        Self {
            chars: [a, b, c],
            len: 3,
        }
    }

    /// Slices the mapped characters (1 to 3 elements).
    pub(crate) fn as_slice(&self) -> &[char] {
        &self.chars[..usize::from(self.len)]
    }
}

/// Returns the Unicode titlecase form of `c`.
#[must_use]
pub(crate) fn title_form(c: char) -> TitleChars {
    // Georgian Mkhedruli letters keep their form in titlecase (their Mtavruli capitals are
    // uppercase-only).
    if matches!(c, '\u{10D0}'..='\u{10FA}' | '\u{10FD}'..='\u{10FF}') {
        return TitleChars::one(c);
    }
    // Greek Extended vowels with ypogegrammeni / prosgegrammeni (U+1F80..=U+1FAF): each block of
    // 16 has lowercase in the low 8 and titlecase in the high 8.
    if matches!(c, '\u{1F80}'..='\u{1FAF}') {
        let titled = char::from_u32((c as u32) | 0x8).unwrap_or(c);
        return TitleChars::one(titled);
    }
    if let Some(special) = special_title_form(c) {
        return special;
    }
    let mut chars = ['\0'; 3];
    let mut len = 0u8;
    for ch in c.to_uppercase() {
        chars[usize::from(len)] = ch;
        len += 1;
    }
    TitleChars { chars, len }
}

/// Pushes the Unicode titlecase form of `c` into `out`.
pub(crate) fn push_title_form(c: char, out: &mut String) {
    for &ch in title_form(c).as_slice() {
        out.push(ch);
    }
}

/// Returns whether `c` is a cased letter (lowercase, uppercase, or titlecase).
#[must_use]
pub(crate) fn is_cased_letter(c: char) -> bool {
    c.is_lowercase()
        || c.is_uppercase()
        || matches!(
            c,
            '\u{01C5}'
                | '\u{01C8}'
                | '\u{01CB}'
                | '\u{01F2}'
                | '\u{1F88}'..='\u{1F8F}'
                | '\u{1F98}'..='\u{1F9F}'
                | '\u{1FA8}'..='\u{1FAF}'
                | '\u{1FBC}'
                | '\u{1FCC}'
                | '\u{1FFC}'
        )
}

const fn special_title_form(c: char) -> Option<TitleChars> {
    match c {
        // German sharp s.
        '\u{00DF}' => Some(TitleChars::two('S', 's')),
        // Serbo-Croatian digraphs.
        '\u{01C4}'..='\u{01C6}' => Some(TitleChars::one('\u{01C5}')),
        '\u{01C7}'..='\u{01C9}' => Some(TitleChars::one('\u{01C8}')),
        '\u{01CA}'..='\u{01CC}' => Some(TitleChars::one('\u{01CB}')),
        '\u{01F1}'..='\u{01F3}' => Some(TitleChars::one('\u{01F2}')),
        // Armenian small ligature ech yiwn.
        '\u{0587}' => Some(TitleChars::two('\u{0535}', '\u{0582}')),
        // Remaining Greek Extended vowels with iota subscript.
        '\u{1FB2}' => Some(TitleChars::two('\u{1FBA}', '\u{0345}')),
        '\u{1FB3}' | '\u{1FBC}' => Some(TitleChars::one('\u{1FBC}')),
        '\u{1FB4}' => Some(TitleChars::two('\u{0386}', '\u{0345}')),
        '\u{1FB7}' => Some(TitleChars::three('\u{0391}', '\u{0342}', '\u{0345}')),
        '\u{1FC2}' => Some(TitleChars::two('\u{1FCA}', '\u{0345}')),
        '\u{1FC3}' | '\u{1FCC}' => Some(TitleChars::one('\u{1FCC}')),
        '\u{1FC4}' => Some(TitleChars::two('\u{0389}', '\u{0345}')),
        '\u{1FC7}' => Some(TitleChars::three('\u{0397}', '\u{0342}', '\u{0345}')),
        '\u{1FF2}' => Some(TitleChars::two('\u{1FFA}', '\u{0345}')),
        '\u{1FF3}' | '\u{1FFC}' => Some(TitleChars::one('\u{1FFC}')),
        '\u{1FF4}' => Some(TitleChars::two('\u{038F}', '\u{0345}')),
        '\u{1FF7}' => Some(TitleChars::three('\u{03A9}', '\u{0342}', '\u{0345}')),
        // Latin ligatures.
        '\u{FB00}' => Some(TitleChars::two('F', 'f')),
        '\u{FB01}' => Some(TitleChars::two('F', 'i')),
        '\u{FB02}' => Some(TitleChars::two('F', 'l')),
        '\u{FB03}' => Some(TitleChars::three('F', 'f', 'i')),
        '\u{FB04}' => Some(TitleChars::three('F', 'f', 'l')),
        '\u{FB05}' | '\u{FB06}' => Some(TitleChars::two('S', 't')),
        // Armenian ligatures.
        '\u{FB13}' => Some(TitleChars::two('\u{0544}', '\u{0576}')),
        '\u{FB14}' => Some(TitleChars::two('\u{0544}', '\u{0565}')),
        '\u{FB15}' => Some(TitleChars::two('\u{0544}', '\u{056B}')),
        '\u{FB16}' => Some(TitleChars::two('\u{054E}', '\u{0576}')),
        '\u{FB17}' => Some(TitleChars::two('\u{0544}', '\u{056D}')),
        _ => None,
    }
}
