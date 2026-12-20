//! Tier 1 zero-touch phonetic correction, Turkish suffix preservation, and N-best segment recovery
//! for bilingual Turkish + English technical dictation.
//!
//! Spoken text is never logged.

use std::collections::BTreeMap;

use super::styling::DictationStyle;
use super::vocabulary::{
    DEFAULT_VOCABULARY, fold_with_spans, folded_byte_for_orig, is_turkish_locale,
    is_unicode_word_char, replace_term_span_ci, turkish_fold,
};

/// Turkish inflectional suffixes preserved cleanly with an apostrophe after foreign/tech stems.
const TURKISH_SUFFIXES: &[&str] = &[
    "lerden",
    "lardan",
    "lerimiz",
    "larımız",
    "leriniz",
    "larınız",
    "lerinin",
    "larının",
    "lerini",
    "larını",
    "lerde",
    "larda",
    "lere",
    "lara",
    "leri",
    "ları",
    "ler",
    "lar",
    "imiz",
    "ımız",
    "unuz",
    "ünüz",
    "iniz",
    "ınız",
    "inden",
    "ından",
    "undan",
    "ünden",
    "den",
    "dan",
    "ten",
    "tan",
    "nin",
    "nın",
    "nun",
    "nün",
    "yle",
    "yla",
    "yu",
    "yü",
    "yı",
    "yi",
    "ya",
    "ye",
    "de",
    "da",
    "te",
    "ta",
    "in",
    "ın",
    "un",
    "ün",
    "le",
    "la",
    "i",
    "ı",
    "u",
    "ü",
    "e",
    "a",
];

/// Longer-form verb suffixes for `"keşle*"` -> `"cache'le*"` stems.
const CACHE_VERB_FORMS: &[(&str, &str)] = &[
    ("keşlemeden", "cache'lemeden"),
    ("keşlenmiyor", "cache'lenmiyor"),
    ("keşleniyor", "cache'leniyor"),
    ("keşliyorum", "cache'liyorum"),
    ("keşliyoruz", "cache'liyoruz"),
    ("keşlenmiş", "cache'lenmiş"),
    ("keşlemek", "cache'lemek"),
    ("keşleme", "cache'leme"),
    ("keşlendi", "cache'lendi"),
    ("keşliyor", "cache'liyor"),
    ("keşledim", "cache'ledim"),
    ("keşledik", "cache'ledik"),
    ("keşleriz", "cache'leriz"),
    ("keşlenir", "cache'lenir"),
    ("keşler", "cache'ler"),
    ("keşle", "cache'le"),
];

/// Unconditional phonetic mappings for unmistakable tech mishearings (longest matched first).
const UNCONDITIONAL_RULES: &[(&str, &str, bool)] = &[
    ("en cin iks", "Nginx", true),
    ("en cin x", "Nginx", true),
    ("engin iks", "Nginx", true),
    ("engin x", "Nginx", true),
    ("en jinx", "Nginx", true),
    ("engine x", "Nginx", true),
    ("en cinks", "Nginx", true),
    ("enciniks", "Nginx", true),
    ("encinix", "Nginx", true),
    ("enjiniks", "Nginx", true),
    ("enginx", "Nginx", true),
    ("ngnix", "Nginx", true),
    ("heyç ti ti pi", "HTTP", false),
    ("kübernetis", "Kubernetes", true),
    ("kubernetis", "Kubernetes", true),
    ("kloıdfler", "Cloudflare", true),
    ("klaudfler", "Cloudflare", true),
    ("kloudfler", "Cloudflare", true),
    ("teylskeyl", "Tailscale", true),
    ("esküelayt", "SQLite", true),
    ("eskülayt", "SQLite", true),
    ("eskuvel", "SQL", true),
    ("grafküel", "GraphQL", true),
    ("vebsoket", "WebSocket", true),
    ("midılveyır", "middleware", true),
    ("maygreyşın", "migration", true),
    ("taypsıkript", "TypeScript", true),
    ("cavaskript", "JavaScript", true),
    ("lokalhost", "localhost", true),
    ("endpoynt", "endpoint", true),
    ("vörktri", "worktree", true),
    ("hotfiks", "hotfix", true),
    ("rolbek", "rollback", true),
    ("vebhuk", "webhook", true),
    ("ribeys", "rebase", true),
    ("peylod", "payload", true),
    ("proksi", "proxy", true),
    ("dokır", "Docker", true),
    ("githab", "GitHub", true),
    ("ceyson", "JSON", true),
    ("yamıl", "YAML", true),
    ("tomıl", "TOML", true),
    ("paytın", "Python", true),
    ("redıs", "Redis", true),
    ("leyır", "Layer", false),
    ("leyer", "Layer", false),
    ("layır", "Layer", false),
    ("o ot", "OAuth", false),
];

