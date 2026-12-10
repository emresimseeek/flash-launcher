//! `cargo xtask docrefs [--changed]`: fails when a tracked source file points into the local
//! planning folder, which is never pushed, so a pointer there leaves a reader of the code with
//! nothing. Comments, test names and log lines must carry their reason themselves.
//!
//! The scan is line based and not limited to comments: the forbidden shapes (decision numbers,
//! section signs, the planning file names) have no business in code either, and a scanner that
//! does not parse four languages cannot miss a comment form it does not know.

/// Files the scan never reads: the planning folder itself, prose (Markdown is not code and may
/// explain the rule), generated lock data, and the ignore list that keeps the folder out of git.
fn is_exempt(path: &str) -> bool {
    path.starts_with(PLANNING_DIR)
        || std::path::Path::new(path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        || path.ends_with("Cargo.lock")
        || path == ".gitignore"
}

/// Built from parts so this file does not match its own rule.
const PLANNING_DIR: &str = concat!("do", "cs/");
const SECTION_SIGN: char = '\u{a7}';
/// What the planning folder holds; any other `docs/` (a test tree's folder) is just a name.
const PLANNING_FILES: &[&str] = &[
    concat!("DES", "IGN"),
    concat!("PL", "AN"),
    "specs",
    "reference",
    "research",
    "gaps",
    "owner-",
];

/// The digits a decision number (`P` and digits) carries at most: the planning files number
/// decisions into the thousands, while a longer run is an id or a count.
const DECISION_DIGITS_MAX: usize = 4;
/// The digits a gap, decision, spec, review, milestone or question item (one capital letter and
/// digits) carries at most: those lists stay under a thousand entries.
const ITEM_DIGITS_MAX: usize = 3;
/// The digits each side of a review item pair (two such items joined by `/`) carries at most:
/// review rounds list a few dozen items.
const PAIR_DIGITS_MAX: usize = 2;
/// The digits of a lettered subsection id (`5a`, `12b`): sections run under a hundred.
const SECTION_DIGITS: std::ops::RangeInclusive<usize> = 1..=2;
/// The planning files letter subsections from `a`, so the letters stop at `g`: units (`30s`,
/// `4k`) and literal suffixes (`1u`) stay out.
const SECTION_LETTERS: std::ops::RangeInclusive<u8> = b'a'..=b'g';
/// The lists whose items carry a letter and a number: gaps, decisions and spec items.
const ITEM_LETTERS: &[u8] = b"GDS";
/// The same lists inside a `snake_case` or `kebab-case` name, which lowercases them.
const ITEM_LETTERS_LOWER: &[u8] = b"gds";
/// Review, milestone and question item letters, as they stand alone in parentheses.
const BARE_ITEM_LETTERS: &[u8] = b"ABMQ";
/// Review item letters, as they pair up with a slash.
const PAIR_LETTERS: &[u8] = b"ABCDGS";

/// One forbidden reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub what: &'static str,
}

/// A word of a line: a run of ASCII letters and digits, with where it starts.
struct Word<'a> {
    text: &'a str,
    start: usize,
}

impl Word<'_> {
    /// The byte offset just after the word.
    fn end(&self) -> usize {
        self.start + self.text.len()
    }

    /// The byte of `line` just before the word, if any.
    fn byte_before(&self, line: &str) -> Option<u8> {
        self.start
            .checked_sub(1)
            .map(|before| line.as_bytes()[before])
    }

    /// The byte of `line` just after the word, if any.
    fn byte_after(&self, line: &str) -> Option<u8> {
        line.as_bytes().get(self.end()).copied()
    }
}

fn words(line: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in line.char_indices() {
        // Underscores split too, so a test name's words are checked like prose.
        let is_part = c.is_ascii_alphanumeric();
        match (is_part, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push(Word {
                    text: &line[s..i],
                    start: s,
                });
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(Word {
            text: &line[s..],
            start: s,
        });
    }
    out
}

/// `X` followed by 1 to `max` digits and nothing else, `X` one of `letters`.
fn is_numbered(word: &str, letters: &[u8], max: usize) -> bool {
    let bytes = word.as_bytes();
    bytes.len() >= 2
        && bytes.len() <= max + 1
        && letters.contains(&bytes[0])
        && bytes[1..].iter().all(u8::is_ascii_digit)
}

fn is_word(word: Option<&Word<'_>>, text: &str) -> bool {
    word.is_some_and(|w| w.text.eq_ignore_ascii_case(text))
}

fn starts_with_digit(word: Option<&Word<'_>>) -> bool {
    word.is_some_and(|w| w.text.as_bytes()[0].is_ascii_digit())
}

/// Every piece is a non-empty run of digits.
fn all_digit_pieces<'a>(mut pieces: impl Iterator<Item = &'a str>) -> bool {
    pieces.all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The review item and round shapes that follow "review": `B8`, `r2`, `0.7`, `round`.
fn is_review_item(word: Option<&Word<'_>>) -> bool {
    word.is_some_and(|w| {
        let b = w.text.as_bytes();
        w.text.eq_ignore_ascii_case("round")
            || b[0].is_ascii_digit()
            || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1..].iter().all(u8::is_ascii_digit))
    })
}

