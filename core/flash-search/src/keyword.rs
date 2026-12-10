//! The snippet keyword matcher: a window of the last typed chars and a
//! reverse trie of every keyword, walked back from the newest char on each key.
//!
//! The keyword rules and the conflict rule live here and nowhere else (DEVELOPMENT.md). Nothing in this
//! module formats keys or keywords, so typed text cannot reach a log through it.

use std::sync::Arc;

use unicode_normalization::char::is_combining_mark;

/// One key event as the app reports it. `Char` is one Unicode scalar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A typed Unicode scalar; composed results arrive as one scalar.
    Char(char),
    /// Deletes the char before the caret.
    Backspace,
    /// Return or Enter.
    Enter,
    /// A caret move, a click, IME marked text or anything else that ends a word.
    Other,
}

/// Shortest keyword, in Unicode scalars: one char would fire on every occurrence of it.
pub const MIN_KEYWORD_CHARS: usize = 2;
/// Longest keyword, in Unicode scalars.
pub const MAX_KEYWORD_CHARS: usize = 64;
/// Physical slots in [`KeyWindow`]'s ring: one extra slot holds the char immediately before a
/// max-length keyword when `within_words` is off.
const RING_SLOTS: usize = MAX_KEYWORD_CHARS + 1;

/// When a typed snippet keyword triggers expansion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExpansionMode {
    /// Expand as soon as the keyword's last character is typed.
    #[default]
    Immediately,
    /// Wait for a delimiter character after the keyword, then expand and re-insert the delimiter.
    AfterDelimiterKeep,
    /// Wait for a delimiter character after the keyword, then expand and discard the delimiter.
    AfterDelimiterDiscard,
}

impl ExpansionMode {
    /// True for either delimiter-triggered expansion mode.
    #[must_use]
    pub const fn is_after_delimiter(self) -> bool {
        matches!(self, Self::AfterDelimiterKeep | Self::AfterDelimiterDiscard)
    }
}

/// True when `c` is a delimiter that triggers a pending after-delimiter keyword: any non-control
/// Unicode whitespace (Space, NBSP, etc.) or ASCII punctuation commonly typed after a word.
/// Control characters (Tab, Enter) are excluded because they clear the window instead.
#[must_use]
pub fn is_delimiter(c: char) -> bool {
    if c.is_ascii() {
        matches!(
            c,
            ' ' | '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | ')' | ']' | '}'
        )
    } else {
        c.is_whitespace() && !c.is_control()
    }
}

/// True when `c` is part of a word for the `within_words = false` boundary check.
/// Underscore counts as a word character so identifiers like `my_sig` do not fire `sig`.
#[inline]
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Ring capacity needed for `window_len`: one extra slot when `within_words` is off so the
/// char immediately before a max-length keyword stays in the ring.
#[inline]
const fn effective_cap(window_len: usize, within_words: bool) -> usize {
    if window_len == 0 {
        0
    } else if within_words {
        window_len
    } else {
        window_len + 1
    }
}

/// Why a keyword is refused. The messages name the rule, never the keyword.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeywordError {
    /// Fewer than [`MIN_KEYWORD_CHARS`] scalars.
    #[error("a keyword needs at least {} characters", MIN_KEYWORD_CHARS)]
    TooShort,
    /// More than [`MAX_KEYWORD_CHARS`] scalars.
    #[error("a keyword has at most {} characters", MAX_KEYWORD_CHARS)]
    TooLong,
    /// Contains whitespace.
    #[error("a keyword may not contain whitespace")]
    Whitespace,
    /// Contains a control character.
    #[error("a keyword may not contain control characters")]
    Control,
    /// Contains a combining mark.
    #[error("a keyword may not contain combining marks")]
    CombiningMark,
}

/// The keyword at `index` (build order) completed; `erase` is its length in scalars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fired {
    /// Position of the keyword in the iterator [`KeywordSet::build`] was given.
    pub index: u32,
    /// Chars the app deletes before inserting the text.
    pub erase: u32,
}

