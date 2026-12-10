//! Pre-folded search keys with their word-start bitmaps, built once per data
//! change and never per keystroke.

use std::ops::Range;

use crate::fold::{Step, drive};
use crate::to_u32;

/// Number of folded bytes covered by the word-start bitmap (`u64::BITS`).
pub(crate) const WORD_START_BITS: usize = u64::BITS as usize;

/// Atoms shorter than this match contiguously only on sources that opt in to
/// [`KeySetBuilder::short_queries_match_contiguously`].
pub(crate) const SHORT_QUERY_ATOM_CHARS: usize = 4;

/// Every searchable key of a plugin's items: each item's title first, then its alt names.
///
/// Keys live back to back in one string, so a million paths cost one allocation, not a million.
#[derive(Debug, Default, Clone)]
pub struct KeySet {
    text: String,
    // Key i is text[ends[i - 1]..ends[i]] (ends[-1] = 0).
    ends: Vec<u32>,
    word_starts: Vec<u64>,
    owner: Vec<u32>,
    title_key: Vec<u32>,
    title_len: Vec<u16>,
    has_short_contiguous: bool,
}

/// Builds a [`KeySet`] item by item.
#[derive(Debug, Default)]
pub struct KeySetBuilder {
    set: KeySet,
}

impl KeySet {
    /// A builder for a new key set.
    #[must_use]
    pub fn builder() -> KeySetBuilder {
        KeySetBuilder::default()
    }

    /// Number of items (slots).
    #[must_use]
    pub fn len_items(&self) -> usize {
        self.title_key.len()
    }

    /// Number of keys over all items.
    #[must_use]
    pub fn len_keys(&self) -> usize {
        self.ends.len()
    }

    fn key_range(&self, i: usize) -> Option<Range<usize>> {
        let &end = self.ends.get(i)?;
        let start = if i == 0 { 0 } else { self.ends[i - 1] };
        Some(start as usize..end as usize)
    }

    /// The folded key `i`; empty when `i` is out of range.
    #[must_use]
    pub fn key(&self, i: u32) -> &str {
        self.key_range(i as usize)
            .and_then(|r| self.text.get(r))
            .unwrap_or("")
    }

    /// The item slot key `i` belongs to.
    #[must_use]
    pub fn slot_of(&self, i: u32) -> u32 {
        self.owner.get(i as usize).copied().unwrap_or(u32::MAX)
    }

    /// Word-start bitmap of key `i`: bit `b` set means folded byte `b` starts a word (`b < 64`).
    #[must_use]
    pub fn word_starts(&self, i: u32) -> u64 {
        self.word_starts.get(i as usize).copied().unwrap_or(0)
    }

    /// The index of `slot`'s title key.
    #[must_use]
    pub fn title_key(&self, slot: u32) -> u32 {
        self.title_key
            .get(slot as usize)
            .copied()
            .unwrap_or(u32::MAX)
    }

    /// UTF-8 length of `slot`'s original title, saturating at `u16::MAX`.
    #[must_use]
    pub fn title_len(&self, slot: u32) -> u16 {
        self.title_len
            .get(slot as usize)
            .copied()
            .unwrap_or(u16::MAX)
    }
}

/// True for the bytes after which a new word starts. Whitespace is handled by the fold.
pub(crate) fn is_separator(c: char) -> bool {
    matches!(c, '-' | '_' | '.' | '/')
}

/// Sets bit `at` in `bits` when `step` begins a word inside the 64-byte bitmap window.
pub(crate) fn mark_word_start(bits: &mut u64, at: usize, step: Step) {
    if !step.is_space && at < WORD_START_BITS && starts_word(at, step.previous, step.source) {
        *bits |= 1 << at;
    }
}

/// Whether the folded byte `at`, made from `c`, starts a word. The separator test comes
/// before the `None` case because the fold resets `previous` after whitespace too, not only at
/// byte 0, and only byte 0 is a word start whatever it is.
pub(crate) fn starts_word(at: usize, previous: Option<char>, c: char) -> bool {
    if at == 0 {
        return true;
    }
    if is_separator(c) {
        return false;
    }
    let Some(p) = previous else {
        return true;
    };
    is_separator(p)
        || (p.is_lowercase() && c.is_uppercase())
        || (p.is_alphabetic() && c.is_numeric())
        || (p.is_numeric() && c.is_alphabetic())
}

impl KeySetBuilder {
    /// Queries whose atoms are all shorter than four chars match these keys only contiguously, at
    /// word starts or as an acronym, never with gaps. For short names made of common words (the
    /// built-in commands), three scattered letters are noise: "saf" would list "Search Files".
    pub fn short_queries_match_contiguously(&mut self) {
        self.set.has_short_contiguous = true;
    }

