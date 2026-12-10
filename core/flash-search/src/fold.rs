//! The one fold every key and query goes through.
//!
//! Per char: the Turkish dotted/dotless i map, NFD, combining marks dropped, lowercase, then a
//! small table (ß→ss, æ→ae, ø→o). Whitespace runs become one ASCII space, trimmed at both ends.
//! Non-Latin scripts stay UTF-8 (lowercased where they have case).

use unicode_normalization::char::{decompose_canonical, is_combining_mark};

/// Appends the folded form of `src` to `out`.
pub fn fold_into(src: &str, out: &mut String) {
    if src.is_ascii() {
        fold_ascii(src, out);
    } else {
        drive::<true>(src, out, |_| {});
    }
}

/// Folds `src` into a caller-supplied stack buffer without allocating. Returns `None` when the
/// folded bytes do not fit in `buf`.
#[must_use]
pub fn fold_into_buf<'a>(src: &str, buf: &'a mut [u8]) -> Option<&'a str> {
    let mut out = BufSink {
        buf,
        len: 0,
        overflow: false,
    };
    if src.is_ascii() {
        fold_ascii(src, &mut out);
    } else {
        fold_unicode_buf(src, &mut out);
    }
    if out.overflow {
        return None;
    }
    std::str::from_utf8(&out.buf[..out.len]).ok()
}

/// The folded form of `src` as a new string.
#[must_use]
pub fn fold(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    fold_into(src, &mut out);
    out
}

/// Appends the folded form of `src` to `out` and, for every byte appended, the UTF-16 offset in
/// `src` of the char it came from to `map`. A collapsed whitespace run maps to its first char.
pub fn fold_with_map(src: &str, out: &mut String, map: &mut Vec<u16>) {
    drive::<true>(src, out, |step| {
        let offset = u16::try_from(step.utf16_offset).unwrap_or(u16::MAX);
        map.extend(std::iter::repeat_n(offset, step.end - step.start));
    });
}

/// What one source char (or one collapsed whitespace run) produced.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Step {
    /// The source char; a space for a collapsed whitespace run.
    pub(crate) source: char,
    /// The last char before it that was neither whitespace nor a combining mark.
    pub(crate) previous: Option<char>,
    /// UTF-16 offset of the source char in the input.
    pub(crate) utf16_offset: usize,
    /// Byte range in `out` this step appended (may be empty).
    pub(crate) start: usize,
    /// End of that range.
    pub(crate) end: usize,
    /// True for the single space a whitespace run became.
    pub(crate) is_space: bool,
}

trait FoldSink {
    fn push_char(&mut self, c: char);
    fn push_str(&mut self, s: &str);
}

impl FoldSink for String {
    fn push_char(&mut self, c: char) {
        self.push(c);
    }

    fn push_str(&mut self, s: &str) {
        self.push_str(s);
    }
}

struct BufSink<'a> {
    buf: &'a mut [u8],
    len: usize,
    overflow: bool,
}

impl FoldSink for BufSink<'_> {
    fn push_char(&mut self, c: char) {
        let mut enc = [0_u8; 4];
        self.push_str(c.encode_utf8(&mut enc));
    }

    fn push_str(&mut self, s: &str) {
        if self.overflow {
            return;
        }
        let end = self.len.saturating_add(s.len());
        if let Some(dst) = self.buf.get_mut(self.len..end) {
            dst.copy_from_slice(s.as_bytes());
            self.len = end;
        } else {
            self.overflow = true;
        }
    }
}

fn fold_ascii(src: &str, out: &mut impl FoldSink) {
    let mut pending_space = false;
    let mut emitted = false;
    for byte in src.bytes() {
        let c = char::from(byte);
        if c.is_whitespace() {
            pending_space = emitted;
            continue;
        }
        if pending_space {
            out.push_char(' ');
            pending_space = false;
        }
        out.push_char(c.to_ascii_lowercase());
        emitted = true;
    }
}

fn fold_unicode_buf(src: &str, out: &mut BufSink<'_>) {
    let mut pending_space = false;
    let mut emitted = false;
    let mut scratch = [0_u8; 16];
    for c in src.chars() {
        if c.is_whitespace() {
            pending_space = emitted;
            continue;
        }
        let mut char_sink = BufSink {
            buf: &mut scratch,
            len: 0,
            overflow: false,
        };
        fold_char::<true>(c, &mut char_sink);
        if char_sink.overflow {
            out.overflow = true;
            return;
        }
        if char_sink.len == 0 {
            continue;
        }
        if pending_space {
            out.push_char(' ');
            pending_space = false;
        }
        if let Ok(s) = std::str::from_utf8(&char_sink.buf[..char_sink.len]) {
            out.push_str(s);
        }
        emitted = true;
        if out.overflow {
            return;
        }
    }
}

/// Folds one char into `out`. Shared by every path so keys and queries can never disagree.
fn fold_char<const ASCII_SHORTCUT: bool>(c: char, out: &mut impl FoldSink) {
    if ASCII_SHORTCUT && c.is_ascii() {
        out.push_char(c.to_ascii_lowercase());
        return;
    }
    if matches!(c, '\u{130}' | 'I' | '\u{131}') {
        out.push_char('i');
        return;
    }
    decompose_canonical(c, |d| {
        if is_combining_mark(d) {
            return;
        }
        for lower in d.to_lowercase() {
            match lower {
                'ß' => out.push_str("ss"),
                'æ' => out.push_str("ae"),
                'ø' => out.push_char('o'),
                other => out.push_char(other),
            }
        }
    });
}

