//! Pure-Rust linear-time Thompson NFA bytecode compiler and `PikeVM` matcher.
//!
//! Guarantees O(pattern * input) matching time with bounded states and zero backtracking, making
//! catastrophic backtracking (`ReDoS`) impossible without any external crate dependency.

use super::regex_parse::{Anchor, Ast, CharMatcher, parse_pattern};
pub use super::regex_parse::{
    MAX_CAPTURES, MAX_PATTERN_BYTES, RegexError, RegexFlags, RegexMatch, parse_regex_literal,
};

/// Maximum accepted sample text byte length.
pub const MAX_SAMPLE_BYTES: usize = 16 * 1024;
/// Maximum NFA bytecode instruction count per compiled pattern.
const MAX_NFA_STATES: usize = 512;
/// Maximum compiler AST/emitter steps to bound compile time on nested empty repeats.
const MAX_EMIT_STEPS: usize = 2048;
/// Maximum number of matches returned for global matching.
pub const MAX_MATCHES: usize = 100;

/// Total capture slot pairs: group 0 (whole match) plus up to [`MAX_CAPTURES`] groups.
const NUM_SLOTS: usize = (1 + MAX_CAPTURES) * 2;

#[derive(Debug, Clone)]
enum Inst {
    Match,
    Char(CharMatcher),
    Split(usize, usize),
    Jump(usize),
    Save(usize),
    Assert(Anchor),
}

/// Compiled Thompson NFA bytecode ready for linear-time execution.
#[derive(Debug, Clone)]
pub struct CompiledRegex {
    insts: Vec<Inst>,
    flags: RegexFlags,
    capture_count: usize,
}

impl CompiledRegex {
    /// Compiles `pattern` with `flags` into bounded NFA instructions.
    pub fn compile(pattern: &str, flags: RegexFlags) -> Result<Self, RegexError> {
        let (ast, captures) = parse_pattern(pattern, flags)?;

        // Prefix: lazy `.*?` unanchored search loop:
        // 0: Split(3, 1), 1: Char(Any { dot_all: true }), 2: Jump(0), 3: Save(0), <ast>, Save(1), Match
        let mut insts = vec![
            Inst::Split(3, 1),
            Inst::Char(CharMatcher::Any { dot_all: true }),
            Inst::Jump(0),
            Inst::Save(0),
        ];
        let mut emit_steps = 0_usize;
        emit_ast(&ast, &mut insts, &mut emit_steps)?;
        insts.push(Inst::Save(1));
        insts.push(Inst::Match);
        if insts.len() > MAX_NFA_STATES {
            return Err(RegexError {
                pos: 0,
                message: format!("compiled pattern exceeds state cap ({MAX_NFA_STATES})"),
            });
        }
        Ok(Self {
            insts,
            flags,
            capture_count: captures,
        })
    }

    /// Number of capturing groups (`$1..=$N`).
    #[must_use]
    pub fn capture_count(&self) -> usize {
        self.capture_count
    }

    /// Runs the compiled regex against `sample` according to its flags.
    #[must_use]
    pub fn find_matches(&self, sample: &str) -> Vec<RegexMatch> {
        let capped = if sample.len() > MAX_SAMPLE_BYTES {
            let mut cut = MAX_SAMPLE_BYTES;
            while cut > 0 && !sample.is_char_boundary(cut) {
                cut -= 1;
            }
            &sample[..cut]
        } else {
            sample
        };
        let chars: Vec<(usize, char)> = capped.char_indices().collect();
        let mut out = Vec::new();
        let mut cursor = 0_usize;
        while cursor <= chars.len() && out.len() < MAX_MATCHES {
            let Some(slots) = self.pike_find(capped, &chars, cursor) else {
                break;
            };
            let start = slots[0].unwrap_or(capped.len());
            let end = slots[1].unwrap_or(start);
            let mut groups = Vec::with_capacity(self.capture_count);
            for g in 1..=self.capture_count {
                let s = slots[g * 2];
                let e = slots[g * 2 + 1];
                let text = match (s, e) {
                    (Some(a), Some(b)) if a <= b && b <= capped.len() => {
                        Some(capped[a..b].to_owned())
                    }
                    _ => None,
                };
                groups.push(text);
            }
            out.push(RegexMatch { start, end, groups });
            if !self.flags.global() {
                break;
            }
            let next_char_idx = if end == start {
                char_index_for_byte(&chars, capped.len(), end) + 1
            } else {
                char_index_for_byte(&chars, capped.len(), end)
            };
            cursor = next_char_idx.max(cursor + 1);
        }
        out
    }