/// Checks the keyword shape: 2-64 scalars, no whitespace, control chars or combining
/// marks. Matching is exact and case-sensitive, so nothing is folded here.
pub fn check_keyword(keyword: &str) -> Result<(), KeywordError> {
    let scalars = keyword.chars().count();
    if scalars < MIN_KEYWORD_CHARS {
        return Err(KeywordError::TooShort);
    }
    if scalars > MAX_KEYWORD_CHARS {
        return Err(KeywordError::TooLong);
    }
    for c in keyword.chars() {
        if c.is_whitespace() {
            return Err(KeywordError::Whitespace);
        }
        if c.is_control() {
            return Err(KeywordError::Control);
        }
        if is_combining_mark(c) {
            return Err(KeywordError::CombiningMark);
        }
    }
    Ok(())
}

/// Expansion texts with at least this many Unicode scalars (or any line break or tab) are pasted
/// instead of typed key by key.
pub const DEFAULT_PASTE_THRESHOLD: u32 = 100;

/// Precomputed facts of a snippet's expansion text needed to decide whether to paste or type it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasteFacts {
    /// True when the expansion contains a line break (`\n`, `\r`) or tab (`\t`).
    pub has_breaks: bool,
    /// Number of Unicode scalars in the expansion text, saturating at `u32::MAX`.
    pub scalars: u32,
}

/// Computes [`PasteFacts`] for `text` once when building a snippets snapshot.
#[must_use]
pub fn paste_facts(text: &str) -> PasteFacts {
    PasteFacts {
        has_breaks: text.contains(['\n', '\r', '\t']),
        scalars: crate::to_u32(text.chars().count()),
    }
}

/// True when an expansion with `facts` should be pasted rather than typed at `threshold`.
#[must_use]
pub const fn pastes(facts: PasteFacts, threshold: u32) -> bool {
    facts.has_breaks || facts.scalars >= threshold
}

const NONE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy)]
struct Node {
    first_edge: u32,
    edge_count: u32,
    // The lowest index among equal keywords ending here, or NONE.
    terminal: u32,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    scalars: u32,
    is_enabled: bool,
    is_conflicted: bool,
    is_empty: bool,
}

/// Every keyword of one snippets snapshot, built once per change.
#[derive(Debug, Clone)]
pub struct KeywordSet {
    // Flat, so a walk touches two arrays and no pointers.
    nodes: Vec<Node>,
    // Sorted by char inside each node's range.
    edges: Vec<(char, u32)>,
    entries: Vec<Entry>,
    window_len: usize,
    disabled: usize,
    // Per node: an enabled keyword continues past it, so a walk that stops here at the window's
    // edge may have missed a longer keyword. Apart from `nodes`, as only that edge reads it.
    extends: Vec<bool>,
}

// A build-time node; flattened into `Node` + `edges` once every keyword is in.
struct BuildNode {
    children: Vec<(char, u32)>,
    terminal: u32,
}

impl BuildNode {
    fn new() -> BuildNode {
        BuildNode {
            children: Vec::new(),
            terminal: NONE,
        }
    }
}

/// Yields `start` and every subsequent index in the `next_equal` chain until `NONE`.
fn equal_chain(start: u32, next_equal: &[u32]) -> impl Iterator<Item = u32> + '_ {
    std::iter::successors((start != NONE).then_some(start), move |&cur| {
        let next = next_equal[cur as usize];
        (next != NONE).then_some(next)
    })
}

fn append_equal(terminal: &mut u32, index: u32, next_equal: &mut [u32]) {
    if *terminal == NONE {
        *terminal = index;
        return;
    }
    if let Some(last) = equal_chain(*terminal, next_equal).last() {
        next_equal[last as usize] = index;
    }
}

impl Default for KeywordSet {
    fn default() -> Self {
        Self::build(std::iter::empty())
    }
}

