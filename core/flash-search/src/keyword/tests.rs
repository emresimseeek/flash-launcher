use std::sync::Arc;

use super::{
    Fired, Key, KeyWindow, KeywordError, KeywordSet, MAX_KEYWORD_CHARS, MIN_KEYWORD_CHARS,
    check_keyword,
};

fn feed(window: &mut KeyWindow, set: &KeywordSet, text: &str) -> Vec<(usize, Fired)> {
    let mut fired = Vec::new();
    for (i, c) in text.chars().enumerate() {
        if let Some(f) = window.key(set, Key::Char(c)) {
            fired.push((i, f));
        }
    }
    fired
}

fn fires(set: &KeywordSet, text: &str) -> Vec<u32> {
    let mut w = KeyWindow::new();
    feed(&mut w, set, text)
        .into_iter()
        .map(|(_, f)| f.index)
        .collect()
}

#[test]
fn check_keyword_refuses_each_rule() {
    assert_eq!(check_keyword("a"), Err(KeywordError::TooShort));
    assert_eq!(check_keyword(""), Err(KeywordError::TooShort));
    assert_eq!(check_keyword("ab"), Ok(()));
    assert_eq!(check_keyword(&"a".repeat(64)), Ok(()));
    assert_eq!(check_keyword(&"a".repeat(65)), Err(KeywordError::TooLong));
    assert_eq!(check_keyword("a b"), Err(KeywordError::Whitespace));
    assert_eq!(check_keyword("a\u{a0}b"), Err(KeywordError::Whitespace));
    assert_eq!(check_keyword("a\u{7}b"), Err(KeywordError::Control));
    assert_eq!(check_keyword("e\u{301}x"), Err(KeywordError::CombiningMark));
    for ok in ["@@mail", ";çay", ";sig", ";d", "//x", "微信"] {
        assert_eq!(check_keyword(ok), Ok(()), "{ok:?}");
    }
    // Scalars, not bytes: 64 two-byte chars is 128 bytes and still allowed; 1 four-byte char is not.
    assert_eq!(check_keyword(&"ç".repeat(64)), Ok(()));
    assert_eq!(check_keyword(&"ç".repeat(65)), Err(KeywordError::TooLong));
    assert_eq!(check_keyword("😀"), Err(KeywordError::TooShort));
    assert_eq!((MIN_KEYWORD_CHARS, MAX_KEYWORD_CHARS), (2, 64));
}

#[test]
fn error_messages_never_carry_the_keyword() {
    for e in [
        KeywordError::TooShort,
        KeywordError::TooLong,
        KeywordError::Whitespace,
        KeywordError::Control,
        KeywordError::CombiningMark,
    ] {
        assert!(e.to_string().starts_with("a keyword"), "{e}");
    }
}

#[test]
fn prefix_infix_and_equal_pairs_conflict_in_both_orders() {
    for (a, b) in [(":d", ":date"), ("ab", "xaby"), ("@@m", "@@m")] {
        for (first, second) in [(a, b), (b, a)] {
            let set = KeywordSet::build([first, second]);
            assert!(set.is_conflicted(0), "{first} / {second}");
            assert!(set.is_conflicted(1), "{first} / {second}");
            assert!(set.is_enabled(0), "the older one keeps working");
            assert!(!set.is_enabled(1), "the higher index is disabled");
            assert_eq!(set.disabled_count(), 1);
        }
    }
}

#[test]
fn a_suffix_pair_is_no_conflict_and_the_longest_wins() {
    let set = KeywordSet::build([";sig", "x;sig"]);
    assert!(!set.is_conflicted(0));
    assert!(!set.is_conflicted(1));
    assert_eq!(fires(&set, "x;sig"), [1]);
    assert_eq!(fires(&set, "y;sig"), [0]);
    let set = KeywordSet::build(["x;sig", ";sig"]);
    assert_eq!(fires(&set, "x;sig"), [0]);
    assert_eq!(fires(&set, "y;sig"), [1]);
}