    fn pike_find(
        &self,
        haystack: &str,
        chars: &[(usize, char)],
        start_char_idx: usize,
    ) -> Option<[Option<usize>; NUM_SLOTS]> {
        let mut clist = ThreadList::new(self.insts.len());
        let mut nlist = ThreadList::new(self.insts.len());
        let mut best: Option<[Option<usize>; NUM_SLOTS]> = None;

        let start_byte = byte_at(chars, haystack.len(), start_char_idx);
        let init_slots = [None; NUM_SLOTS];
        self.add_thread(
            &mut clist,
            0,
            &init_slots,
            start_char_idx,
            start_byte,
            chars,
            true,
        );

        let mut step_idx = start_char_idx;
        while step_idx <= chars.len() {
            if clist.threads.is_empty() {
                break;
            }
            let ch_opt = chars.get(step_idx).map(|&(_, c)| c);
            let next_byte = byte_at(chars, haystack.len(), step_idx + 1);

            for thread in &clist.threads {
                let pc = thread.pc;
                let slots = thread.slots;
                match &self.insts[pc] {
                    Inst::Match => {
                        best = Some(slots);
                        // Stop expanding lower-priority threads at this step (greedy sibling
                        // threads before `Match` already appended to `nlist`).
                        break;
                    }
                    Inst::Char(matcher) => {
                        if let Some(ch) = ch_opt
                            && matcher.matches(ch, self.flags.case_insensitive())
                        {
                            // Once any match started (best.is_some()), disable pc=0 unanchored spawning.
                            self.add_thread(
                                &mut nlist,
                                pc + 1,
                                &slots,
                                step_idx + 1,
                                next_byte,
                                chars,
                                best.is_none(),
                            );
                        }
                    }
                    _ => {}
                }
            }
            std::mem::swap(&mut clist, &mut nlist);
            nlist.clear();
            if ch_opt.is_none() {
                break;
            }
            step_idx += 1;
        }
        best
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Thompson NFA epsilon closure needs instruction list, thread slots, and input cursor"
    )]
    fn add_thread(
        &self,
        list: &mut ThreadList,
        pc: usize,
        slots: &[Option<usize>; NUM_SLOTS],
        char_idx: usize,
        byte_idx: usize,
        chars: &[(usize, char)],
        allow_unanchored_spawn: bool,
    ) {
        list.stack.clear();
        list.stack.push((pc, *slots));
        while let Some((cur_pc, mut cur_slots)) = list.stack.pop() {
            if !allow_unanchored_spawn && cur_pc == 0 {
                continue;
            }
            if list.seen[cur_pc] == list.generation {
                continue;
            }
            list.seen[cur_pc] = list.generation;
            match &self.insts[cur_pc] {
                Inst::Jump(target) => {
                    list.stack.push((*target, cur_slots));
                }
                Inst::Split(a, b) => {
                    list.stack.push((*b, cur_slots));
                    list.stack.push((*a, cur_slots));
                }
                Inst::Save(slot) => {
                    if *slot < cur_slots.len() {
                        cur_slots[*slot] = Some(byte_idx);
                    }
                    list.stack.push((cur_pc + 1, cur_slots));
                }
                Inst::Assert(anchor) => {
                    if check_anchor(*anchor, chars, char_idx, self.flags.multiline()) {
                        list.stack.push((cur_pc + 1, cur_slots));
                    }
                }
                Inst::Char(_) | Inst::Match => {
                    list.threads.push(Thread {
                        pc: cur_pc,
                        slots: cur_slots,
                    });
                }
            }
        }
    }
}

struct Thread {
    pc: usize,
    slots: [Option<usize>; NUM_SLOTS],
}

struct ThreadList {
    threads: Vec<Thread>,
    seen: Vec<u32>,
    generation: u32,
    stack: Vec<(usize, [Option<usize>; NUM_SLOTS])>,
}

impl ThreadList {
    fn new(n_insts: usize) -> Self {
        Self {
            threads: Vec::with_capacity(n_insts.min(64)),
            seen: vec![0; n_insts],
            generation: 1,
            stack: Vec::with_capacity(16),
        }
    }

    fn clear(&mut self) {
        self.threads.clear();
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.seen.fill(0);
            self.generation = 1;
        }
    }
}

fn byte_at(chars: &[(usize, char)], total_len: usize, char_idx: usize) -> usize {
    chars.get(char_idx).map_or(total_len, |&(b, _)| b)
}