impl KeywordSet {
    /// Builds the reverse trie and the conflict flags under [`ExpansionMode::Immediately`].
    /// The index of a keyword is its position in `keywords`; callers pass them in ascending
    /// snippet id, so the older snippet wins a conflict. An empty keyword is neither enabled nor
    /// conflicted; a non-empty keyword that fails [`check_keyword`] keeps its index as conflicted
    /// and disabled, and is not in the trie.
    pub fn build<'a>(keywords: impl IntoIterator<Item = &'a str>) -> KeywordSet {
        Self::build_with_mode(keywords, ExpansionMode::Immediately)
    }

    /// Builds the reverse trie and conflict flags for `mode`. In delimiter modes only equal
    /// keywords and inner occurrences followed by a delimiter char conflict, because a non-delimiter
    /// char drops a pending shorter keyword and lets a longer keyword complete.
    pub fn build_with_mode<'a>(
        keywords: impl IntoIterator<Item = &'a str>,
        mode: ExpansionMode,
    ) -> KeywordSet {
        let mut trie = vec![BuildNode::new()];
        let mut entries = Vec::new();
        let mut valid = Vec::new();
        // For equal keywords: the next higher index with the same text, so a conflict found
        // through the shared terminal reaches every one of them.
        let mut next_equal: Vec<u32> = Vec::new();
        let mut chars_of: Vec<Vec<char>> = Vec::new();
        for (index, keyword) in (0_u32..).zip(keywords) {
            let is_empty = keyword.is_empty();
            let ok = !is_empty && check_keyword(keyword).is_ok();
            let chars: Vec<char> = keyword.chars().collect();
            entries.push(Entry {
                scalars: crate::to_u32(chars.len()),
                is_enabled: false,
                is_conflicted: !is_empty && !ok,
                is_empty,
            });
            valid.push(ok);
            next_equal.push(NONE);
            if !ok {
                chars_of.push(chars);
                continue;
            }
            let mut node = 0_usize;
            for &c in chars.iter().rev() {
                node = child_or_insert(&mut trie, node, c);
            }
            append_equal(&mut trie[node].terminal, index, &mut next_equal);
            chars_of.push(chars);
        }
        let (nodes, edges) = flatten(&trie);
        let mut set = KeywordSet {
            nodes,
            edges,
            entries,
            window_len: 0,
            disabled: 0,
            extends: Vec::new(),
        };
        let pairs = set.conflict_pairs(&chars_of, &valid, &next_equal, mode);
        set.resolve(&valid, &pairs);
        set.mark_extends(&chars_of);
        set
    }

    // Every conflicting pair as (lower index, higher index), sorted and deduplicated.
    fn conflict_pairs(
        &self,
        chars_of: &[Vec<char>],
        valid: &[bool],
        next_equal: &[u32],
        mode: ExpansionMode,
    ) -> Vec<(u32, u32)> {
        let mut pairs = Vec::new();
        for (b, chars) in (0_u32..).zip(chars_of) {
            if !valid[b as usize] {
                continue;
            }
            self.collect_prefix_conflicts(b, chars, next_equal, mode, &mut pairs);
            for member in equal_chain(next_equal[b as usize], next_equal) {
                push_pair(&mut pairs, b, member);
            }
        }
        pairs.sort_unstable();
        pairs.dedup();
        pairs.sort_unstable_by_key(|&(lo, hi)| (hi, lo));
        pairs
    }

    fn collect_prefix_conflicts(
        &self,
        b: u32,
        chars: &[char],
        next_equal: &[u32],
        mode: ExpansionMode,
        pairs: &mut Vec<(u32, u32)>,
    ) {
        let n = chars.len();
        let delimiter_only = mode.is_after_delimiter();
        // Ending at the last char is a suffix or the keyword itself; equal entries are paired
        // through the equal chain by the caller.
        for end in 0..n.saturating_sub(1) {
            if delimiter_only && !is_delimiter(chars[end + 1]) {
                continue;
            }
            let mut node = 0_u32;
            for start in (0..=end).rev() {
                let Some(next) = self.child(node, chars[start]) else {
                    break;
                };
                node = next;
                let terminal = self.nodes[node as usize].terminal;
                for member in equal_chain(terminal, next_equal) {
                    push_pair(pairs, member, b);
                }
            }
        }
    }

    // Enabled = valid and no lower enabled index conflicts with it, in index order.
    fn resolve(&mut self, valid: &[bool], pairs: &[(u32, u32)]) {
        let mut at = 0;
        for i in 0..self.entries.len() {
            let mut blocked = false;
            while let Some(&(lo, hi)) = pairs.get(at) {
                if hi as usize != i {
                    break;
                }
                blocked |= self.entries[lo as usize].is_enabled;
                at += 1;
            }
            self.entries[i].is_enabled = valid[i] && !blocked;
        }
        for &(lo, hi) in pairs {
            self.entries[lo as usize].is_conflicted = true;
            self.entries[hi as usize].is_conflicted = true;
        }
        self.window_len = self
            .entries
            .iter()
            .filter(|e| e.is_enabled)
            .map(|e| e.scalars as usize)
            .max()
            .unwrap_or(0);
        self.disabled = self
            .entries
            .iter()
            .filter(|e| !e.is_enabled && !e.is_empty)
            .count();
    }

    // Every node on an enabled keyword's path, except its terminal, leads on to that keyword.
    fn mark_extends(&mut self, chars_of: &[Vec<char>]) {
        let mut extends = vec![false; self.nodes.len()];
        for (entry, chars) in self.entries.iter().zip(chars_of) {
            if !entry.is_enabled {
                continue;
            }
            let mut node = 0_u32;
            for &c in chars.iter().rev() {
                extends[node as usize] = true;
                let Some(next) = self.child(node, c) else {
                    break;
                };
                node = next;
            }
        }
        self.extends = extends;
    }

    #[inline]
    fn child(&self, node: u32, c: char) -> Option<u32> {
        let node = self.nodes.get(node as usize)?;
        let first = node.first_edge as usize;
        let edges = self.edges.get(first..first + node.edge_count as usize)?;
        edges
            .binary_search_by(|&(e, _)| e.cmp(&c))
            .ok()
            .map(|i| edges[i].1)
    }

    /// How many keywords the set was built from, valid or not.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the set was built from no keywords.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// True when keyword `index` can fire.
    #[must_use]
    pub fn is_enabled(&self, index: usize) -> bool {
        self.entries.get(index).is_some_and(|e| e.is_enabled)
    }

    /// True when keyword `index` is invalid or conflicts with any other entry.
    #[must_use]
    pub fn is_conflicted(&self, index: usize) -> bool {
        self.entries.get(index).is_some_and(|e| e.is_conflicted)
    }

    /// How many entries can never fire.
    #[must_use]
    pub fn disabled_count(&self) -> usize {
        self.disabled
    }

    /// Length in scalars of the longest enabled keyword, 0 when none is enabled: the most
    /// typed text the window ever holds.
    #[must_use]
    pub fn window_len(&self) -> usize {
        self.window_len
    }
}