#[test]
fn a_keyword_conflicting_only_with_a_disabled_one_is_conflicted_but_enabled() {
    // "xa1y" holds "a1" before its end and is disabled; "xa1" starts "xa1y" (a conflict with the
    // disabled one) and ends with "a1" (a suffix, no conflict), so it still fires.
    let set = KeywordSet::build(["a1", "xa1y", "xa1"]);
    assert!(set.is_enabled(0));
    assert!(!set.is_enabled(1));
    assert!(set.is_conflicted(2));
    assert!(set.is_enabled(2));
    assert_eq!(fires(&set, "xa1"), [2]);
    // "abcd" only ends with "bcd"; "abcde" holds both before its end.
    let set = KeywordSet::build(["bcd", "abcd", "abcde"]);
    assert!(set.is_enabled(0) && set.is_enabled(1));
    assert!(!set.is_enabled(2));
}

#[test]
fn invalid_keywords_keep_their_index_and_conflict_with_nothing() {
    let set = KeywordSet::build(["a", "a b", "ab"]);
    assert_eq!(set.len(), 3);
    assert!(!set.is_enabled(0) && set.is_conflicted(0));
    assert!(!set.is_enabled(1) && set.is_conflicted(1));
    assert!(set.is_enabled(2) && !set.is_conflicted(2));
    assert_eq!(fires(&set, "ab"), [2]);
}

#[test]
fn window_len_ignores_disabled_keywords() {
    let set = KeywordSet::build([":d", ":date-long-keyword"]);
    assert_eq!(set.window_len(), 2);
    assert_eq!(KeywordSet::build([]).window_len(), 0);
    assert!(KeywordSet::default().is_empty());
}

#[test]
fn mail_fires_on_the_sixth_key_and_anywhere() {
    let set = KeywordSet::build(["@@mail"]);
    let mut w = KeyWindow::new();
    let got = feed(&mut w, &set, "@@mail");
    assert_eq!(got, [(5, Fired { index: 0, erase: 6 })]);
    assert_eq!(fires(&set, "hi@@mail"), [0]);
    assert_eq!(fires(&set, "hi @@mail"), [0]);
    assert_eq!(fires(&set, "@@MAIL").len(), 0, "case-sensitive");
    assert_eq!(fires(&set, "@@mai").len(), 0);
}

#[test]
fn non_ascii_keywords_match_exactly() {
    let set = KeywordSet::build([";çay"]);
    let mut w = KeyWindow::new();
    assert_eq!(
        feed(&mut w, &set, ";çay"),
        [(3, Fired { index: 0, erase: 4 })]
    );
    assert_eq!(fires(&set, ";cay").len(), 0);
}

#[test]
fn the_window_clears_after_a_fire() {
    let set = KeywordSet::build(["ab", "bc"]);
    // After "ab" fires, the "b" is gone, so "c" cannot complete "bc".
    assert_eq!(fires(&set, "abc"), [0]);
    let mut w = KeyWindow::new();
    feed(&mut w, &set, "ab");
    assert!(w.is_empty());
}

#[test]
fn backspace_pops_and_is_a_no_op_on_empty() {
    let set = KeywordSet::build(["@@mail"]);
    let mut w = KeyWindow::new();
    assert_eq!(w.key(&set, Key::Backspace), None);
    feed(&mut w, &set, "@@maxx");
    assert_eq!(w.key(&set, Key::Backspace), None);
    assert_eq!(w.key(&set, Key::Backspace), None);
    assert_eq!(w.len(), 4);
    assert_eq!(feed(&mut w, &set, "il").len(), 1);
}