/// Context-gated collocations for ambiguous words like `"kaş"` so everyday Turkish stays safe.
const KAS_COLLOCATIONS: &[(&str, &str)] = &[
    ("kaşı temizle", "cache'i temizle"),
    ("kaş temizle", "cache temizle"),
    ("kaş katmanı", "cache katmanı"),
    ("kaş invalidation", "cache invalidation"),
    ("kaş miss", "cache miss"),
    ("kaş hit", "cache hit"),
    ("redis kaş", "Redis cache"),
    ("nginx kaş", "Nginx cache"),
    ("cdn kaş", "CDN cache"),
    ("browser kaş", "browser cache"),
];

/// Context-gated single-word phonetic fixes applied only in Code style or tech context.
const TECH_CONTEXT_RULES: &[(&str, &str, bool)] = &[
    ("keş", "cache", true),
    ("bag", "bug", true),
    ("dif", "diff", true),
    ("bild", "build", true),
    ("tred", "thread", true),
    ("stek", "stack", true),
];

/// Context-gated TR+EN technical collocations observed in real dictation sessions; applied only
/// when speaking Turkish in a technical context so everyday Turkish stays untouched.
const TECH_COLLOCATION_RULES: &[(&str, &str)] = &[
    ("post chris quel", "PostgreSQL"),
    ("pos quel", "PostgreSQL"),
    ("ler want", "Layer 1"),
    ("ehir van", "Layer 1"),
    ("ler iki", "Layer 2"),
    ("check atmanı", "cache katmanı"),
    ("cacıye katmanı", "cache katmanı"),
    ("beklen sistem", "backend sistem"),
];

/// Keywords signalling the sentence is about software or infrastructure.
const TECH_SIGNALS: &[&str] = &[
    "nginx",
    "redis",
    "docker",
    "kubernetes",
    "tailscale",
    "cloudflare",
    "api",
    "apis",
    "server",
    "sunucu",
    "proxy",
    "layer",
    "endpoint",
    "build",
    "branch",
    "commit",
    "repo",
    "merge",
    "deploy",
    "config",
    "timeout",
    "log",
    "logs",
    "database",
    "veritabanı",
    "sql",
    "sqlite",
    "postgres",
    "postgresql",
    "graphql",
    "grpc",
    "http",
    "https",
    "ssh",
    "dns",
    "ssl",
    "tls",
    "mtls",
    "cdn",
    "memory",
    "ram",
    "cpu",
    "katman",
    "temizle",
    "temizlenmiyor",
    "invalidation",
    "miss",
    "hit",
    "header",
    "token",
    "webhook",
    "backend",
    "frontend",
    "prod",
    "staging",
    "worktree",
    "rebase",
    "hotfix",
    "rollback",
    "payload",
    "middleware",
    "localhost",
    "cache",
    "migration",
    "yaml",
    "toml",
    "json",
    "github",
    "websocket",
    "xcode",
    "swift",
    "rust",
    "wasm",
];

const NUMBER_WORDS: &[(&str, &str)] = &[
    ("bir", "1"),
    ("iki", "2"),
    ("üç", "3"),
    ("dört", "4"),
    ("beş", "5"),
    ("altı", "6"),
    ("yedi", "7"),
];

fn fold_term(s: &str, is_turkish: bool) -> String {
    turkish_fold(s, is_turkish && !s.is_ascii())
}