    /// Adds one item and returns its slot. Alt names that fold to nothing or to an earlier key of
    /// the same item are skipped.
    pub fn push_item(&mut self, title: &str, alt_names: &[&str]) -> u32 {
        let set = &mut self.set;
        let slot = to_u32(set.title_key.len());
        let first_key = set.ends.len();
        set.title_key.push(to_u32(first_key));
        set.title_len
            .push(u16::try_from(title.len()).unwrap_or(u16::MAX));
        self.push_key(slot, title, first_key, true);
        for alt in alt_names {
            self.push_key(slot, alt, first_key, false);
        }
        slot
    }

    fn push_key(&mut self, slot: u32, src: &str, first_key: usize, is_title: bool) {
        let set = &mut self.set;
        let start = set.text.len();
        let mut bits = 0_u64;
        drive::<true>(src, &mut set.text, |step| {
            mark_word_start(&mut bits, step.start - start, step);
        });
        let folded = &set.text[start..];
        let duplicate = (first_key..set.ends.len()).any(|k| {
            set.key_range(k)
                .and_then(|r| set.text.get(r))
                .is_some_and(|existing| existing == folded)
        });
        if !is_title && (folded.is_empty() || duplicate) {
            set.text.truncate(start);
            return;
        }
        set.ends.push(to_u32(set.text.len()));
        set.word_starts.push(bits);
        set.owner.push(slot);
    }

    /// Adds one item whose only key is already folded, with the word-start bitmap that was
    /// computed when it was first folded, and returns its slot. Copying a key this way costs a
    /// memcpy instead of a fold, so a set of long keys can be rebuilt per change.
    pub fn push_folded_item(&mut self, key: &str, word_starts: u64, title_len: u16) -> u32 {
        let set = &mut self.set;
        let slot = to_u32(set.title_key.len());
        set.title_key.push(to_u32(set.ends.len()));
        set.title_len.push(title_len);
        set.text.push_str(key);
        set.ends.push(to_u32(set.text.len()));
        set.word_starts.push(word_starts);
        set.owner.push(slot);
        slot
    }

    /// Reserves room for `items` more single-key items and `bytes` more key text.
    pub fn reserve(&mut self, items: usize, bytes: usize) {
        let set = &mut self.set;
        set.text.reserve(bytes);
        set.ends.reserve(items);
        set.word_starts.reserve(items);
        set.owner.reserve(items);
        set.title_key.reserve(items);
        set.title_len.reserve(items);
    }

    /// Finishes the set.
    #[must_use]
    pub fn build(mut self) -> KeySet {
        self.set.text.shrink_to_fit();
        self.set
    }
}

/// What the ranking loop runs over: the keys of one plugin's items, borrowed for `'v`, the
/// lifetime of the pinned view. An adapter may be a per-query local, so nothing it returns may
/// borrow from the adapter itself, only from the view.
///
/// [`KeySet`] implements it with stored word starts; the file index implements it over its
/// memory-mapped names, which keep their case ([`KeySource::CASE_KEPT`]).
pub trait KeySource<'v> {
    /// True when keys keep ASCII upper case: matching and grading then run on an
    /// ASCII-lowercased copy of each chunk, and hits still borrow the original key.
    const CASE_KEPT: bool = false;
    /// Number of keys; keys are visited in index order and every chunk boundary is a cancel
    /// checkpoint.
    fn len_keys(&self) -> usize;
    /// Key `i`, borrowed from the view; `""` for a key that must never match (a removed entry).
    fn key(&self, i: u32) -> &'v str;
    /// The item slot key `i` belongs to.
    fn slot_of(&self, i: u32) -> u32;
    /// Number of item slots.
    fn len_items(&self) -> usize;
    /// The title key index of `slot`.
    fn title_key(&self, slot: u32) -> u32;
    /// Word-start bitmap of key `i`. Only asked for candidates, so a source may compute it.
    fn word_starts(&self, i: u32) -> u64;
    /// The tie-break length of `slot`, smaller first.
    fn title_len(&self, slot: u32) -> u16;
    /// Whether a graded candidate may enter the sink; asked once per candidate item, never per
    /// key. The default admits all.
    fn admits(&self, slot: u32) -> bool {
        let _ = slot;
        true
    }
    /// True when a gapped match of a query whose atoms are all shorter than four chars must not
    /// count. The default counts it.
    fn short_queries_contiguous(&self) -> bool {
        false
    }
}