#[test]
fn enter_other_and_control_chars_clear() {
    let set = KeywordSet::build(["@@mail"]);
    for reset in [Key::Enter, Key::Other, Key::Char('\t'), Key::Char('\u{1b}')] {
        let mut w = KeyWindow::new();
        feed(&mut w, &set, "@@ma");
        assert_eq!(w.key(&set, reset), None);
        assert!(w.is_empty(), "{reset:?}");
        assert_eq!(feed(&mut w, &set, "il").len(), 0, "{reset:?}");
    }
}

#[test]
fn the_window_never_holds_more_than_the_longest_keyword() {
    let set = KeywordSet::build(["@@mail", ";x"]);
    let mut w = KeyWindow::new();
    feed(&mut w, &set, &"q".repeat(70));
    assert_eq!(w.len(), 6);
    assert_eq!(feed(&mut w, &set, "@@mail").len(), 1);
}

#[test]
fn a_typo_run_longer_than_the_window_does_not_fire() {
    // The window holds 6 chars for "@@mail", so "@@maxxxx" keeps only "maxxxx"; after four
    // backspaces "ma" is left and "il" makes "mail", not "@@mail". A fixed 64-char window would
    // fire here, at the cost of holding more typed text.
    let set = KeywordSet::build(["@@mail"]);
    let mut w = KeyWindow::new();
    feed(&mut w, &set, "@@maxxxx");
    for _ in 0..4 {
        w.key(&set, Key::Backspace);
    }
    assert_eq!(feed(&mut w, &set, "il").len(), 0);
}

fn fire_then_echo(
    set: &KeywordSet,
    w: &mut KeyWindow,
    typed: &str,
    text: Option<&str>,
) -> Option<Fired> {
    let fired = feed(w, set, typed).pop().map(|(_, f)| f)?;
    w.arm_echo(fired.erase, text.map(Arc::from));
    Some(fired)
}

#[test]
fn type_mode_consumes_its_backspaces_then_its_text() {
    let set = KeywordSet::build([";loop"]);
    let mut w = KeyWindow::new();
    let f = fire_then_echo(&set, &mut w, ";loop", Some("a;loop")).unwrap();
    for _ in 0..f.erase {
        assert_eq!(w.key(&set, Key::Backspace), None);
    }
    assert_eq!(
        feed(&mut w, &set, "a;loop").len(),
        0,
        "the echo never re-fires"
    );
    assert!(w.is_empty(), "consumed keys never reach the window");
    assert_eq!(
        feed(&mut w, &set, ";loop").len(),
        1,
        "typing it again expands again"
    );
}

#[test]
fn a_self_referencing_text_never_refires_without_its_backspaces() {
    let set = KeywordSet::build([";loop"]);
    let mut w = KeyWindow::new();
    fire_then_echo(&set, &mut w, ";loop", Some("a;loop")).unwrap();
    assert_eq!(feed(&mut w, &set, "a;loop").len(), 0);
    // The outstanding backspaces were forgotten, so a real backspace now pops normally.
    assert_eq!(feed(&mut w, &set, ";loop").len(), 1);
}

#[test]
fn paste_mode_consumes_backspaces_only() {
    let set = KeywordSet::build(["@@mail"]);
    let mut w = KeyWindow::new();
    fire_then_echo(&set, &mut w, "@@mail", None).unwrap();
    for _ in 0..6 {
        assert_eq!(w.key(&set, Key::Backspace), None);
    }
    // The echo disarmed after its sixth backspace; the next real one pops normally.
    feed(&mut w, &set, "@@maz");
    w.key(&set, Key::Backspace);
    assert_eq!(feed(&mut w, &set, "il").len(), 1);
}

#[test]
fn a_mismatching_key_disarms_and_is_processed_normally() {
    let set = KeywordSet::build(["@@mail"]);
    let mut w = KeyWindow::new();
    fire_then_echo(&set, &mut w, "@@mail", None).unwrap();
    // The app's filter dropped the echo: the user's next real keyword still fires.
    assert_eq!(feed(&mut w, &set, "@@mail").len(), 1);
    let mut w = KeyWindow::new();
    fire_then_echo(&set, &mut w, "@@mail", Some("x@y")).unwrap();
    assert_eq!(feed(&mut w, &set, "@@mail").len(), 1);
}