/// Recovers technical terms from speech recognizer N-best segment alternatives when the top
/// hypothesis missed a known vocabulary term.
#[must_use]
pub fn recover_from_alternatives(
    text: &str,
    alternatives: &[Vec<String>],
    known_terms: &[String],
    is_turkish: bool,
) -> String {
    if text.is_empty() || alternatives.is_empty() || known_terms.is_empty() {
        return text.to_owned();
    }
    let mut lookup: BTreeMap<String, &str> = BTreeMap::new();
    for term in known_terms {
        let trimmed = term.trim();
        if !trimmed.is_empty() {
            lookup
                .entry(fold_term(trimmed, is_turkish))
                .or_insert(trimmed);
        }
    }
    let mut out = text.to_owned();
    for group in alternatives {
        let Some(top_raw) = group.first() else {
            continue;
        };
        let top = top_raw.trim();
        if top.chars().count() < 2 {
            continue;
        }
        let top_folded = fold_term(top, is_turkish);
        if lookup.contains_key(&top_folded) {
            continue;
        }
        for alt_raw in group.iter().skip(1) {
            let alt_folded = fold_term(alt_raw.trim(), is_turkish);
            if let Some(&canonical) = lookup.get(&alt_folded) {
                out = replace_term_span_ci(&out, top, canonical, is_turkish);
                break;
            }
        }
    }
    out
}

/// Applies custom `heard -> replacement` rules, unconditional TR/EN dev phonetic rules,
/// context-gated ambiguous corrections, and `Layer <digit>` normalization.
#[must_use]
pub fn apply_phonetics_and_replacements(
    text: &str,
    style: DictationStyle,
    language: &str,
    context_terms: &[String],
    custom_replacements: &BTreeMap<String, String>,
) -> String {
    if text.is_empty() {
        return String::new();
    }
    let is_tr = is_turkish_locale(language) || has_turkish_letters(text);
    let mut out = text.to_owned();

    // 1. User custom replacements first (longest key first, preserving Turkish suffixes).
    if !custom_replacements.is_empty() {
        let mut pairs: Vec<(&str, &str)> = custom_replacements
            .iter()
            .filter_map(|(k, v)| {
                let kt = k.trim();
                let vt = v.trim();
                if kt.is_empty() || vt.is_empty() {
                    None
                } else {
                    Some((kt, vt))
                }
            })
            .collect();
        pairs.sort_by_key(|(k, _)| std::cmp::Reverse(k.chars().count()));
        for (heard, target) in pairs {
            out = replace_with_turkish_suffix(&out, heard, target, is_tr);
        }
    }

    // 2. Verb stems like "keşle" / "keşlenmiyor" -> "cache'le" / "cache'lenmiyor".
    for &(heard, target) in CACHE_VERB_FORMS {
        out = replace_term_span_ci(&out, heard, target, is_tr);
    }

    // 3. Unconditional dev/networking phonetic fixes.
    for &(heard, target, with_suffix) in UNCONDITIONAL_RULES {
        out = if with_suffix {
            replace_with_turkish_suffix(&out, heard, target, is_tr)
        } else {
            replace_term_span_ci(&out, heard, target, is_tr)
        };
    }

    // 4. Context-gated ambiguous collocations ("kaş temizle" -> "cache temizle", never "kaşlarım").
    for &(heard, target) in KAS_COLLOCATIONS {
        out = replace_term_span_ci(&out, heard, target, is_tr);
    }

    // 5. Normalize Turkish-locale "layer bir" / "lazer bir" / "leyla bir" and tech-context rules
    // only when speaking Turkish (or mixed TR/EN containing Turkish letters) so pure English
    // phrases like "bag of words" or "in my bag before deploy" are never rewritten.
    let has_tech =
        style == DictationStyle::Code || contains_tech_signal(&out, context_terms, is_tr);
    if is_tr && has_tech {
        out = normalize_layer_aliases(&out, is_tr);
        for &(heard, target) in TECH_COLLOCATION_RULES {
            out = replace_term_span_ci(&out, heard, target, is_tr);
        }
        for &(heard, target, with_suffix) in TECH_CONTEXT_RULES {
            out = if with_suffix {
                replace_with_turkish_suffix(&out, heard, target, is_tr)
            } else {
                replace_term_span_ci(&out, heard, target, is_tr)
            };
        }
    }

    // Always normalize explicit "Layer bir".."Layer yedi" and "HTTP iki/üç".
    out = normalize_numbered_term(&out, "Layer", is_tr);
    out = normalize_http_version(&out, is_tr);
    out
}