impl<'v> KeySource<'v> for &'v KeySet {
    fn short_queries_contiguous(&self) -> bool {
        self.has_short_contiguous
    }

    #[inline]
    fn len_keys(&self) -> usize {
        KeySet::len_keys(self)
    }
    #[inline]
    fn key(&self, i: u32) -> &'v str {
        KeySet::key(self, i)
    }
    #[inline]
    fn slot_of(&self, i: u32) -> u32 {
        KeySet::slot_of(self, i)
    }
    #[inline]
    fn len_items(&self) -> usize {
        KeySet::len_items(self)
    }
    #[inline]
    fn title_key(&self, slot: u32) -> u32 {
        KeySet::title_key(self, slot)
    }
    #[inline]
    fn word_starts(&self, i: u32) -> u64 {
        KeySet::word_starts(self, i)
    }
    #[inline]
    fn title_len(&self, slot: u32) -> u16 {
        KeySet::title_len(self, slot)
    }
}

thread_local! {
    // Non-ASCII names fold through the general loop, which writes its output; one buffer per
    // thread keeps that free of per-candidate allocations.
    static FOLD_SCRATCH: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// The word-start bitmap [`KeySetBuilder::push_item`] stores for `name`'s key, computed
/// without storing the key: positions are folded byte offsets, so they line up with a key that is
/// the name's fold or its ASCII-lowercased copy.
#[must_use]
pub fn word_starts_of(name: &str) -> u64 {
    if name.is_ascii() {
        return ascii_word_starts(name);
    }
    FOLD_SCRATCH
        .try_with(|cell| {
            let Ok(mut out) = cell.try_borrow_mut() else {
                return general_word_starts(name, &mut String::new());
            };
            out.clear();
            general_word_starts(name, &mut out)
        })
        .unwrap_or_else(|_| general_word_starts(name, &mut String::new()))
}

fn general_word_starts(name: &str, out: &mut String) -> u64 {
    let mut bits = 0_u64;
    drive::<true>(name, out, |step| {
        mark_word_start(&mut bits, step.start, step);
    });
    bits
}

// The ASCII case of the fold loop: one byte per char, whitespace runs become one space and the
// ends are trimmed, so the output position is tracked without writing the output.
fn ascii_word_starts(name: &str) -> u64 {
    let mut bits = 0_u64;
    let mut at = 0_usize;
    let mut previous: Option<char> = None;
    let mut pending_space = false;
    for byte in name.bytes() {
        let c = char::from(byte);
        if c.is_whitespace() {
            pending_space = at > 0;
            previous = None;
            continue;
        }
        if pending_space {
            at += 1;
            pending_space = false;
        }
        if at >= WORD_START_BITS {
            break;
        }
        if starts_word(at, previous, c) {
            bits |= 1 << at;
        }
        previous = Some(c);
        at += 1;
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::KeySet;
    use crate::test_support::key_set;

    fn bits_of(title: &str) -> Vec<u32> {
        let set = key_set(&[title]);
        let w = set.word_starts(0);
        (0..64).filter(|i| w & (1 << i) != 0).collect()
    }

    #[test]
    fn word_starts() {
        assert_eq!(bits_of("Google Chrome"), [0, 7]);
        assert_eq!(bits_of("fooBar"), [0, 3]);
        assert_eq!(bits_of("1Password"), [0, 1]);
        assert_eq!(bits_of("IntelliJ IDEA"), [0, 7, 9]);
        assert_eq!(bits_of("file_name.txt"), [0, 5, 10]);
        assert_eq!(bits_of("a-b/c.d"), [0, 2, 4, 6]);
        assert_eq!(bits_of("Office365"), [0, 6]);
        assert_eq!(bits_of("Çağrı Merkezi"), [0, 6]);
        // A separator is never a word start, also right after whitespace; byte 0 always is.
        assert_eq!(bits_of("foo -bar"), [0, 5]);
        assert_eq!(bits_of("a .b"), [0, 3]);
        assert_eq!(bits_of("-foo"), [0, 1]);
    }

    #[test]
    fn no_bit_at_or_beyond_64() {
        // 100 bytes with a word at every even byte: only the ones below 64 can be marked.
        let long = "x ".repeat(50);
        let mut b = KeySet::builder();
        b.push_item(&long, &[]);
        let set = b.build();
        assert_eq!(set.key(0).len(), 99);
        assert_eq!(set.word_starts(0), 0x5555_5555_5555_5555);
    }

    #[test]
    fn keys_are_consecutive_and_duplicates_skipped() {
        let mut b = KeySet::builder();
        assert_eq!(
            b.push_item("Visual Studio Code", &["Code", "CODE", "  "]),
            0
        );
        assert_eq!(b.push_item("Notes", &["Notlar", "notes"]), 1);
        let set = b.build();
        assert_eq!(set.len_items(), 2);
        assert_eq!(set.len_keys(), 4);
        assert_eq!(set.key(0), "visual studio code");
        assert_eq!(set.key(1), "code");
        assert_eq!(set.key(2), "notes");
        assert_eq!(set.key(3), "notlar");
        assert_eq!(
            (0..4).map(|k| set.slot_of(k)).collect::<Vec<_>>(),
            [0, 0, 1, 1]
        );
        assert_eq!(set.title_key(1), 2);
        assert_eq!(set.title_len(0), 18);
        assert_eq!(set.key(9), "");
    }

    #[test]
    fn a_prefolded_item_is_copied_as_is() {
        let mut b = KeySet::builder();
        b.push_item("Google Chrome", &[]);
        let first = b.build();
        let mut copy = KeySet::builder();
        copy.reserve(2, 32);
        assert_eq!(copy.push_item("Safari", &[]), 0);
        assert_eq!(
            copy.push_folded_item(first.key(0), first.word_starts(0), 13),
            1
        );
        let set = copy.build();
        assert_eq!(set.key(1), "google chrome");
        assert_eq!(set.word_starts(1), first.word_starts(0));
        assert_eq!(
            (set.title_key(1), set.slot_of(1), set.title_len(1)),
            (1, 1, 13)
        );
        assert_eq!(set.len_items(), 2);
    }

    #[test]
    fn reserve_makes_room_for_single_key_items() {
        // A per-change rebuild of long keys reserves once instead of growing as it copies.
        let mut b = KeySet::builder();
        b.reserve(100, 4096);
        let set = &b.set;
        assert!(set.text.capacity() >= 4096);
        for cap in [
            set.ends.capacity(),
            set.word_starts.capacity(),
            set.owner.capacity(),
            set.title_key.capacity(),
            set.title_len.capacity(),
        ] {
            assert!(cap >= 100, "{cap}");
        }
    }

    #[test]
    fn title_len_is_original_utf8_bytes() {
        let mut b = KeySet::builder();
        b.push_item("Çağrı", &[]);
        let set = b.build();
        assert_eq!(usize::from(set.title_len(0)), "Çağrı".len());
    }
}

#[cfg(test)]
mod word_start_tests {
    use flash_testkit::SplitMix64;

    use super::word_starts_of;
    use crate::test_support::key_set;

    fn stored(name: &str) -> u64 {
        key_set(&[name]).word_starts(0)
    }

    #[test]
    fn equals_what_push_item_stores_for_corpus_names() {
        let corpus = include_str!("../../../tests/search/apps.toml");
        let mut checked = 0;
        for line in corpus.lines() {
            let Some(rest) = line.trim().strip_prefix("name = \"") else {
                continue;
            };
            let name = rest.trim_end_matches('"');
            assert_eq!(word_starts_of(name), stored(name), "{name}");
            checked += 1;
        }
        assert!(checked > 100, "corpus names read: {checked}");
    }

    #[test]
    fn equals_what_push_item_stores_for_generated_file_names() {
        let parts = [
            "budget",
            "Budget",
            "2026",
            "-",
            "_",
            ".",
            " ",
            "  ",
            "Çağrı",
            "Café",
            "ŞEKER",
            "fooBar",
            "v2",
            "x",
            "README",
            ".md",
            ".xlsx",
            "\t",
            "Müzik",
            "İstanbul",
            "ß",
            "日本",
            "a1b2",
        ];
        let mut rng = SplitMix64::new(7);
        for _ in 0..1000 {
            let mut name = String::new();
            for _ in 0..=(rng.next_u64() % 6) {
                let pick = usize::try_from(rng.next_u64() % 23).unwrap();
                name.push_str(parts[pick]);
            }
            assert_eq!(word_starts_of(&name), stored(&name), "{name:?}");
        }
        let long = "Word ".repeat(30);
        assert_eq!(word_starts_of(&long), stored(&long));
        // Non-ASCII, with a word at folded byte 64, the first byte the bitmap cannot hold.
        let past = format!("Ç{} b", "a".repeat(62));
        assert_eq!(word_starts_of(&past), 1);
        assert_eq!(word_starts_of(&past), stored(&past));
        assert_eq!(word_starts_of(""), stored(""));
        assert_eq!(word_starts_of("   "), stored("   "));
    }
}