#[test]
fn other_disarms_the_echo() {
    let set = KeywordSet::build([";loop"]);
    let mut w = KeyWindow::new();
    fire_then_echo(&set, &mut w, ";loop", Some("a;loop")).unwrap();
    assert_eq!(w.key(&set, Key::Other), None);
    // Disarmed: the text's chars now reach the window and can fire.
    assert_eq!(feed(&mut w, &set, "a;loop").len(), 1);
}

#[test]
fn a_backspace_beyond_the_count_disarms_and_pops() {
    let set = KeywordSet::build(["@@mail"]);
    let mut w = KeyWindow::new();
    fire_then_echo(&set, &mut w, "@@mail", Some("abc")).unwrap();
    for _ in 0..6 {
        w.key(&set, Key::Backspace);
    }
    feed(&mut w, &set, "ab");
    // The text expects 'c'; a backspace disarms and pops nothing (the window is empty).
    assert_eq!(w.key(&set, Key::Backspace), None);
    assert_eq!(feed(&mut w, &set, "@@mail").len(), 1);
}

#[test]
fn reset_clears_window_and_echo() {
    let set = KeywordSet::build([";loop"]);
    let mut w = KeyWindow::new();
    fire_then_echo(&set, &mut w, ";loop", Some("a;loop")).unwrap();
    feed(&mut w, &set, ";lo");
    w.reset();
    assert!(w.is_empty());
    assert_eq!(feed(&mut w, &set, "a;loop").len(), 1);
}

#[test]
fn a_window_keeps_working_across_sets() {
    let old = KeywordSet::build(["@@mail"]);
    let new = KeywordSet::build(["@@mail", ";sig"]);
    let mut w = KeyWindow::new();
    feed(&mut w, &old, ";si");
    assert_eq!(w.key(&new, Key::Char('g')).map(|f| f.index), Some(1));
    // A shorter window after the swap drops the oldest chars.
    let short = KeywordSet::build([";s"]);
    feed(&mut w, &new, "@@mai");
    assert_eq!(w.key(&short, Key::Char('x')), None);
    assert_eq!(
        w.len(),
        2,
        "the window holds at most the new longest keyword"
    );
}

#[test]
fn the_worst_case_set_never_fires_falsely() {
    // 1000 keywords of 64 scalars sharing a 63-char run: every key walks 63 levels and then misses.
    let keywords: Vec<String> = (0..1000_u32)
        .map(|i| {
            let lead = char::from_u32(0x4E00 + i).unwrap();
            format!("{lead}{}", "a".repeat(63))
        })
        .collect();
    let set = KeywordSet::build(keywords.iter().map(String::as_str));
    assert_eq!(set.disabled_count(), 0);
    assert_eq!(set.window_len(), 64);
    let mut w = KeyWindow::new();
    for _ in 0..10_000 {
        assert_eq!(w.key(&set, Key::Char('a')), None);
    }
    let mut typed = String::from("\u{4E07}");
    typed.push_str(&"a".repeat(63));
    assert_eq!(fires(&set, &typed), [7]);
}

// Every slot outside the live window must be '\0', so no typed char outlives the window
// (typed keys are private).
fn assert_nothing_beyond_the_window(w: &KeyWindow, step: &str) {
    for (i, &c) in w.ring.iter().enumerate() {
        let offset = (i + MAX_KEYWORD_CHARS - w.head) % MAX_KEYWORD_CHARS;
        if offset >= w.len {
            assert_eq!(c, '\0', "slot {i} still holds a char after {step}");
        }
    }
}