fn has_turkish_letters(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            'ç' | 'Ç' | 'ğ' | 'Ğ' | 'ı' | 'İ' | 'ö' | 'Ö' | 'ş' | 'Ş' | 'ü' | 'Ü'
        )
    })
}

fn contains_tech_signal(text: &str, context_terms: &[String], is_tr: bool) -> bool {
    let folded_tr = turkish_fold(text, is_tr);
    let folded_ascii = turkish_fold(text, false);
    let tokens_tr: Vec<&str> = folded_tr
        .split(|c: char| !is_unicode_word_char(c))
        .filter(|s| !s.is_empty())
        .collect();
    let tokens_ascii: Vec<&str> = folded_ascii
        .split(|c: char| !is_unicode_word_char(c))
        .filter(|s| !s.is_empty())
        .collect();
    if tokens_tr.iter().any(|tok| TECH_SIGNALS.contains(tok))
        || tokens_ascii.iter().any(|tok| TECH_SIGNALS.contains(tok))
    {
        return true;
    }
    for term in context_terms {
        let trimmed = term.trim();
        let key = fold_term(trimmed, is_tr);
        let pool = if trimmed.is_ascii() {
            &tokens_ascii
        } else {
            &tokens_tr
        };
        if key.chars().count() >= 3 && pool.iter().any(|tok| *tok == key) {
            return true;
        }
    }
    for &builtin in DEFAULT_VOCABULARY {
        if builtin.chars().count() >= 4 {
            let key = fold_term(builtin, is_tr);
            let pool = if builtin.is_ascii() {
                &tokens_ascii
            } else {
                &tokens_tr
            };
            if pool.iter().any(|tok| *tok == key) {
                return true;
            }
        }
    }
    false
}