/// A lettered subsection id such as `5a` or `9b.3`.
fn is_lettered_section(text: &str) -> bool {
    let mut pieces = text.split('.');
    let head = pieces.next().unwrap_or_default().as_bytes();
    let Some((&letter, digits)) = head.split_last() else {
        return false;
    };
    SECTION_DIGITS.contains(&digits.len())
        && digits.iter().all(u8::is_ascii_digit)
        && SECTION_LETTERS.contains(&letter)
        && all_digit_pieces(pieces)
}

/// The groups in parentheses that follow a space; a call such as `Some(2.5)` has no space before
/// its parenthesis, so it is never one.
fn spaced_groups(line: &str) -> impl Iterator<Item = &str> {
    line.match_indices(" (").filter_map(|(at, _)| {
        let rest = &line[at + 2..];
        rest.find(')').map(|end| &rest[..end])
    })
}

/// Section numbers alone in parentheses (one or a comma list, dotted or lettered, maybe with a
/// quoted label after them) name sections of a planning file.
fn has_bare_section_number(line: &str) -> bool {
    spaced_groups(line).any(|inner| {
        !inner.is_empty()
            && inner.split(", ").all(|part| {
                let part = part.split_once(" \"").map_or(part, |(id, _)| id);
                if is_lettered_section(part) {
                    return true;
                }
                let part = part.trim_end_matches(|c: char| c.is_ascii_lowercase());
                part.split('.').count() >= 2 && all_digit_pieces(part.split('.'))
            })
    })
}

/// A decision named only by its kind, such as `(pre-run decision)`, which says nothing without the
/// planning file that lists it.
fn has_named_decision(line: &str) -> bool {
    spaced_groups(line).any(|inner| {
        inner.ends_with(" decision")
            && inner
                .bytes()
                .all(|b| b.is_ascii_alphabetic() || b == b' ' || b == b'-')
    })
}

/// Percentiles (`p95_ms`) and standard file format tokens (`P12` for PKCS#12) that share the
/// shape of a decision number.
fn is_exempt_p_token(word: &str) -> bool {
    matches!(word, "P12" | "p50" | "p75" | "p90" | "p95" | "p99" | "p999")
}