#[test]
fn no_typed_char_stays_in_the_ring_beyond_the_window() {
    let set = KeywordSet::build(["@@mail"]);
    let mut w = KeyWindow::new();
    // Past 64 chars, so the write position has wrapped the whole ring.
    feed(&mut w, &set, &"hunter2-secret-password-typed".repeat(3));
    assert_nothing_beyond_the_window(&w, "eviction");
    w.key(&set, Key::Backspace);
    w.key(&set, Key::Backspace);
    assert_nothing_beyond_the_window(&w, "backspace");
    for reset in [Key::Enter, Key::Other, Key::Char('\t')] {
        feed(&mut w, &set, &"hunter2-secret".repeat(5));
        w.key(&set, reset);
        assert!(w.is_empty());
        assert_nothing_beyond_the_window(&w, &format!("{reset:?}"));
    }
    feed(&mut w, &set, &"hunter2-secret".repeat(5));
    assert_eq!(feed(&mut w, &set, "@@mail").len(), 1);
    assert_nothing_beyond_the_window(&w, "a fire");
    feed(&mut w, &set, &"hunter2-secret".repeat(5));
    w.reset();
    assert_nothing_beyond_the_window(&w, "reset");
    feed(&mut w, &set, &"hunter2-secret".repeat(5));
    let short = KeywordSet::build([";s"]);
    w.key(&short, Key::Char('x'));
    assert_nothing_beyond_the_window(&w, "a shorter window");
    let none = KeywordSet::build(Vec::<&str>::new());
    w.key(&none, Key::Char('x'));
    assert!(w.is_empty());
    assert_nothing_beyond_the_window(&w, "an empty set");
}

#[test]
fn debug_shows_no_typed_char_and_no_echo_text() {
    let set = KeywordSet::build([";loop"]);
    let mut w = KeyWindow::new();
    feed(&mut w, &set, "Ж☃Ж");
    w.arm_echo(5, Some(Arc::from("€ßÆ")));
    let shown = format!("{w:?}");
    for c in ['Ж', '☃', '€', 'ß', 'Æ'] {
        assert!(!shown.contains(c), "{c:?} in {shown}");
    }
}

#[test]
fn a_dropped_char_never_lets_the_shorter_suffix_fire_for_the_longer() {
    // "x" leaves the 5-char window, two backspaces then leave ";si" with the "x"
    // still in the text, and "g" completes "x;sig" in the text but only ";sig" in the window.
    // Firing ";sig" would erase too little and insert the other snippet.
    let set = KeywordSet::build(["x;sig", ";sig"]);
    assert!(set.is_enabled(0) && set.is_enabled(1));
    let mut w = KeyWindow::new();
    assert_eq!(feed(&mut w, &set, "x;sixx").len(), 0);
    w.key(&set, Key::Backspace);
    w.key(&set, Key::Backspace);
    assert_eq!(w.key(&set, Key::Char('g')), None);
    // Without a dropped char both members still fire, the longest first.
    assert_eq!(fires(&set, ";sig"), [1]);
    assert_eq!(fires(&set, "x;sig"), [0]);
    assert_eq!(fires(&set, "ab;sig"), [1]);
}

#[test]
fn a_full_window_still_fires_the_shorter_suffix_in_running_text() {
    // "x;ab" is disabled (prefix "x;" is older) but stays in the trie; the window is full when
    // ";ab" completes, so nothing longer can be hidden and ";ab" fires.
    let set = KeywordSet::build(["x;", "x;ab", ";ab"]);
    assert!(!set.is_enabled(1));
    assert_eq!(set.window_len(), 3);
    assert_eq!(fires(&set, "hello ;ab"), [2]);
}

#[test]
fn only_an_enabled_longer_keyword_can_hold_back_a_fire() {
    // The window is not full and a char was dropped, but the only longer path ("x;ab") is
    // disabled, so no enabled keyword can be hidden behind the window's edge.
    let set = KeywordSet::build(["x;", "x;ab", ";ab", "@@mail"]);
    assert_eq!(set.window_len(), 6);
    let mut w = KeyWindow::new();
    feed(&mut w, &set, "hello;xxxxx");
    for _ in 0..5 {
        w.key(&set, Key::Backspace);
    }
    assert_eq!(w.len(), 1);
    assert_eq!(
        feed(&mut w, &set, "ab").pop().map(|(_, f)| f.index),
        Some(2)
    );
}