fn push_pair(pairs: &mut Vec<(u32, u32)>, a: u32, b: u32) {
    if a != b {
        pairs.push((a.min(b), a.max(b)));
    }
}

fn child_or_insert(trie: &mut Vec<BuildNode>, node: usize, c: char) -> usize {
    match trie[node].children.binary_search_by(|&(e, _)| e.cmp(&c)) {
        Ok(i) => trie[node].children[i].1 as usize,
        Err(i) => {
            let id = trie.len();
            trie.push(BuildNode::new());
            trie[node]
                .children
                .insert(i, (c, u32::try_from(id).unwrap_or(NONE)));
            id
        }
    }
}

// Node ids stay the build ids; each node's sorted children become one range of `edges`.
fn flatten(trie: &[BuildNode]) -> (Vec<Node>, Vec<(char, u32)>) {
    let mut nodes = Vec::with_capacity(trie.len());
    let mut edges = Vec::with_capacity(trie.len().saturating_sub(1));
    for b in trie {
        nodes.push(Node {
            first_edge: u32::try_from(edges.len()).unwrap_or(NONE),
            edge_count: u32::try_from(b.children.len()).unwrap_or(0),
            terminal: b.terminal,
        });
        edges.extend_from_slice(&b.children);
    }
    (nodes, edges)
}

/// What the core still expects from the app's own synthetic keys after an expansion.
#[derive(Clone)]
enum EchoKind {
    // Plain Paste mode: backspaces only.
    BackspacesOnly,
    // Plain Type mode: expected scalars of the typed text.
    Exact { text: Arc<str>, at: usize },
    // Template expansion: swallow non-control chars until Enter, Other, control char, or extra Backspace.
    SwallowUntilWordEnd,
}

#[derive(Clone)]
struct Echo {
    backspaces_left: u32,
    kind: EchoKind,
    // Kept delimiter char expected after the text in AfterDelimiterKeep mode.
    tail: Option<char>,
}