fn char_index_for_byte(chars: &[(usize, char)], total_len: usize, byte_offset: usize) -> usize {
    if byte_offset >= total_len {
        return chars.len();
    }
    chars.partition_point(|&(b, _)| b < byte_offset)
}

fn is_word_char(ch: Option<char>) -> bool {
    ch.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn check_anchor(anchor: Anchor, chars: &[(usize, char)], char_idx: usize, multiline: bool) -> bool {
    let prev = char_idx
        .checked_sub(1)
        .and_then(|i| chars.get(i))
        .map(|&(_, c)| c);
    let next = chars.get(char_idx).map(|&(_, c)| c);
    match anchor {
        Anchor::Start => prev.is_none() || (multiline && prev == Some('\n')),
        Anchor::End => next.is_none() || (multiline && next == Some('\n')),
        Anchor::WordBoundary => is_word_char(prev) != is_word_char(next),
        Anchor::NonWordBoundary => is_word_char(prev) == is_word_char(next),
    }
}

fn bump_emit_step(emit_steps: &mut usize, insts: &[Inst]) -> Result<(), RegexError> {
    *emit_steps += 1;
    if *emit_steps > MAX_EMIT_STEPS {
        return Err(RegexError {
            pos: 0,
            message: format!("compiled pattern exceeds emit budget ({MAX_EMIT_STEPS})"),
        });
    }
    if insts.len() > MAX_NFA_STATES {
        return Err(RegexError {
            pos: 0,
            message: format!("compiled pattern exceeds state cap ({MAX_NFA_STATES})"),
        });
    }
    Ok(())
}

fn emit_ast(ast: &Ast, insts: &mut Vec<Inst>, emit_steps: &mut usize) -> Result<(), RegexError> {
    bump_emit_step(emit_steps, insts)?;
    match ast {
        Ast::Empty => Ok(()),
        Ast::Atom(m) => {
            insts.push(Inst::Char(m.clone()));
            Ok(())
        }
        Ast::Anchor(a) => {
            insts.push(Inst::Assert(*a));
            Ok(())
        }
        Ast::Concat(items) => {
            for item in items {
                emit_ast(item, insts, emit_steps)?;
            }
            Ok(())
        }
        Ast::Group { index, inner } => {
            if let Some(group) = index {
                insts.push(Inst::Save(group * 2));
                emit_ast(inner, insts, emit_steps)?;
                insts.push(Inst::Save(group * 2 + 1));
                Ok(())
            } else {
                emit_ast(inner, insts, emit_steps)
            }
        }
        Ast::Alt(branches) => emit_alt(branches, insts, emit_steps),
        Ast::Repeat {
            inner,
            min,
            max,
            greedy,
        } => emit_repeat(inner, *min, *max, *greedy, insts, emit_steps),
    }
}

fn emit_alt(
    branches: &[Ast],
    insts: &mut Vec<Inst>,
    emit_steps: &mut usize,
) -> Result<(), RegexError> {
    if branches.is_empty() {
        return Ok(());
    }
    if branches.len() == 1 {
        return emit_ast(&branches[0], insts, emit_steps);
    }
    let mut patches = Vec::with_capacity(branches.len() - 1);
    for branch in &branches[..branches.len() - 1] {
        bump_emit_step(emit_steps, insts)?;
        let split_idx = insts.len();
        insts.push(Inst::Split(0, 0));
        let left_start = insts.len();
        emit_ast(branch, insts, emit_steps)?;
        let jump_idx = insts.len();
        insts.push(Inst::Jump(0));
        let right_start = insts.len();
        insts[split_idx] = Inst::Split(left_start, right_start);
        patches.push(jump_idx);
    }
    emit_ast(&branches[branches.len() - 1], insts, emit_steps)?;
    let end = insts.len();
    for jump_idx in patches {
        insts[jump_idx] = Inst::Jump(end);
    }
    Ok(())
}

fn emit_repeat(
    inner: &Ast,
    min: usize,
    max: Option<usize>,
    greedy: bool,
    insts: &mut Vec<Inst>,
    emit_steps: &mut usize,
) -> Result<(), RegexError> {
    bump_emit_step(emit_steps, insts)?;
    for _ in 0..min {
        emit_ast(inner, insts, emit_steps)?;
    }
    match max {
        None => {
            let split_idx = insts.len();
            insts.push(Inst::Split(0, 0));
            let body_start = insts.len();
            emit_ast(inner, insts, emit_steps)?;
            insts.push(Inst::Jump(split_idx));
            let after = insts.len();
            insts[split_idx] = if greedy {
                Inst::Split(body_start, after)
            } else {
                Inst::Split(after, body_start)
            };
        }
        Some(upper) => {
            let opt_count = upper.saturating_sub(min);
            for _ in 0..opt_count {
                bump_emit_step(emit_steps, insts)?;
                let split_idx = insts.len();
                insts.push(Inst::Split(0, 0));
                let body_start = insts.len();
                emit_ast(inner, insts, emit_steps)?;
                let after = insts.len();
                insts[split_idx] = if greedy {
                    Inst::Split(body_start, after)
                } else {
                    Inst::Split(after, body_start)
                };
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_parse_captures_and_global_flags() {
        let (pat, flags, sample) =
            parse_regex_literal(r"/([a-z]+)-(\d+)/gi item-42 foo-99").unwrap();
        assert_eq!(pat, r"([a-z]+)-(\d+)");
        assert!(flags.global() && flags.case_insensitive());
        assert_eq!(sample, "item-42 foo-99");

        let re = CompiledRegex::compile(pat, flags).unwrap();
        let matches = re.find_matches(sample);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].start, 0);
        assert_eq!(matches[0].end, 7);
        assert_eq!(
            matches[0].groups,
            vec![Some("item".to_owned()), Some("42".to_owned())]
        );
        assert_eq!(matches[1].start, 8);
        assert_eq!(matches[1].end, 14);
        assert_eq!(
            matches[1].groups,
            vec![Some("foo".to_owned()), Some("99".to_owned())]
        );
    }

    #[test]
    fn redos_pattern_finishes_in_linear_time() {
        let re = CompiledRegex::compile("(a+)+$", RegexFlags::default()).unwrap();
        let adversarial = format!("{}!", "a".repeat(50));
        let matches = re.find_matches(&adversarial);
        assert_eq!(matches, []);
    }

    #[test]
    fn invalid_patterns_report_error_position() {
        let err = CompiledRegex::compile("abc([0-9", RegexFlags::default()).unwrap_err();
        assert!(err.pos >= 4, "{err:?}");
        assert!(parse_regex_literal("/abc/z hello").is_err());
        assert!(parse_regex_literal("/unclosed").is_err());
    }

    #[test]
    fn rejects_chained_quantifiers_and_bounds_nested_empty_repeats() {
        assert!(CompiledRegex::compile("a+*", RegexFlags::default()).is_err());
        assert!(CompiledRegex::compile("a{2}{3}", RegexFlags::default()).is_err());
        assert!(CompiledRegex::compile("(?:){32}{32}", RegexFlags::default()).is_err());
        let nested = "(((?:){32}){32}){32}";
        let err = CompiledRegex::compile(nested, RegexFlags::default()).unwrap_err();
        assert!(err.message.contains("emit budget"), "{err:?}");
    }

    #[test]
    fn global_zero_width_boundary_does_not_duplicate_trailing_match() {
        let (pat, flags, sample) = parse_regex_literal(r"/\b/g hello").unwrap();
        let re = CompiledRegex::compile(pat, flags).unwrap();
        let matches = re.find_matches(sample);
        let spans: Vec<(usize, usize)> = matches.iter().map(|m| (m.start, m.end)).collect();
        assert_eq!(spans, [(0, 0), (5, 5)]);
    }

    #[test]
    fn wide_alternation_runs_iteratively_on_small_thread_stack() {
        let mut insts = vec![
            Inst::Split(3, 1),
            Inst::Char(CharMatcher::Any { dot_all: true }),
            Inst::Jump(0),
            Inst::Save(0),
        ];
        // Build 255 alternation branches chaining down to a final literal 'x'.
        for _ in 0..254 {
            let split_idx = insts.len();
            let left = split_idx + 1;
            let right = split_idx + 3;
            insts.push(Inst::Split(left, right));
            insts.push(Inst::Char(CharMatcher::Literal('z')));
            insts.push(Inst::Jump(4 + 254 * 3 + 1));
        }
        insts.push(Inst::Char(CharMatcher::Literal('x')));
        insts.push(Inst::Save(1));
        insts.push(Inst::Match);
        let re = CompiledRegex {
            insts,
            flags: RegexFlags::default(),
            capture_count: 0,
        };
        let handle = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || re.find_matches("x"))
            .unwrap();
        let matches = handle.join().unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!((matches[0].start, matches[0].end), (0, 1));
    }
}