/// Replaces `heard` (and optionally `heard + Turkish suffix` as `target'suffix`) on Unicode word boundaries.
fn replace_with_turkish_suffix(input: &str, heard: &str, target: &str, is_turkish: bool) -> String {
    let fold_tr = is_turkish && !heard.is_ascii();
    let folded_heard = turkish_fold(heard, fold_tr);
    let heard_chars = folded_heard.chars().count();
    if input.is_empty() || heard_chars == 0 {
        return input.to_owned();
    }
    let (folded, spans) = fold_with_spans(input, fold_tr);
    if folded.len() < folded_heard.len() {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut orig_cursor = 0_usize;
    let mut search_from = 0_usize;
    while let Some(rel) = folded[search_from..].find(&folded_heard) {
        let f_start = search_from + rel;
        let c_start = folded[..f_start].chars().count();
        let c_end = c_start + heard_chars;
        if c_end > spans.len() || c_end == 0 {
            break;
        }
        let splits_expansion = (c_start > 0 && spans[c_start].0 == spans[c_start - 1].0)
            || (c_end < spans.len() && spans[c_end].0 == spans[c_end - 1].0);
        if splits_expansion {
            let step = folded[f_start..].chars().next().map_or(1, char::len_utf8);
            search_from = f_start + step;
            continue;
        }
        let orig_start = spans[c_start].0;
        let orig_end = spans[c_end - 1].1;
        let left_ok = input[..orig_start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_unicode_word_char(c));
        if left_ok && orig_start >= orig_cursor {
            let after = &input[orig_end..];
            let right_is_boundary = after
                .chars()
                .next()
                .is_none_or(|c| !is_unicode_word_char(c));
            if right_is_boundary {
                out.push_str(&input[orig_cursor..orig_start]);
                out.push_str(target);
                orig_cursor = orig_end;
                search_from = folded_byte_for_orig(&folded, &spans, orig_cursor);
                continue;
            }
            if is_turkish && let Some(word_tail) = word_tail_if_turkish_suffix(after, is_turkish) {
                let tail_bytes = word_tail.len();
                out.push_str(&input[orig_cursor..orig_start]);
                out.push_str(target);
                out.push('\'');
                out.push_str(word_tail);
                orig_cursor = orig_end + tail_bytes;
                search_from = folded_byte_for_orig(&folded, &spans, orig_cursor);
                continue;
            }
        }
        let step = folded[f_start..].chars().next().map_or(1, char::len_utf8);
        search_from = f_start + step;
    }
    out.push_str(&input[orig_cursor..]);
    out
}

fn word_tail_if_turkish_suffix(after: &str, is_turkish: bool) -> Option<&str> {
    let mut end = 0_usize;
    for ch in after.chars() {
        if is_unicode_word_char(ch) {
            end += ch.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    let tail = &after[..end];
    let folded_tail = turkish_fold(tail, is_turkish);
    TURKISH_SUFFIXES
        .iter()
        .any(|&sfx| sfx == folded_tail)
        .then_some(tail)
}

fn normalize_layer_aliases(input: &str, is_tr: bool) -> String {
    let mut out = input.to_owned();
    for alias in ["lazer", "leyla"] {
        for &(word, digit) in NUMBER_WORDS {
            let phrase_word = format!("{alias} {word}");
            let phrase_digit = format!("{alias} {digit}");
            let target = format!("Layer {digit}");
            out = replace_term_span_ci(&out, &phrase_word, &target, is_tr);
            out = replace_term_span_ci(&out, &phrase_digit, &target, is_tr);
        }
    }
    out
}

fn normalize_numbered_term(input: &str, term: &str, is_tr: bool) -> String {
    let mut out = input.to_owned();
    for &(word, digit) in NUMBER_WORDS {
        let phrase = format!("{term} {word}");
        let target = format!("{term} {digit}");
        out = replace_term_span_ci(&out, &phrase, &target, is_tr);
    }
    out
}

fn normalize_http_version(input: &str, is_tr: bool) -> String {
    let mut out = replace_term_span_ci(input, "http iki", "HTTP/2", is_tr);
    out = replace_term_span_ci(&out, "http üç", "HTTP/3", is_tr);
    out = replace_term_span_ci(&out, "http 2", "HTTP/2", is_tr);
    out = replace_term_span_ci(&out, "http 3", "HTTP/3", is_tr);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixes_turkish_english_dev_phonetics_and_suffixes() {
        let out = apply_phonetics_and_replacements(
            "lazer bir tarafında enciniks keşi temizlenmiyor",
            DictationStyle::Code,
            "tr-TR",
            &[],
            &BTreeMap::new(),
        );
        assert_eq!(out, "Layer 1 tarafında Nginx cache'i temizlenmiyor");

        let out2 = apply_phonetics_and_replacements(
            "leyır bir ngnix cache",
            DictationStyle::Raw,
            "tr-TR",
            &[],
            &BTreeMap::new(),
        );
        assert_eq!(out2, "Layer 1 Nginx cache");
    }

    #[test]
    fn everyday_turkish_words_stay_untouched_without_tech_context() {
        let out = apply_phonetics_and_replacements(
            "keşke kaşlarım güzel olsa ve lazer epilasyona gitsem",
            DictationStyle::Casual,
            "tr-TR",
            &[],
            &BTreeMap::new(),
        );
        assert_eq!(out, "keşke kaşlarım güzel olsa ve lazer epilasyona gitsem");

        let standalone_kes = apply_phonetics_and_replacements(
            "dün sabah erken kalktım ve kahve içtim",
            DictationStyle::Casual,
            "tr-TR",
            &[],
            &BTreeMap::new(),
        );
        assert_eq!(standalone_kes, "dün sabah erken kalktım ve kahve içtim");
    }

    #[test]
    fn recovers_known_terms_from_nbest_alternatives() {
        let alts = vec![
            vec!["keş".to_owned(), "cache".to_owned()],
            vec!["engin".to_owned(), "Nginx".to_owned()],
        ];
        let known = vec!["cache".to_owned(), "Nginx".to_owned()];
        let out = recover_from_alternatives("keş ve engin sorunu", &alts, &known, true);
        assert_eq!(out, "cache ve Nginx sorunu");
    }

    #[test]
    fn custom_replacements_preserve_turkish_suffixes() {
        let mut map = BTreeMap::new();
        map.insert("kaneo".to_owned(), "Kaneo".to_owned());
        let out = apply_phonetics_and_replacements(
            "kaneoyu güncelledim",
            DictationStyle::Casual,
            "tr-TR",
            &[],
            &map,
        );
        assert_eq!(out, "Kaneo'yu güncelledim");
    }

    #[test]
    fn kas_collocation_and_cache_verbs_fix_cleanly() {
        let out = apply_phonetics_and_replacements(
            "redis kaşı temizle ve keşlenmiyor hatasını düzelt",
            DictationStyle::Raw,
            "tr-TR",
            &[],
            &BTreeMap::new(),
        );
        assert_eq!(
            out,
            "redis cache'i temizle ve cache'lenmiyor hatasını düzelt"
        );
    }

    #[test]
    fn dotted_capital_i_suffix_never_panics_and_ascii_folding_matches_in_tr() {
        let mut map = BTreeMap::new();
        map.insert("api".to_owned(), "API".to_owned());
        for lang in ["tr-TR", "en-US"] {
            let _ = apply_phonetics_and_replacements(
                "PROKSİi PROKSİa PROKSİe APİi",
                DictationStyle::Code,
                lang,
                &[],
                &map,
            );
        }
        let recovered = recover_from_alternatives(
            "servis apı ve sqlıte hatası",
            &[
                vec!["apı".to_owned(), "api".to_owned()],
                vec!["sqlıte".to_owned(), "sqlite".to_owned()],
            ],
            &["API".to_owned(), "SQLite".to_owned()],
            true,
        );
        assert_eq!(recovered, "servis API ve SQLite hatası");

        let fastapi = apply_phonetics_and_replacements(
            "fastapi keş temizlenmiyor",
            DictationStyle::Raw,
            "tr-TR",
            &[],
            &BTreeMap::new(),
        );
        assert_eq!(fastapi, "fastapi cache temizlenmiyor");

        let swiftui = apply_phonetics_and_replacements(
            "swiftui keş",
            DictationStyle::Raw,
            "tr-TR",
            &[],
            &BTreeMap::new(),
        );
        assert_eq!(swiftui, "swiftui cache");
    }

    #[test]
    fn fixes_real_tr_en_tech_misrecognitions_in_context() {
        let cases = [
            (
                "post Chris quel sunucu bağlantısı",
                "PostgreSQL sunucu bağlantısı",
            ),
            ("pos quel veritabanı yedeği", "PostgreSQL veritabanı yedeği"),
            (
                "ler want tarafında nginx çalışıyor",
                "Layer 1 tarafında nginx çalışıyor",
            ),
            ("ehir van cache katmanı", "Layer 1 cache katmanı"),
            ("ler iki cache katmanı", "Layer 2 cache katmanı"),
            ("check atmanı temizle", "cache katmanı temizle"),
            ("cacıye katmanı temizle", "cache katmanı temizle"),
            (
                "beklen sistem sunucu hatası",
                "backend sistem sunucu hatası",
            ),
        ];
        for (input, expected) in cases {
            let out = apply_phonetics_and_replacements(
                input,
                DictationStyle::Raw,
                "tr-TR",
                &[],
                &BTreeMap::new(),
            );
            assert_eq!(out, expected, "input: {input}");
        }
    }

    #[test]
    fn tech_collocations_are_context_gated() {
        for input in [
            "pos quel",
            "ler iki",
            "check atmanı",
            "cacıye katmanı",
            "beklen sistem",
        ] {
            let out = apply_phonetics_and_replacements(
                input,
                DictationStyle::Casual,
                "tr-TR",
                &[],
                &BTreeMap::new(),
            );
            assert_eq!(out, input, "non-tech context must stay untouched");
        }
        let english = apply_phonetics_and_replacements(
            "pos quel",
            DictationStyle::Code,
            "en-US",
            &[],
            &BTreeMap::new(),
        );
        assert_eq!(english, "pos quel");
    }

    #[test]
    fn english_dictation_does_not_apply_turkish_bag_to_bug_rule() {
        let out = apply_phonetics_and_replacements(
            "bag of words and put laptop in my bag before deploy",
            DictationStyle::Code,
            "en-US",
            &[],
            &BTreeMap::new(),
        );
        assert_eq!(out, "bag of words and put laptop in my bag before deploy");
    }
}