/// The per-stream state: the last typed chars, at most the longest enabled keyword (plus one
/// left-boundary char when `within_words` is off), any pending after-delimiter match, and the
/// echo expectation. Holds no heap memory of its own.
#[derive(Clone)]
pub struct KeyWindow {
    // Every slot outside the live window is '\0': a typed char is wiped as it leaves, so the
    // ring never holds more typed text than the window.
    ring: [char; RING_SLOTS],
    // Index of the oldest char.
    head: usize,
    len: usize,
    // Chars of the current run that left the window and are still before the caret: while any
    // is, the text before the window is unknown and a longer keyword may end at the caret.
    hidden: usize,
    // Keyword waiting for a delimiter in AfterDelimiter* modes.
    pending: Option<Fired>,
    echo: Option<Echo>,
}

// Typed keys and snippet text must never reach a log (DEVELOPMENT.md), so only the shape is shown.
impl std::fmt::Debug for KeyWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyWindow")
            .field("len", &self.len)
            .field("head", &self.head)
            .field("hidden", &self.hidden)
            .field("echo_armed", &self.echo.is_some())
            .finish_non_exhaustive()
    }
}

impl Default for KeyWindow {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyWindow {
    /// An empty window with no echo.
    #[must_use]
    pub fn new() -> Self {
        Self {
            ring: ['\0'; RING_SLOTS],
            head: 0,
            len: 0,
            hidden: 0,
            pending: None,
            echo: None,
        }
    }

    /// Feeds one key in [`ExpansionMode::Immediately`] with `within_words = true`.
    pub fn key(&mut self, set: &KeywordSet, key: Key) -> Option<Fired> {
        self.key_with_mode(set, key, ExpansionMode::Immediately, true)
    }

    /// Feeds one key under `mode` and `within_words`. In after-delimiter modes a completed
    /// keyword stays pending until the next key: a delimiter fires it with `erase = len + 1`,
    /// while any other char drops the pending match and continues matching.
    pub fn key_with_mode(
        &mut self,
        set: &KeywordSet,
        key: Key,
        mode: ExpansionMode,
        within_words: bool,
    ) -> Option<Fired> {
        let cap = effective_cap(set.window_len(), within_words);
        // A newer set may have a shorter window; trimming first keeps the bound after every key,
        // not only after the next char.
        self.evict_to(cap);
        if self.consume_echo(key) {
            return None;
        }
        match key {
            Key::Backspace => {
                self.pending = None;
                if self.len > 0 {
                    self.len -= 1;
                    self.ring[(self.head + self.len) % RING_SLOTS] = '\0';
                } else {
                    // It deleted a char that had left the window.
                    self.hidden = self.hidden.saturating_sub(1);
                }
                None
            }
            Key::Enter | Key::Other => {
                self.clear();
                None
            }
            Key::Char(c) if c.is_control() => {
                self.clear();
                None
            }
            Key::Char(c) => {
                if mode.is_after_delimiter() {
                    if self.pending.take().is_some()
                        && is_delimiter(c)
                        && let Some(fresh) = self.match_ring(set, within_words)
                    {
                        self.clear();
                        return Some(Fired {
                            index: fresh.index,
                            erase: fresh.erase + 1,
                        });
                    }
                    self.pending = self.push_and_match(set, c, cap, within_words, false);
                    None
                } else {
                    self.pending = None;
                    self.push_and_match(set, c, cap, within_words, true)
                }
            }
        }
    }

    // True when `key` is the app's own echo and must not reach the window.
    fn consume_echo(&mut self, key: Key) -> bool {
        let Some(echo) = self.echo.as_mut() else {
            return false;
        };
        let (consumed, done) = match &mut echo.kind {
            EchoKind::BackspacesOnly => {
                if matches!(key, Key::Backspace) && echo.backspaces_left > 0 {
                    echo.backspaces_left -= 1;
                    (true, echo.backspaces_left == 0 && echo.tail.is_none())
                } else if echo.backspaces_left == 0
                    && let Some(tail) = echo.tail
                    && key == Key::Char(tail)
                {
                    echo.tail = None;
                    (true, true)
                } else {
                    (false, true)
                }
            }
            EchoKind::Exact { text, at } => {
                let consumed = match key {
                    Key::Backspace if echo.backspaces_left > 0 => {
                        echo.backspaces_left -= 1;
                        true
                    }
                    Key::Char(c) if text.get(*at..).and_then(|t| t.chars().next()) == Some(c) => {
                        *at += c.len_utf8();
                        // An app that erased another way, or whose filter dropped only the
                        // backspaces, still never re-fires its own text.
                        echo.backspaces_left = 0;
                        true
                    }
                    Key::Char(c) if *at >= text.len() && echo.tail == Some(c) => {
                        echo.tail = None;
                        echo.backspaces_left = 0;
                        true
                    }
                    _ => false,
                };
                (consumed, *at >= text.len() && echo.tail.is_none())
            }
            EchoKind::SwallowUntilWordEnd => match key {
                Key::Backspace if echo.backspaces_left > 0 => {
                    echo.backspaces_left -= 1;
                    (true, false)
                }
                Key::Char(c) if !c.is_control() => {
                    echo.backspaces_left = 0;
                    (true, false)
                }
                _ => (false, true),
            },
        };
        if !consumed || done {
            self.echo = None;
        }
        consumed
    }