/// The pointers that start at a keyword (review, owner, spec, fix) of word `i`; `is_spaced` says a
/// space or `_` follows it.
fn keyword_finding(line: &str, ws: &[Word<'_>], i: usize, is_spaced: bool) -> Option<&'static str> {
    let w = &ws[i];
    let prev = i.checked_sub(1).and_then(|p| ws.get(p));
    let next = ws.get(i + 1);
    let lower = w.text.to_ascii_lowercase();
    match lower.as_str() {
        "review" => {
            let is_assign = next.is_some_and(|n| line[w.end()..n.start].contains('='));
            ((is_spaced && !is_assign && is_review_item(next)) || is_word(prev, "gap"))
                .then_some("a review pointer")
        }
        "owner" => {
            let is_question = next.is_some_and(|n| is_numbered(n.text, b"Q", ITEM_DIGITS_MAX));
            // An opening parenthesis after a space marks a pointer; after a name it is a call.
            let is_paren = w.byte_before(line) == Some(b'(')
                && (w.start < 2 || !line.as_bytes()[w.start - 2].is_ascii_alphanumeric())
                && matches!(w.byte_after(line), Some(b',' | b';' | b':' | b')'));
            let is_option = is_word(next, "option") && starts_with_digit(ws.get(i + 2));
            (is_question || is_paren || is_option).then_some("an owner decision pointer")
        }
        "spec" | "specs" => {
            let has_apostrophe = line[w.end()..].starts_with("'s");
            // A version before the word splits into digit words, so the article is further back.
            let article = ws[..i]
                .iter()
                .rev()
                .find(|w| !w.text.as_bytes()[0].is_ascii_digit());
            let is_after_article = ["the", "per", "this", "its"]
                .iter()
                .any(|t| is_word(article, t));
            let is_numbered_next = is_spaced
                && (starts_with_digit(next)
                    || next.is_some_and(|n| is_numbered(n.text, b"S", ITEM_DIGITS_MAX)));
            (has_apostrophe || is_after_article || is_numbered_next).then_some("a spec pointer")
        }
        "fix" if is_word(next, "round") => Some("a review-round pointer"),
        _ => None,
    }
}

/// What the line as a whole points at, before its words are looked at.
fn shape_finding(line: &str) -> Option<&'static str> {
    if line.contains(SECTION_SIGN) {
        return Some("a section sign");
    }
    if PLANNING_FILES
        .iter()
        .any(|name| line.contains(&format!("{PLANNING_DIR}{name}")))
    {
        return Some("a path into the planning folder");
    }
    if line.contains(concat!("fact ", "change")) {
        return Some("a spec change note");
    }
    if has_bare_section_number(line) {
        return Some("a bare section number");
    }
    if has_named_decision(line) {
        return Some("a named decision");
    }
    None
}

/// What word `i` of the line points at, if anything.
fn word_finding(line: &str, ws: &[Word<'_>], i: usize) -> Option<&'static str> {
    let w = &ws[i];
    let prev = i.checked_sub(1).and_then(|p| ws.get(p));
    let next = ws.get(i + 1);
    // An identifier lowercases its words, so a lowercase decision number inside a snake_case name
    // is still one; so is one joined by `-` in a kebab-case name (a test's scratch folder).
    let is_snake_part = matches!(w.byte_before(line), Some(b'_' | b'-'))
        || matches!(w.byte_after(line), Some(b'_' | b'-'));
    // Words split at `_` too, so a snake_case name gets the checks prose gets after a space.
    let is_spaced = matches!(w.byte_after(line), Some(b' ' | b'_'));
    if (is_numbered(w.text, b"P", DECISION_DIGITS_MAX)
        || (is_snake_part && is_numbered(w.text, b"p", DECISION_DIGITS_MAX)))
        && !is_exempt_p_token(w.text)
    {
        return Some("a decision number");
    }
    if is_lettered_section(w.text)
        && (["all", "per", "see"].iter().any(|t| is_word(prev, t))
            || ["asks", "says"].iter().any(|t| is_word(next, t)))
    {
        return Some("a lettered section number");
    }
    // `"D3"` (a test name) and `{d:D4}` (a .NET format) are values, not items.
    let is_quoted =
        w.byte_before(line) == Some(b'"') && matches!(w.byte_after(line), Some(b'"' | b'\\'));
    let is_format = w.byte_before(line) == Some(b':');
    if (is_numbered(w.text, ITEM_LETTERS, ITEM_DIGITS_MAX)
        || (is_snake_part && is_numbered(w.text, ITEM_LETTERS_LOWER, ITEM_DIGITS_MAX)))
        && !is_quoted
        && !is_format
    {
        return Some("a gap, decision or spec item number");
    }
    // SQLite's `EXPLAIN QUERY PLAN` is the one place the word is code.
    let is_sql = is_word(prev, "query");
    if w.text == concat!("DES", "IGN") || (w.text == concat!("PL", "AN") && !is_sql) {
        return Some("a planning file name");
    }
    if w.text.contains(concat!("Owner", "Review")) {
        return Some("an owner review name");
    }
    if let Some(what) = keyword_finding(line, ws, i, is_spaced) {
        return Some(what);
    }
    // A bare review, milestone or question item number in parentheses.
    let is_opened = w.byte_before(line) == Some(b'(');
    let is_closed = matches!(w.byte_after(line), Some(b')' | b',' | b';'));
    if is_opened && is_closed && is_numbered(w.text, BARE_ITEM_LETTERS, ITEM_DIGITS_MAX) {
        return Some("a review or milestone item");
    }
    // Review item numbers paired with a slash.
    if is_numbered(w.text, PAIR_LETTERS, PAIR_DIGITS_MAX)
        && w.byte_after(line) == Some(b'/')
        && next.is_some_and(|n| {
            is_numbered(n.text, PAIR_LETTERS, PAIR_DIGITS_MAX) && n.start == w.end() + 1
        })
    {
        return Some("a review item pair");
    }
    None
}

/// What on this line points into the planning folder, if anything.
fn line_finding(line: &str) -> Option<&'static str> {
    if let Some(what) = shape_finding(line) {
        return Some(what);
    }
    let ws = words(line);
    (0..ws.len()).find_map(|i| word_finding(line, &ws, i))
}

/// Every forbidden reference of one file, or nothing for an exempt file.
pub fn scan(path: &str, text: &str) -> Vec<Finding> {
    if is_exempt(path) {
        return Vec::new();
    }
    text.lines()
        .enumerate()
        .filter_map(|(i, line)| line_finding(line).map(|what| Finding { line: i + 1, what }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Finding, PLANNING_DIR, SECTION_SIGN, scan};

    fn flagged(line: &str) -> bool {
        !scan("src/lib.rs", line).is_empty()
    }

    /// The one finding a one-line text gives.
    fn found(what: &'static str) -> Vec<Finding> {
        vec![Finding { line: 1, what }]
    }

    /// The fixtures carry a `~` inside each forbidden token, removed before the scan, so this file
    /// passes its own rule.
    fn unmasked(line: &str) -> String {
        line.replace('~', "")
    }

    /// Lines each pointer detector must flag, with what it reports.
    const MASKED: &[(&str, &str)] = &[
        ("// Kept for later (P~612).", "a decision number"),
        ("/// See DES~IGN.", "a planning file name"),
        ("# PL~AN 0.5 says so", "a planning file name"),
        (
            "// read do~cs/specs/0.9.md",
            "a path into the planning folder",
        ),
        (
            "// as do~cs/DES~IGN.md says",
            "a path into the planning folder",
        ),
        ("// as G~42 intends", "a gap, decision or spec item number"),
        (
            "# The local gate (D~16): green first.",
            "a gap, decision or spec item number",
        ),
        (
            "// S~19: a batch over the cap is dropped",
            "a gap, decision or spec item number",
        ),
        ("// the drop rules (rev~iew A~3/B~5)", "a review pointer"),
        ("// the drop rules (A~3/B~5)", "a review item pair"),
        ("// rev~iew B8 asked for it", "a review pointer"),
        ("// Deep rev~iew 0.6: the bound holds", "a review pointer"),
        ("// Owner rev~iew 0.7: reveal", "a review pointer"),
        ("// found by the gap rev~iew", "a review pointer"),
        (
            "// Fails, never skips (owner Q~6).",
            "an owner decision pointer",
        ),
        (
            "// one test in a fixed order (B~3).",
            "a review or milestone item",
        ),
        (
            "# conventional commits (M~2).",
            "a review or milestone item",
        ),
        (
            "// see do~cs/research/matchers.md",
            "a path into the planning folder",
        ),
        ("// the window (ow~ner, 0.7)", "an owner decision pointer"),
        ("// mandated by the 0.2 sp~ec", "a spec pointer"),
        ("// over the sp~ec's 30 us ceiling", "a spec pointer"),
        ("// sp~ec 0.8 says Primary", "a spec pointer"),
        ("// the second fix ro~und", "a review-round pointer"),
        ("struct Owner~ReviewTests {}", "an owner review name"),
        (
            "fn scenario_names_are_the_sp~ec_list() {}",
            "a spec pointer",
        ),
        ("// the record format (3~.4).", "a bare section number"),
        (
            "// skipped in both phases (2~.2, 2.3).",
            "a bare section number",
        ),
        (
            "// gained a key in 0.5.1 (fact ch~ange).",
            "a spec change note",
        ),
        (
            "/// The app saw a copy (8~b \"copy\"). The bytes are lent for the call only.",
            "a bare section number",
        ),
        ("/// never on disk (9~b.3).", "a bare section number"),
        (
            "// one gathering is all 5~a asks for.",
            "a lettered section number",
        ),
        ("fn the_fts_probes_of_sp~ec_0_5_hold() {}", "a spec pointer"),
        ("fn a_flush_times_out_as_p~94() {}", "a decision number"),
        (
            "fn the_cap_holds_as_g~42_says() {}",
            "a gap, decision or spec item number",
        ),
        (
            "    let dir = temp_dir(\"p~88-clear\");",
            "a decision number",
        ),
        (
            "    let (data, t) = tree(\"g~60-learning\");",
            "a gap, decision or spec item number",
        ),
        (
            "    let dir = temp_dir(\"clear-p~88\");",
            "a decision number",
        ),
        ("fn rev~iew_0_7_reveal() {}", "a review pointer"),
        (
            "# measured in 0.5.1 (ow~ner option 1): the local baselines",
            "an owner decision pointer",
        ),
        (
            "//! The calculator (pre-run deci~sion): our own small parser",
            "a named decision",
        ),
    ];

    #[test]
    fn pointers_into_the_planning_folder_fail() {
        for &(line, what) in MASKED {
            let line = unmasked(line);
            assert_eq!(scan("src/lib.rs", &line), found(what), "{line}");
        }
        assert_eq!(
            scan(
                "src/lib.rs",
                &format!("// The rule ({SECTION_SIGN}7.2) holds.")
            ),
            found("a section sign")
        );
    }

    #[test]
    fn ordinary_code_and_prose_pass() {
        let cases = [
            "var spec = EventTypeSpec(eventClass: 1)",
            "let spec = section.get(\"synthetic\");",
            "review = true",
            "\"review\": true,",
            "if scenario.review { \" (review)\" } else { \"\" }",
            "(tableView.makeView(withIdentifier: id, owner: nil))",
            "/// The owner, or nil when it cannot be read.",
            "// `x` is C3 97 and the sign is C3 B7.",
            "# The header compiles as C11 and C2x.",
            "/// No Mac key has the code (F21-F24, Insert).",
            "let up = \"\\u{F700}\"",
            "path = \"Presentations/quarterly-review.key\"",
            "typed = \"please send the review tomorrow\"",
            "/// Takes ownership of a native error object.",
            "    \"design\", \"spec\", \"readme\",",
            "version = \"0.9.12+spec-1.1.0\"",
            "// Bridge v1 is frozen since 0.8.",
            "// a p95 of 60 ms",
            "assert_eq!(x, Some(2.5));",
            "// costs about 1.5 times the old one (measured).",
            "let v = evaluate(&budget(100.0), &map(101.0));",
            "let _ = view.resolve(\"/r/docs/sub/deep.md\");",
            "/// /r with docs/{a.txt, sub/{deep.md}}",
            "sync(&p, &[app(\"d\", \"D2\")]);",
            "var dir = Path.Combine(Root, $\"d{d:D4}\");",
            "Some(owner) if owner == key => return Ok(false),",
            ".prepare(&format!(\"EXPLAIN QUERY PLAN {FTS_EACH}\"))",
            "{\"name\": \"bad.review_number\", \"review\": 1}",
            "# cases marked review = true wait for owner review.",
            "/// The one-line swap: changing the default matcher is an owner decision.",
            "let esc = 0x1b;",
            "let eps = 1e-9;",
            "let tol = (1e-9);",
            "let esc = \"\\u{1b}\";",
            "Assert.Equal(1u, FlashCore.AbiVersion());",
            "foreach (var (size, want) in new[] { (47u, Invalid), (48u + 64, \"ok\") })",
            "\"phase first_ms=1 p95_ms=\\(fmt(p95)) max_ms=2\"",
            "let median_p95 = warm[0];",
            "let dir = temp_dir(\"p95-warm\");",
            "let flags = \"--d-x\";",
            "// a parse of the 4k input (4k), cold",
            "// waits up to 30 s (30s) for the load",
            "// rejects out of spec input",
            "fn review_number_must_be_a_bool() {}",
        ];
        for line in cases {
            assert!(!flagged(line), "flagged: {line}");
        }
    }

    #[test]
    fn exempt_files_are_not_read() {
        let bad = unmasked("ok\n// (P~612)\n");
        assert_eq!(
            scan(&unmasked(&format!("{PLANNING_DIR}PL~AN.md")), &bad),
            Vec::new()
        );
        assert_eq!(scan("DEVELOPMENT.md", &bad), Vec::new());
        assert_eq!(scan("core/Cargo.lock", &bad), Vec::new());
        assert_eq!(scan(".gitignore", &format!("{PLANNING_DIR}\n")), Vec::new());
    }

    #[test]
    fn a_finding_carries_its_line_number() {
        let bad = unmasked("ok\n// (P~612)\n");
        assert_eq!(
            scan("core/src/lib.rs", &bad),
            vec![Finding {
                line: 2,
                what: "a decision number"
            }]
        );
    }
}