/// The general fold loop; `on_step` sees what every source char produced.
pub(crate) fn drive<const ASCII_SHORTCUT: bool>(
    src: &str,
    out: &mut String,
    mut on_step: impl FnMut(Step),
) {
    let base = out.len();
    let mut utf16 = 0_usize;
    let mut pending_space: Option<usize> = None;
    let mut previous: Option<char> = None;
    for c in src.chars() {
        let offset = utf16;
        utf16 += c.len_utf16();
        if c.is_whitespace() {
            if pending_space.is_none() {
                pending_space = Some(offset);
            }
            previous = None;
            continue;
        }
        let mark = out.len();
        fold_char::<ASCII_SHORTCUT>(c, out);
        if out.len() == mark {
            // A lone combining mark (or anything that folds to nothing) leaves no trace.
            continue;
        }
        let mut start = mark;
        if let Some(space_at) = pending_space.take()
            && mark > base
        {
            // The space goes in only once a later char really produced text, so the result is trimmed.
            out.insert(mark, ' ');
            on_step(Step {
                source: ' ',
                previous: None,
                utf16_offset: space_at,
                start: mark,
                end: mark + 1,
                is_space: true,
            });
            start = mark + 1;
        }
        on_step(Step {
            source: c,
            previous,
            utf16_offset: offset,
            start,
            end: out.len(),
            is_space: false,
        });
        if !is_combining_mark(c) {
            previous = Some(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{drive, fold, fold_into, fold_with_map};

    fn slow(src: &str) -> String {
        let mut out = String::new();
        drive::<false>(src, &mut out, |_| {});
        out
    }

    #[test]
    fn turkish_letters_become_ascii() {
        assert_eq!(
            fold("İ I ı Ş ş Ç ç Ğ ğ Ö ö Ü ü"),
            "i i i s s c c g g o o u u"
        );
        assert_eq!(fold("ÇAĞRI"), "cagri");
        assert_eq!(fold("Çağrı Merkezi"), "cagri merkezi");
    }

    #[test]
    fn nfd_and_nfc_fold_the_same() {
        assert_eq!(fold("Cafe\u{301}"), "cafe");
        assert_eq!(fold("Café"), "cafe");
        assert_eq!(fold("Cre\u{300}me Cafe\u{301}"), fold("Crème Café"));
    }

    #[test]
    fn the_small_table() {
        assert_eq!(fold("ß ẞ æ Æ ø Ø"), "ss ss ae ae o o");
        assert_eq!(fold("Straße"), "strasse");
    }

    #[test]
    fn non_latin_is_kept() {
        assert_eq!(fold("微信"), "微信");
        assert_eq!(fold("ТЕЛЕГРАМ"), "телеграм");
    }

    #[test]
    fn whitespace_collapses_and_trims() {
        assert_eq!(fold("  google \t  chr \n"), "google chr");
        assert_eq!(fold("a\u{a0}\u{2003}b"), "a b");
        assert_eq!(fold("   "), "");
        assert_eq!(fold(""), "");
        // A lone mark between two runs does not split them.
        assert_eq!(fold("a \u{301} b"), "a b");
    }

    #[test]
    fn fold_into_appends() {
        let mut out = String::from("x:");
        fold_into(" Ab ", &mut out);
        assert_eq!(out, "x:ab");
        fold_into(" Ç ", &mut out);
        assert_eq!(out, "x:abc");
    }

    #[test]
    fn ascii_fast_path_equals_the_slow_path() {
        for s in [
            "Google Chrome",
            "  Visual   Studio Code ",
            "Notepad++",
            "\tA\x0bB\x0cC\r\n",
            "1Password 7",
            "",
            "   ",
        ] {
            assert!(s.is_ascii());
            assert_eq!(fold(s), slow(s), "{s:?}");
        }
    }

    #[test]
    fn fold_is_idempotent() {
        for s in [
            "İNTELLİJ",
            "Crème Café",
            "Cre\u{300}me Cafe\u{301}",
            "ß ẞ æ Æ ø Ø",
            "微信 ТЕЛЕГРАМ",
            "Anımsatıcılar",
            "🚀 Rocket",
        ] {
            let once = fold(s);
            assert_eq!(fold(&once), once, "{s:?}");
        }
    }

    #[test]
    fn map_gives_utf16_offsets_of_the_source() {
        let mut out = String::new();
        let mut map = Vec::new();
        fold_with_map("🚀 Rocket", &mut out, &mut map);
        assert_eq!(out, "🚀 rocket");
        assert_eq!(map.len(), out.len());
        let r = out.find("rocket").unwrap();
        assert_eq!(map[r], 3);
        assert_eq!(map[r - 1], 2);
        assert_eq!(&map[..4], &[0, 0, 0, 0]);

        out.clear();
        map.clear();
        fold_with_map("Straße  X", &mut out, &mut map);
        assert_eq!(out, "strasse x");
        assert_eq!(map, vec![0, 1, 2, 3, 4, 4, 5, 6, 8]);
    }

    #[test]
    fn fold_into_buf_matches_fold_and_rejects_overflow() {
        let mut buf = [0_u8; 64];
        for s in [
            "São Paulo",
            "Zürich",
            "Bogotá",
            "  New   York  ",
            "İstanbul",
            "Straße",
            "",
            "   ",
            "a \u{301} b",
        ] {
            let expected = fold(s);
            assert_eq!(super::fold_into_buf(s, &mut buf), Some(expected.as_str()));
        }
        let mut tiny = [0_u8; 4];
        assert_eq!(super::fold_into_buf("tokyo", &mut tiny), None);
        assert_eq!(super::fold_into_buf("são paulo", &mut tiny), None);
        assert_eq!(super::fold_into_buf("rome", &mut tiny), Some("rome"));
    }
}