    fn push_and_match(
        &mut self,
        set: &KeywordSet,
        c: char,
        cap: usize,
        within_words: bool,
        clear_on_match: bool,
    ) -> Option<Fired> {
        if cap == 0 {
            // The window is already empty (`key` trimmed it to 0). The char is not kept, but it is
            // still before the caret: forgetting it would let a later set fire a shorter suffix
            // keyword over the longer one this char may start.
            self.hidden = self.hidden.saturating_add(1);
            return None;
        }
        self.evict_to(cap - 1);
        self.ring[(self.head + self.len) % RING_SLOTS] = c;
        self.len += 1;
        let best = self.match_ring(set, within_words);
        if clear_on_match && best.is_some() {
            self.clear();
        }
        best
    }

    fn match_ring(&self, set: &KeywordSet, within_words: bool) -> Option<Fired> {
        let mut node = 0_u32;
        let mut best: Option<Fired> = None;
        let mut whole = true;
        for back in 0..self.len {
            let at = (self.head + self.len - 1 - back) % RING_SLOTS;
            let Some(next) = set.child(node, self.ring[at]) else {
                whole = false;
                break;
            };
            node = next;
            let terminal = set.nodes[node as usize].terminal;
            // Deeper terminals overwrite shallower ones: the longest keyword wins.
            if terminal != NONE
                && set.is_enabled(terminal as usize)
                && (within_words || self.has_left_boundary(back + 1))
            {
                best = Some(Fired {
                    index: terminal,
                    erase: crate::to_u32(back + 1),
                });
            }
        }
        // The walk reached the window's edge, a dropped char sits before it, and an enabled
        // keyword goes on from here: the text may end with that longer keyword, so firing the
        // shorter one could erase too little and insert the wrong snippet. A miss is the safe
        // side, as for a long typo run.
        if whole && self.hidden > 0 && set.extends.get(node as usize).copied().unwrap_or(false) {
            return None;
        }
        best
    }

    fn has_left_boundary(&self, kw_len: usize) -> bool {
        if kw_len < self.len {
            let left_at = (self.head + self.len - 1 - kw_len) % RING_SLOTS;
            !is_word_char(self.ring[left_at])
        } else {
            // Start of the current run (after Enter, control char, Other, or fire) counts as a
            // boundary when nothing was dropped before it.
            self.hidden == 0
        }
    }

    // Drops the oldest chars until at most `keep` are left, wiping each slot.
    fn evict_to(&mut self, keep: usize) {
        while self.len > keep {
            self.ring[self.head] = '\0';
            self.head = (self.head + 1) % RING_SLOTS;
            self.len -= 1;
            self.hidden = self.hidden.saturating_add(1);
        }
    }

    fn clear(&mut self) {
        // The whole ring, not only the live slots: 260 bytes, and it runs only on a fire or reset.
        self.ring = ['\0'; RING_SLOTS];
        self.head = 0;
        self.len = 0;
        self.hidden = 0;
        self.pending = None;
    }

    /// Arms the echo right after a [`Fired`]: `erase` backspaces, then in Type mode the text's
    /// scalars in order (`typed = Some`), in Paste mode nothing more (`None`).
    pub fn arm_echo(&mut self, erase: u32, typed: Option<Arc<str>>) {
        self.arm_echo_with_tail(erase, typed, None);
    }

    /// Arms the echo with an optional trailing kept delimiter char (for `AfterDelimiterKeep`).
    pub fn arm_echo_with_tail(&mut self, erase: u32, typed: Option<Arc<str>>, tail: Option<char>) {
        self.echo = match typed {
            Some(text) if !text.is_empty() => Some(Echo {
                backspaces_left: erase,
                kind: EchoKind::Exact { text, at: 0 },
                tail,
            }),
            _ if erase > 0 || tail.is_some() => Some(Echo {
                backspaces_left: erase,
                kind: EchoKind::BackspacesOnly,
                tail,
            }),
            _ => None,
        };
    }