#[test]
fn backspacing_over_every_dropped_char_makes_the_run_whole_again() {
    // Six backspaces delete the five window chars and the dropped "a": what is left before the
    // caret was typed before this run, which the matcher never sees (as after a reset).
    let set = KeywordSet::build(["x;sig", ";sig"]);
    let mut w = KeyWindow::new();
    feed(&mut w, &set, "abcdef");
    for _ in 0..6 {
        w.key(&set, Key::Backspace);
    }
    assert_eq!(
        feed(&mut w, &set, ";sig").pop().map(|(_, f)| f.index),
        Some(1)
    );
}

// A tiny deterministic generator, so the model check needs no dependency and repeats exactly.
struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap()
    }
}

#[test]
fn the_window_agrees_with_an_unbounded_model_or_stays_silent() {
    // The model keeps the whole run since the last reset. A fire must be the model's answer; a
    // silence where the model fires is allowed only while part of the run has left the window.
    let alphabet = [';', 'a', 'b', 'x'];
    let mut rng = XorShift(0x9E37_79B9_7F4A_7C15);
    for round in 0..4000 {
        let keywords: Vec<String> = (0..=rng.below(4))
            .map(|_| {
                (0..2 + rng.below(4))
                    .map(|_| alphabet[rng.below(alphabet.len())])
                    .collect()
            })
            .collect();
        let set = KeywordSet::build(keywords.iter().map(String::as_str));
        let chars: Vec<Vec<char>> = keywords.iter().map(|k| k.chars().collect()).collect();
        let mut w = KeyWindow::new();
        let mut run: Vec<char> = Vec::new();
        for step in 0..60 {
            let roll = rng.below(20);
            let key = if roll < 14 {
                Key::Char(alphabet[rng.below(alphabet.len())])
            } else if roll < 19 {
                Key::Backspace
            } else {
                Key::Other
            };
            let got = w.key(&set, key);
            let expected = match key {
                Key::Char(c) => {
                    run.push(c);
                    (0..chars.len())
                        .filter(|&i| set.is_enabled(i) && run.ends_with(&chars[i]))
                        .max_by_key(|&i| chars[i].len())
                        .map(|i| Fired {
                            index: u32::try_from(i).unwrap(),
                            erase: u32::try_from(chars[i].len()).unwrap(),
                        })
                }
                Key::Backspace => {
                    run.pop();
                    None
                }
                Key::Enter | Key::Other => {
                    run.clear();
                    None
                }
            };
            let case = format!("round {round} step {step}: {keywords:?} run {run:?}");
            match got {
                Some(f) => {
                    assert_eq!(Some(f), expected, "{case}");
                    run.clear();
                }
                None if expected.is_some() => {
                    assert!(
                        run.len() > w.len(),
                        "silent with the whole run seen: {case}"
                    );
                }
                None => {}
            }
            assert!(w.len() <= set.window_len(), "{case}");
        }
    }
}

#[test]
fn a_backspace_under_a_shorter_set_trims_the_window_first() {
    // The bound must hold after every key, not only after the next char.
    let long = KeywordSet::build([";abcdefghijklmnopqrs"]);
    let short = KeywordSet::build([";s"]);
    let mut w = KeyWindow::new();
    feed(&mut w, &long, ";abcdefghijklmnopqr");
    assert_eq!(w.len(), 19);
    assert_eq!(w.key(&short, Key::Backspace), None);
    assert_eq!(w.len(), 1, "trimmed to the 2-char window, then popped");
    assert_nothing_beyond_the_window(&w, "a backspace under a shorter set");
    feed(&mut w, &long, ";abcdefghijklmnopqr");
    let none = KeywordSet::build(Vec::<&str>::new());
    assert_eq!(w.key(&none, Key::Backspace), None);
    assert!(w.is_empty());
    assert_nothing_beyond_the_window(&w, "a backspace under an empty set");
}