    /// Arms the echo for a template expansion: `erase` backspaces followed by swallowing every
    /// non-control char until Enter, Other, a control char, or an extra Backspace.
    pub fn arm_template_echo(&mut self, erase: u32) {
        self.echo = Some(Echo {
            backspaces_left: erase,
            kind: EchoKind::SwallowUntilWordEnd,
            tail: None,
        });
    }

    /// Clears the window and the echo.
    pub fn reset(&mut self) {
        self.clear();
        self.echo = None;
    }

    /// Chars the window holds now.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// True when the window holds no char.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[cfg(test)]
mod paste_rule_tests {
    use super::{DEFAULT_PASTE_THRESHOLD, PasteFacts, paste_facts, pastes};

    #[test]
    fn paste_facts_detects_breaks_tabs_and_scalar_count() {
        assert_eq!(
            paste_facts("a\nb"),
            PasteFacts {
                has_breaks: true,
                scalars: 3
            }
        );
        assert_eq!(
            paste_facts("a\tb"),
            PasteFacts {
                has_breaks: true,
                scalars: 3
            }
        );
        assert_eq!(
            paste_facts("çağ"),
            PasteFacts {
                has_breaks: false,
                scalars: 3
            }
        );
    }

    #[test]
    fn pastes_at_threshold_below_and_with_break() {
        let at = PasteFacts {
            has_breaks: false,
            scalars: DEFAULT_PASTE_THRESHOLD,
        };
        let below = PasteFacts {
            has_breaks: false,
            scalars: DEFAULT_PASTE_THRESHOLD - 1,
        };
        let with_break = PasteFacts {
            has_breaks: true,
            scalars: 2,
        };
        assert!(pastes(at, DEFAULT_PASTE_THRESHOLD));
        assert!(!pastes(below, DEFAULT_PASTE_THRESHOLD));
        assert!(pastes(with_break, DEFAULT_PASTE_THRESHOLD));
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod helper_tests {
    use super::{KeywordError, MAX_KEYWORD_CHARS, MIN_KEYWORD_CHARS, NONE, equal_chain};

    #[test]
    fn equal_chain_yields_none_one_and_three() {
        let next = [NONE, 2, 3, NONE];
        assert_eq!(
            equal_chain(NONE, &next).collect::<Vec<_>>(),
            Vec::<u32>::new()
        );
        assert_eq!(equal_chain(0, &next).collect::<Vec<_>>(), vec![0]);
        assert_eq!(equal_chain(1, &next).collect::<Vec<_>>(), vec![1, 2, 3]);
    }

    #[test]
    fn keyword_error_display_matches_constants() {
        assert_eq!(
            KeywordError::TooShort.to_string(),
            format!("a keyword needs at least {MIN_KEYWORD_CHARS} characters")
        );
        assert_eq!(
            KeywordError::TooLong.to_string(),
            format!("a keyword has at most {MAX_KEYWORD_CHARS} characters")
        );
    }

    #[test]
    fn stale_pending_index_never_fires_after_set_replaces_keywords() {
        use super::{ExpansionMode, Key, KeyWindow, KeywordSet};

        let set_before =
            KeywordSet::build_with_mode(["!aa", "!bb"], ExpansionMode::AfterDelimiterKeep);
        let mut win = KeyWindow::new();
        for ch in "!aa".chars() {
            assert!(
                win.key_with_mode(
                    &set_before,
                    Key::Char(ch),
                    ExpansionMode::AfterDelimiterKeep,
                    false
                )
                .is_none()
            );
        }
        // Snippet 0 ("!aa") was deleted so index 0 is now "!bb".
        let set_after = KeywordSet::build_with_mode(["!bb"], ExpansionMode::AfterDelimiterKeep);
        let fired = win.key_with_mode(
            &set_after,
            Key::Char(' '),
            ExpansionMode::AfterDelimiterKeep,
            false,
        );
        assert!(
            fired.is_none(),
            "stale pending index must not fire unrelated snippet after KeywordSet rebuild"
        );
    }
}