#[test]
fn a_disabled_keyword_inside_the_window_never_fires() {
    // ":d" is disabled by the older ":date" but is in the trie and fits the 5-char window.
    let set = KeywordSet::build([":date", ":d"]);
    assert!(set.is_enabled(0) && !set.is_enabled(1));
    assert_eq!(set.window_len(), 5);
    assert_eq!(fires(&set, ":d").len(), 0);
    assert_eq!(fires(&set, ":date"), [0]);
}

#[test]
fn an_extra_backspace_before_the_typed_text_disarms_the_echo() {
    let set = KeywordSet::build([";loop"]);
    let mut w = KeyWindow::new();
    let f = fire_then_echo(&set, &mut w, ";loop", Some("a;loop")).unwrap();
    assert_eq!(f.erase, 5);
    for _ in 0..6 {
        assert_eq!(w.key(&set, Key::Backspace), None);
    }
    assert!(w.echo.is_none(), "the sixth backspace was the user's own");
    assert_eq!(feed(&mut w, &set, "a;loop").len(), 1);
}

#[test]
fn a_paste_echo_stays_armed_until_its_last_backspace() {
    let set = KeywordSet::build(["@@mail"]);
    let mut w = KeyWindow::new();
    w.arm_echo(6, None);
    assert!(w.echo.is_some(), "a paste of erase 6 expects 6 backspaces");
    w.reset();
    w.arm_echo(2, None);
    w.key(&set, Key::Backspace);
    assert!(w.echo.is_some(), "one backspace still expected");
    w.key(&set, Key::Backspace);
    assert!(w.echo.is_none());
    w.arm_echo(0, None);
    assert!(w.echo.is_none(), "nothing to expect");
    w.arm_echo(0, Some(Arc::from("")));
    assert!(w.echo.is_none(), "nothing to expect");
}

#[test]
fn is_empty_is_false_for_a_filled_set_and_window() {
    let set = KeywordSet::build(["ab"]);
    assert!(!set.is_empty());
    let mut w = KeyWindow::new();
    assert!(w.is_empty());
    assert_eq!(w.key(&set, Key::Char('a')), None);
    assert!(!w.is_empty());
}

#[test]
fn debug_shows_the_window_shape() {
    let set = KeywordSet::build([";loop"]);
    let mut w = KeyWindow::new();
    feed(&mut w, &set, "abc");
    w.arm_echo(5, Some(Arc::from("x")));
    let shown = format!("{w:?}");
    for part in ["KeyWindow", "len: 3", "echo_armed: true"] {
        assert!(shown.contains(part), "{part:?} missing in {shown}");
    }
}

#[test]
fn a_char_typed_while_no_keyword_is_enabled_still_counts_before_the_caret() {
    // With no enabled keyword the char was dropped and the run forgotten, so a
    // set swap mid-word let the shorter suffix keyword fire over the longer one.
    let empty = KeywordSet::build(Vec::<&str>::new());
    let pair = KeywordSet::build(["x;sig", ";sig"]);
    let mut w = KeyWindow::new();
    assert_eq!(w.key(&empty, Key::Char('x')), None);
    let mut last = None;
    for c in ";sig".chars() {
        last = w.key(&pair, Key::Char(c));
    }
    assert_eq!(
        last, None,
        "the text ends with x;sig, so ;sig must not fire"
    );

    let pair = KeywordSet::build(["x;sig", "ig"]);
    let mut w = KeyWindow::new();
    for c in "x;s".chars() {
        assert_eq!(w.key(&empty, Key::Char(c)), None);
    }
    assert_eq!(w.key(&pair, Key::Char('i')), None);
    assert_eq!(w.key(&pair, Key::Char('g')), None);
}
