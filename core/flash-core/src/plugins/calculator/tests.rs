use super::{DecimalSeparator, evaluate, precheck};

const DOT: DecimalSeparator = DecimalSeparator::Dot;
const COMMA: DecimalSeparator = DecimalSeparator::Comma;

fn check(sep: DecimalSeparator, input: &str, copy: &str, shown: &str) {
    let got = evaluate(input, sep).unwrap_or_else(|| panic!("{input:?} gave no result"));
    assert_eq!(
        (got.copy.as_str(), got.shown.as_str()),
        (copy, shown),
        "{input:?}"
    );
}

fn none(sep: DecimalSeparator, input: &str) {
    assert!(
        evaluate(input, sep).is_none(),
        "{input:?} should give no result"
    );
}

#[test]
fn the_reference_table_with_a_dot() {
    for (input, copy, shown) in [
        ("5/2", "2.5", "2.5"),
        ("2+3*4", "14", "14"),
        ("(2+3)*4", "20", "20"),
        ("2^3^2", "512", "512"),
        ("-2^2", "-4", "-4"),
        ("2^-1", "0.5", "0.5"),
        ("50 + 10%", "55", "55"),
        ("200 - 25%", "150", "150"),
        ("50 * 10%", "5", "5"),
        ("(50 + 10)%", "0.6", "0.6"),
        ("10%", "0.1", "0.1"),
        ("0.1+0.2", "0.3", "0.3"),
        ("1/3", "0.333333333333", "0.333333333333"),
        ("2/3", "0.666666666667", "0.666666666667"),
        (".5*2", "1", "1"),
        ("1234567*10", "12345670", "12,345,670"),
        ("10^14", "100000000000000", "100,000,000,000,000"),
        ("10^15", "1e15", "1e15"),
        ("1/10000000", "1e-7", "1e-7"),
        ("1/1000000", "0.000001", "0.000001"),
        ("-0*1", "0", "0"),
        ("  7 * 6  ", "42", "42"),
    ] {
        check(DOT, input, copy, shown);
    }
}

#[test]
fn no_result_with_a_dot() {
    for input in [
        "1/0",
        "0/0",
        "2^1024",
        "(-8)^(1/3)",
        "42",
        "-5",
        "(5)",
        "+3",
        "(2+",
        "2+",
        "2(3)",
        "1e3+1",
        "2 ** 3",
        "10x",
        "x86",
        "3d",
        "7-zip",
        "notepad++",
        "gc",
        "1password",
        "c++",
        "1,5+1",
    ] {
        none(DOT, input);
    }
}

#[test]
fn the_reference_table_with_a_comma() {
    check(COMMA, "3,5+1", "4,5", "4,5");
    check(COMMA, "1234,5*2", "2469", "2.469");
    check(COMMA, "1/3", "0,333333333333", "0,333333333333");
    check(COMMA, "10^15/4", "250000000000000", "250.000.000.000.000");
    check(COMMA, "10^16/4", "2,5e15", "2,5e15");
    none(COMMA, "1.5+1");
}

#[test]
fn precheck_needs_a_leading_number_char_and_an_operator() {
    for (input, sep, pass) in [
        ("gc", DOT, false),
        ("slack", DOT, false),
        ("42", DOT, false),
        ("vs code", DOT, false),
        ("7-zip", DOT, true),
        ("  (2+3", DOT, true),
        ("-5", DOT, true),
        ("+3", DOT, true),
        (".5*2", DOT, true),
        (",5*2", DOT, false),
        (",5*2", COMMA, true),
        ("\t1%", DOT, true),
        ("", DOT, false),
    ] {
        assert_eq!(precheck(input, sep), pass, "{input:?}");
    }
}

// A stack overflow is not caught by catch_unwind and would kill the host app, so the caps are
// checked on a thread with a small stack.
fn on_small_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn huge_inputs_give_no_result_without_overflowing_the_stack() {
    on_small_stack(|| {
        let parens = format!("{}1+1{}", "(".repeat(10_000), ")".repeat(10_000));
        let signs = format!("{}1+1", "-".repeat(10_000));
        let powers = format!("{}2", "2^".repeat(10_000));
        for input in [parens, signs, powers] {
            assert!(evaluate(&input, DOT).is_none());
        }
    });
}

#[test]
fn nesting_past_the_depth_cap_gives_no_result_within_the_token_cap() {
    use super::parse::MAX_DEPTH;
    on_small_stack(|| {
        // Each stays under MAX_TOKENS, so only the depth cap can refuse it.
        let over = (MAX_DEPTH + 1) as usize;
        let parens = format!("{}1+1{}", "(".repeat(over), ")".repeat(over));
        let signs = format!("{}1+1", "-".repeat(over));
        let powers = format!("{}1", "1^".repeat(over));
        for input in [parens, signs, powers] {
            assert!(evaluate(&input, DOT).is_none(), "{} bytes", input.len());
        }
        // Inside the cap the same shapes still work.
        let fits = (MAX_DEPTH - 2) as usize;
        assert_eq!(
            evaluate(&format!("{}1+1{}", "(".repeat(fits), ")".repeat(fits)), DOT).map(|e| e.copy),
            Some("2".to_owned())
        );
    });
}

#[test]
fn more_than_max_tokens_give_no_result() {
    use super::parse::MAX_TOKENS;
    let over_pairs = (MAX_TOKENS / 2) as usize;
    let fit_pairs = over_pairs - 1;
    let long = format!("1{}", "+1".repeat(over_pairs));
    assert!(evaluate(&long, DOT).is_none());
    let fits = format!("1{}", "+1".repeat(fit_pairs));
    assert_eq!(
        evaluate(&fits, DOT).map(|e| e.copy),
        Some((fit_pairs + 1).to_string())
    );
}

#[test]
fn calculator_does_not_learn() {
    use super::CalculatorPlugin;
    use crate::plugin::Plugin;

    let p = CalculatorPlugin::new(DOT);
    assert!(!p.learns());
}

#[test]
fn primary_pick_copies_the_result() {
    use super::CalculatorPlugin;
    use crate::abi::Pick;
    use crate::action::Action;
    use crate::plugin::Plugin;

    let p = CalculatorPlugin::new(DOT);
    assert_eq!(
        p.activate("result", "2.5", Pick::Primary).unwrap(),
        Action::CopyText("2.5".into())
    );
}

#[test]
fn alternate_pick_pastes_the_result() {
    use super::CalculatorPlugin;
    use crate::abi::Pick;
    use crate::action::Action;
    use crate::plugin::Plugin;

    let p = CalculatorPlugin::new(DOT);
    assert_eq!(
        p.activate("result", "2.5", Pick::Alternate).unwrap(),
        Action::PasteCalcResult("2.5".into())
    );
}

#[test]
fn empty_result_arg_is_not_found() {
    use super::CalculatorPlugin;
    use crate::abi::Pick;
    use crate::error::ErrorKind;
    use crate::plugin::Plugin;

    let p = CalculatorPlugin::new(DOT);
    assert_eq!(
        p.activate("result", "", Pick::Primary)
            .map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn times_and_divide_signs_are_operators() {
    // The signs, not the letter.
    for (input, want) in [
        ("12×7", Some("84")),
        ("84÷4", Some("21")),
        ("2×(3+4)", Some("14")),
        ("12 × 7", Some("84")),
        ("12x7", Some("84")),
        ("12X7", Some("84")),
        ("×7", None),
        ("12×", None),
        ("12\u{d7}\u{d7}7", None),
    ] {
        assert_eq!(
            evaluate(input, DOT).map(|e| e.copy).as_deref(),
            want,
            "{input:?}"
        );
    }
    assert!(precheck("12×7", DOT));
    assert!(precheck("84÷4", DOT));
    assert!(precheck("12x7", DOT));
    assert!(!precheck("10x", DOT));
    assert!(!precheck("x86", DOT));
    // Only C3 97 and C3 B7 are signs; other C3 letters (é, ç, ö, ü) after a digit are words.
    for word in ["12é7", "1ç", "2ö5", "3ü", "4\u{c3}"] {
        assert!(!precheck(word, DOT), "{word:?}");
    }
    assert!(precheck("1é×2", DOT));
    // A lone C3 lead byte of another letter (é is C3 A9) is no operator.
    assert!(evaluate("12é7", DOT).is_none());
}

#[test]
fn each_sign_counts_as_one_token() {
    use super::parse::MAX_TOKENS;
    let over_pairs = (MAX_TOKENS / 2) as usize;
    let fit_pairs = over_pairs - 1;
    on_small_stack(move || {
        let long = format!("1{}", "×1".repeat(over_pairs));
        assert!(evaluate(&long, DOT).is_none());
        let fits = format!("1{}", "×1".repeat(fit_pairs));
        assert_eq!(evaluate(&fits, DOT).map(|e| e.copy), Some("1".to_owned()));
    });
}

#[test]
fn copy_and_shown_forms_follow_either_separator() {
    for (sep, input, copy, shown) in [
        (DOT, "1500*3", "4500", "4,500"),
        (COMMA, "1500*3", "4500", "4.500"),
        (DOT, "9/2", "4.5", "4.5"),
        (COMMA, "9/2", "4,5", "4,5"),
    ] {
        let got = evaluate(input, sep).unwrap();
        assert_eq!((got.copy.as_str(), got.shown.as_str()), (copy, shown));
    }
}

#[test]
fn primary_copies_the_copy_form_with_either_separator() {
    use super::CalculatorPlugin;
    use crate::abi::Pick;
    use crate::action::Action;
    use crate::plugin::Plugin;

    for (sep, input, copy) in [
        (DOT, "1500*3", "4500"),
        (COMMA, "1500*3", "4500"),
        (DOT, "9/2", "4.5"),
        (COMMA, "9/2", "4,5"),
    ] {
        let got = evaluate(input, sep).unwrap();
        let p = CalculatorPlugin::new(sep);
        assert_eq!(
            p.activate("result", &got.copy, Pick::Primary).unwrap(),
            Action::CopyText(copy.to_owned())
        );
    }
}

#[test]
fn alternate_pastes_the_copy_form_with_either_separator() {
    use super::CalculatorPlugin;
    use crate::abi::Pick;
    use crate::action::Action;
    use crate::plugin::Plugin;

    // The row's arg is the copy form ("4500"), never the grouped title ("4,500"/"4.500").
    for (sep, input, copy) in [
        (DOT, "1500*3", "4500"),
        (COMMA, "1500*3", "4500"),
        (DOT, "9/2", "4.5"),
        (COMMA, "9/2", "4,5"),
    ] {
        let got = evaluate(input, sep).unwrap();
        let p = CalculatorPlugin::new(sep);
        assert_eq!(
            p.activate("result", &got.copy, Pick::Alternate).unwrap(),
            Action::PasteCalcResult(copy.to_owned())
        );
    }
}

#[test]
fn x_multiplication_between_numeric_operands_and_rejections() {
    for (input, copy, shown) in [
        ("34x998", "33932", "33,932"),
        ("34 x 998", "33932", "33,932"),
        ("2.5x4", "10", "10"),
        ("12x7", "84", "84"),
        ("12X7", "84", "84"),
        ("5 x 3", "15", "15"),
        ("2x(3+4)", "14", "14"),
        ("(2+3)x4", "20", "20"),
        ("0 x 5", "0", "0"),
        ("0xff", "255", "255"),
        ("0x10", "16", "16"),
        ("0XFF", "255", "255"),
        ("0x10 x 2", "32", "32"),
    ] {
        check(DOT, input, copy, shown);
    }
    for rejected in [
        "1password",
        "10x",
        "x86",
        "3d",
        "0x",
        "12xfoo",
        "12 x foo",
        "2remx3",
        "5kmx2",
        "x",
        "X",
    ] {
        none(DOT, rejected);
    }
}

#[test]
fn unit_conversions_cover_every_dimension() {
    for (input, copy, shown) in [
        ("5 km in mi", "3.10685596119 mi", "3.10685596119 mi"),
        ("100 cm to m", "1 m", "1 m"),
        ("1 nmi in m", "1852 m", "1,852 m"),
        ("500 µm in mm", "0.5 mm", "0.5 mm"),
        ("500 μm in mm", "0.5 mm", "0.5 mm"),
        ("1 yd in ft", "3 ft", "3 ft"),
        ("1 lb in g", "453.59237 g", "453.59237 g"),
        ("1 st in lb", "14 lb", "14 lb"),
        ("16 oz in lb", "1 lb", "1 lb"),
        ("1 t in kg", "1000 kg", "1,000 kg"),
        ("1 gal in l", "3.785411784 l", "3.785411784 l"),
        ("1 gal in fl oz", "128 fl oz", "128 fl oz"),
        ("1 cup in tbsp", "16 tbsp", "16 tbsp"),
        ("1 tbsp in tsp", "3 tsp", "3 tsp"),
        ("1 imperial gal in l", "4.54609 l", "4.54609 l"),
        (
            "8 imperial pt in imperial gal",
            "1 imperial gal",
            "1 imperial gal",
        ),
        ("1 m³ in l", "1000 l", "1,000 l"),
        ("1 ha in m²", "10000 m²", "10,000 m²"),
        ("1 acre in sq ft", "43560 sq ft", "43,560 sq ft"),
        ("1 km² in ha", "100 ha", "100 ha"),
        ("100 f to c", "37.7777777778 °C", "37.7777777778 °C"),
        ("0 c in f", "32 °F", "32 °F"),
        ("0 c in k", "273.15 K", "273.15 K"),
        ("-40 c in f", "-40 °F", "-40 °F"),
        ("273.15 K in °C", "0 °C", "0 °C"),
        ("10 m/s in km/h", "36 km/h", "36 km/h"),
        ("1 kn in km/h", "1.852 km/h", "1.852 km/h"),
        ("2 h in min", "120 min", "120 min"),
        ("1 fortnight in d", "14 d", "14 d"),
        ("1 wk in h", "168 h", "168 h"),
        ("500 ms in s", "0.5 s", "0.5 s"),
        ("5 GB in MB", "5000 MB", "5,000 MB"),
        ("1 GiB in MB", "1073.741824 MB", "1,073.741824 MB"),
        ("1 KB in B", "1000 B", "1,000 B"),
        ("1 KiB in B", "1024 B", "1,024 B"),
        ("1 B in bit", "8 bit", "8 bit"),
        ("1 GiB in MiB", "1024 MiB", "1,024 MiB"),
        ("1 MB/s in Mbps", "8 Mbps", "8 Mbps"),
        ("1 Gbps in MB/s", "125 MB/s", "125 MB/s"),
        ("1000 bit/s in kbps", "1 kbps", "1 kbps"),
        ("1 kcal in J", "4184 J", "4,184 J"),
        ("1 kWh in kJ", "3600 kJ", "3,600 kJ"),
        ("1 kW in W", "1000 W", "1,000 W"),
        ("1 hp in W", "745.699871582 W", "745.699871582 W"),
        ("1 atm in Pa", "101325 Pa", "101,325 Pa"),
        ("1 bar in kPa", "100 kPa", "100 kPa"),
        ("1 psi in Pa", "6894.75729317 Pa", "6,894.75729317 Pa"),
        ("1 mmHg in Pa", "133.322387415 Pa", "133.322387415 Pa"),
        ("180 deg in rad", "3.14159265359 rad", "3.14159265359 rad"),
        ("180 ° in rad", "3.14159265359 rad", "3.14159265359 rad"),
        ("1 GHz in MHz", "1000 MHz", "1,000 MHz"),
        ("2rem in px", "32 px", "32 px"),
        ("2em in px", "32 px", "32 px"),
        ("96 px in in", "1 in", "1 in"),
        ("96 px in cm", "2.54 cm", "2.54 cm"),
        ("12 pt in px", "16 px", "16 px"),
        ("1 pc in px", "16 px", "16 px"),
    ] {
        check(DOT, input, copy, shown);
    }
}

#[test]
fn rem_px_setting_scales_rem_and_em() {
    use super::evaluate_with_rem;

    let got = evaluate_with_rem("2rem in px", DOT, 10).unwrap();
    assert_eq!((got.copy.as_str(), got.shown.as_str()), ("20 px", "20 px"));
    let got = evaluate_with_rem("20 px in em", DOT, 10).unwrap();
    assert_eq!((got.copy.as_str(), got.shown.as_str()), ("2 em", "2 em"));
}

#[test]
fn case_pairs_and_in_lookahead_and_ambiguous_pt() {
    for (input, copy, shown) in [
        // Exact-case bits vs folded bytes.
        ("8 Kb in kB", "1 kB", "1 kB"),
        ("8 Mb in MB", "1 MB", "1 MB"),
        ("8 Gb in GB", "1 GB", "1 GB"),
        ("8 Tb in TB", "1 TB", "1 TB"),
        ("1 mb in kB", "1000 kB", "1,000 kB"),
        ("1 gb in MB", "1000 MB", "1,000 MB"),
        // `in` look-ahead: inch vs conversion word.
        ("5 ft + 3 in", "5.25 ft", "5.25 ft"),
        ("3 in + 5 ft", "63 in", "63 in"),
        ("5 in in cm", "12.7 cm", "12.7 cm"),
        ("5 in to cm", "12.7 cm", "12.7 cm"),
        ("255 in hex", "0xFF", "0xFF"),
        ("255 in base 7", "513", "513"),
        // Ambiguous `pt`: CSS point vs US pint.
        ("12 pt in px", "16 px", "16 px"),
        ("16 px in pt", "12 pt", "12 pt"),
        ("2 pt in l", "0.946352946 l", "0.946352946 l"),
        ("(2 pt + 1 pt) in px", "4 px", "4 px"),
    ] {
        check(DOT, input, copy, shown);
    }
    for rejected in [
        "5 in",
        "2 pt + 1 pt",
        "2 pt in pt",
        "2 in 1 laptop",
        "5 in km",
    ] {
        none(DOT, rejected);
    }
}

#[test]
fn quantity_arithmetic_and_refusals() {
    for (input, copy, shown) in [
        ("5 km + 10%", "5.5 km", "5.5 km"),
        ("200 kg - 25%", "150 kg", "150 kg"),
        ("5 km * 2", "10 km", "10 km"),
        ("2 * 5 km", "10 km", "10 km"),
        ("10 km / 2", "5 km", "5 km"),
        ("5km/2", "2.5 km", "2.5 km"),
    ] {
        check(DOT, input, copy, shown);
    }
    for rejected in [
        "5 km",
        "90 min",
        "5 km * 2 km",
        "5 km / 2 km",
        "5 / 2 km",
        "5 km ^ 2",
        "5 km + 2 kg",
        "5 km + 2",
        "5 km in kg",
        "5 usd in eur",
        "100 c + 10 c",
        "100 c - 10 c",
        "2 * 100 c",
        "100 c / 2",
        "100 c + 10%",
        "-40 c",
        "7 days to die",
    ] {
        none(DOT, rejected);
    }
}

#[test]
fn number_bases_and_exact_integer_bounds() {
    for (input, copy, shown) in [
        ("0xff", "255", "255"),
        ("0b1010", "10", "10"),
        ("0o77", "63", "63"),
        ("0xff + 1", "256", "256"),
        ("0xff in binary", "0b11111111", "0b11111111"),
        ("255 in hex", "0xFF", "0xFF"),
        ("255 in binary", "0b11111111", "0b11111111"),
        ("255 in octal", "0o377", "0o377"),
        ("0xff in decimal", "255", "255"),
        ("255 to base 7", "513", "513"),
        ("255 in base 16", "0xFF", "0xFF"),
        ("255 in base 36", "73", "73"),
        ("-255 in hex", "-0xFF", "-0xFF"),
        ("0 in hex", "0x0", "0x0"),
        (
            "9007199254740991 in hex",
            "0x1FFFFFFFFFFFFF",
            "0x1FFFFFFFFFFFFF",
        ),
        ("0 B in bit", "0 bit", "0 bit"),
    ] {
        check(DOT, input, copy, shown);
    }
    for rejected in [
        "9007199254740992 in hex",
        "9007199254740993 in hex",
        "1.5 in hex",
        "5 km in hex",
        "255 to base 1",
        "255 to base 37",
        "0b102",
        "0o78",
        "0xffg",
    ] {
        none(DOT, rejected);
    }
}

#[test]
fn percent_helpers_with_and_without_units() {
    for (input, copy, shown) in [
        ("15% of 85", "12.75", "12.75"),
        ("20% off 80", "64", "64"),
        ("20% on 80", "96", "96"),
        ("30 as % of 120", "25%", "25%"),
        ("20% off 80 kg", "64 kg", "64 kg"),
        ("15% of 200 m", "30 m", "30 m"),
        ("750 m as % of 3 km", "25%", "25%"),
        ("12 pt as % of 16 px", "100%", "100%"),
    ] {
        check(DOT, input, copy, shown);
    }
    for rejected in [
        "120 as % of 0",
        "10 m as % of 5 kg",
        "15% of 100 c",
        "20% off 50 f",
        "10 c as % of 20 c",
    ] {
        none(DOT, rejected);
    }
}

#[test]
fn alternate_pick_uses_paste_calc_result_for_bare_numbers_and_paste_text_otherwise() {
    use super::CalculatorPlugin;
    use super::format::is_number_copy;
    use crate::abi::Pick;
    use crate::action::Action;
    use crate::plugin::Plugin;

    let p = CalculatorPlugin::new(DOT);
    for bare in ["42", "-42", "2.5", "2,5", "1e15", "1e-7", "-2,5e15", "255"] {
        assert!(is_number_copy(bare), "{bare:?}");
        assert_eq!(
            p.activate("result", bare, Pick::Alternate).unwrap(),
            Action::PasteCalcResult(bare.to_owned()),
            "{bare:?}"
        );
    }
    for formatted in [
        "5000 MB",
        "3.10685596119 mi",
        "37.7777777778 °C",
        "0xFF",
        "0b11111111",
        "0o377",
        "-0xFF",
        "25%",
        "14:32",
        "2026-12-31",
        "1.",
        "1e",
        "-",
    ] {
        assert!(!is_number_copy(formatted), "{formatted:?}");
        assert_eq!(
            p.activate("result", formatted, Pick::Alternate).unwrap(),
            Action::PasteText(formatted.to_owned()),
            "{formatted:?}"
        );
    }
}

#[test]
fn caps_hold_with_unit_tokens() {
    use super::parse::{MAX_DEPTH, MAX_TOKENS};
    on_small_stack(|| {
        let over = (MAX_DEPTH + 1) as usize;
        let deep = format!("{}1 m + 1 m{}", "(".repeat(over), ")".repeat(over));
        assert!(evaluate(&deep, DOT).is_none());
        // A two-word unit (`fl oz`) counts as one token; `1 fl oz` + `+ 1 fl oz` * N.
        let over_terms = (MAX_TOKENS / 3) as usize + 1;
        let long = format!("1 fl oz{}", "+ 1 fl oz".repeat(over_terms));
        assert!(evaluate(&long, DOT).is_none());
    });
}

#[test]
fn unit_table_invariants_and_exact_factors() {
    use std::collections::HashSet;

    use super::units::{EXACT_CASE_UNITS, TWO_WORD_UNITS, UNITS, UnitId};

    assert!(!UNITS.is_empty());
    let mut folded = HashSet::new();
    let forbidden_keywords = [
        "to", "as", "into", "of", "off", "on", "hex", "binary", "bin", "octal", "oct", "decimal",
        "dec", "base", "x",
    ];
    for (idx, def) in UNITS.iter().enumerate() {
        assert_eq!(usize::from(def.id as u8), idx, "index mismatch at {idx}");
        for &name in def.names {
            let lower = name.to_ascii_lowercase();
            assert!(
                !forbidden_keywords.contains(&lower.as_str()),
                "unit name {name:?} collides with a keyword"
            );
            assert!(
                folded.insert(lower),
                "duplicate case-folded unit name {name:?}"
            );
        }
    }
    let mut exact_seen = HashSet::new();
    for &(name, _) in EXACT_CASE_UNITS {
        assert!(
            exact_seen.insert(name),
            "duplicate exact-case unit {name:?}"
        );
    }
    let mut two_word_seen = HashSet::new();
    for &(w1, w2, _) in TWO_WORD_UNITS {
        assert!(
            two_word_seen.insert((w1.to_ascii_lowercase(), w2.to_ascii_lowercase())),
            "duplicate two-word unit {w1:?} {w2:?}"
        );
    }
    // Pin exact defining factors from NIST SP 811, Handbook 44, and W3C CSS Values 4.
    assert!((UnitId::In.factor(16) - 0.0254).abs() < 1e-15);
    assert!((UnitId::Ft.factor(16) - 0.3048).abs() < 1e-15);
    assert!((UnitId::Mi.factor(16) - 1609.344).abs() < 1e-12);
    assert!((UnitId::Lb.factor(16) - 0.453_592_37).abs() < 1e-15);
    assert!((UnitId::Gal.factor(16) - 3.785_411_784).abs() < 1e-12);
    assert!((UnitId::ImperialGal.factor(16) - 4.546_09).abs() < 1e-12);
    assert!((UnitId::Atm.factor(16) - 101_325.0).abs() < 1e-12);
    assert!((UnitId::Cal.factor(16) - 4.184).abs() < 1e-15);
    assert!((UnitId::Px.factor(16) - 0.0254 / 96.0).abs() < 1e-15);
    assert!(std::mem::size_of_val(UNITS) < 16_384);
}

#[test]
fn precheck_accepts_parenthesized_bases_and_tight_conversions() {
    for (input, copy, shown) in [
        ("(0xff)", "255", "255"),
        ("(0xAB)", "171", "171"),
        ("((0b101))", "5", "5"),
        ("( 0o77 )", "63", "63"),
        ("(5 km)in mi", "3.10685596119 mi", "3.10685596119 mi"),
        ("(2rem)in px", "32 px", "32 px"),
        ("(255)in hex", "0xFF", "0xFF"),
        ("50% as % of 200", "0.25%", "0.25%"),
    ] {
        assert!(precheck(input, DOT), "precheck should accept {input:?}");
        check(DOT, input, copy, shown);
    }
}

fn test_rates_snapshot(now_s: i64) -> crate::rates::RatesSnapshot {
    use crate::clock::CivilDate;
    use crate::rates::{
        CryptoQuote, CurrencyId, EcbEntry, EcbTable, RatesSnapshot, lookup_coin, lookup_fiat,
    };

    let usd = lookup_fiat("USD").unwrap();
    let gbp = lookup_fiat("GBP").unwrap();
    let jpy = lookup_fiat("JPY").unwrap();
    let try_fiat = lookup_fiat("TRY").unwrap();
    let btc = lookup_coin("btc").unwrap();

    // Exact binary-friendly rates relative to 1 EUR:
    // 1 EUR = 2 USD, 0.8 GBP, 200 JPY, 80 TRY -> 1 USD = 40 TRY, 1 GBP = 2.5 USD, 1 JPY = 0.4 TRY.
    let mut rates = vec![
        EcbEntry {
            fiat: usd,
            rate: 2.0,
        },
        EcbEntry {
            fiat: gbp,
            rate: 0.8,
        },
        EcbEntry {
            fiat: jpy,
            rate: 200.0,
        },
        EcbEntry {
            fiat: try_fiat,
            rate: 80.0,
        },
    ];
    rates.sort_by_key(|e| e.fiat);

    RatesSnapshot {
        is_loaded: true,
        ecb: Some(EcbTable {
            date: CivilDate {
                year: 2026,
                month: 11,
                day: 27,
            },
            fetched_at: now_s,
            checked_at: now_s,
            unchanged: false,
            next_due: now_s + 86_400,
            rates,
        }),
        crypto: vec![CryptoQuote {
            coin: btc,
            target: CurrencyId::Fiat(usd),
            price: 100_000.0,
            last_updated_at: now_s,
            fetched_at: now_s,
        }],
        ..RatesSnapshot::default()
    }
}

fn eval_with_test_rates(
    input: &str,
    sep: DecimalSeparator,
    local: Option<&str>,
) -> Option<(String, String)> {
    use super::eval::{EvalInput, write_any_result};
    use super::locale::ResolvedLocale;
    use super::parse::RatesEvalCtx;
    use crate::rates::{CurrencyId, lookup_fiat};

    let now_s = 1_795_824_000;
    let snap = test_rates_snapshot(now_s);
    let local_currency = local.map(|code| CurrencyId::Fiat(lookup_fiat(code).unwrap()));
    let locale = ResolvedLocale::default();
    let eval_input = EvalInput {
        sep,
        rem_px: super::DEFAULT_REM_PX,
        now_ms: now_s * 1000,
        locale: &locale,
        rates: Some(RatesEvalCtx {
            snap: &snap,
            now_s,
            local_currency,
        }),
    };
    let mut copy = String::new();
    let mut shown = String::new();
    write_any_result(input, &eval_input, &mut copy, &mut shown)?;
    Some((copy, shown))
}

#[test]
fn shorthand_multipliers_arithmetic_percentages_and_units() {
    for (input, copy, shown) in [
        ("4k + 500", "4500", "4,500"),
        ("4k + 0", "4000", "4,000"),
        ("1.5m - 200k", "1300000", "1,300,000"),
        ("4k * 2", "8000", "8,000"),
        ("2.5b / 5", "500000000", "500,000,000"),
        ("2t / 4", "500000000000", "500,000,000,000"),
        ("4k * 2k", "8000000", "8,000,000"),
        ("1.5m / 3k", "500", "500"),
        ("15% of 4k", "600", "600"),
        ("20% off 1.5m", "1200000", "1,200,000"),
        ("500 as % of 4k", "12.5%", "12.5%"),
        ("4k in hex", "0xFA0", "0xFA0"),
        ("sqrt(1m)", "1000", "1,000"),
        ("4k km to mi", "2485.48476895 mi", "2,485.48476895 mi"),
        ("2k px to rem", "125 rem", "125 rem"),
        ("5k g to kg", "5 kg", "5 kg"),
        ("4k m to km", "4 km", "4 km"),
        ("4k in to cm", "10160 cm", "10,160 cm"),
    ] {
        assert!(precheck(input, DOT), "precheck should accept {input:?}");
        check(DOT, input, copy, shown);
    }
    // Comma decimal separator works with attached shorthand multipliers too.
    assert!(precheck("1,5m - 200k", COMMA));
    check(COMMA, "1,5m - 200k", "1300000", "1.300.000");
}

#[test]
fn shorthand_multipliers_and_currency_prefixes_convert_currencies() {
    for (input, copy, shown) in [
        ("4k usd to try", "160000.00 TRY", "160,000.00 TRY"),
        ("4k usd to tl", "160000.00 TRY", "160,000.00 TRY"),
        ("4k usd", "160000.00 TRY", "160,000.00 TRY"),
        ("1.5m try to usd", "37500.00 USD", "37,500.00 USD"),
        ("1.5m eur to usd", "3000000.00 USD", "3,000,000.00 USD"),
        ("2b usd to eur", "1000000000.00 EUR", "1,000,000,000.00 EUR"),
        ("2b eur in usd", "4000000000.00 USD", "4,000,000,000.00 USD"),
        ("0.5k btc to usd", "50000000.00 USD", "50,000,000.00 USD"),
        ("(4k + 1k) usd to try", "200000.00 TRY", "200,000.00 TRY"),
        (
            "(1m + 2m) usd to try",
            "120000000.00 TRY",
            "120,000,000.00 TRY",
        ),
        ("$4k to try", "160000.00 TRY", "160,000.00 TRY"),
        ("$4000 to tl", "160000.00 TRY", "160,000.00 TRY"),
        ("$100", "4000.00 TRY", "4,000.00 TRY"),
        ("$4k", "160000.00 TRY", "160,000.00 TRY"),
        ("$100 + $50", "150.00 USD", "150.00 USD"),
        ("$4k * 2 to try", "320000.00 TRY", "320,000.00 TRY"),
        ("€50 to try", "4000.00 TRY", "4,000.00 TRY"),
        ("£200 in usd", "500.00 USD", "500.00 USD"),
        ("£200 to usd", "500.00 USD", "500.00 USD"),
        ("₺10k to usd", "250.00 USD", "250.00 USD"),
        ("¥5000 to try", "2000.00 TRY", "2,000.00 TRY"),
        ("-$50 + $120", "70.00 USD", "70.00 USD"),
        ("$(4k + 1k) to try", "200000.00 TRY", "200,000.00 TRY"),
        ("4k try to $", "100.00 USD", "100.00 USD"),
    ] {
        assert!(precheck(input, DOT), "precheck should accept {input:?}");
        let got = eval_with_test_rates(input, DOT, Some("TRY"))
            .unwrap_or_else(|| panic!("{input:?} gave no result"));
        assert_eq!((got.0.as_str(), got.1.as_str()), (copy, shown), "{input:?}");
    }
    // Same-currency prefix arithmetic also works without online rates.
    check(DOT, "$100 + $50", "150.00 USD", "150.00 USD");
    check(DOT, "-$50 + $120", "70.00 USD", "70.00 USD");
    // Comma decimal separator with currency symbols and shorthand multipliers.
    assert!(precheck("€50,5 to try", COMMA));
    let got = eval_with_test_rates("€50,5 to try", COMMA, Some("TRY")).unwrap();
    assert_eq!(
        (got.0.as_str(), got.1.as_str()),
        ("4040,00 TRY", "4.040,00 TRY")
    );
}

#[test]
fn shorthand_multipliers_preserve_physical_units_and_reject_non_calc_inputs() {
    for (input, copy, shown) in [
        ("300k to c", "26.85 °C", "26.85 °C"),
        ("300K in f", "80.33 °F", "80.33 °F"),
        ("4m to cm", "400 cm", "400 cm"),
        ("5m in ft", "16.4041994751 ft", "16.4041994751 ft"),
        ("1m + 50cm", "1.5 m", "1.5 m"),
        ("50cm + 1m", "150 cm", "150 cm"),
        ("(1m + 2m) to cm", "300 cm", "300 cm"),
        ("1m + 2m + 50cm", "3.5 m", "3.5 m"),
        ("10B to bit", "80 bit", "80 bit"),
        ("1024b to kb", "1.024 kB", "1.024 kB"),
        ("1024B to kb", "1.024 kB", "1.024 kB"),
        ("2t to kg", "2000 kg", "2,000 kg"),
        ("5t in lb", "11023.1131092 lb", "11,023.1131092 lb"),
        ("2t + 500kg", "2.5 t", "2.5 t"),
    ] {
        assert!(precheck(input, DOT), "precheck should accept {input:?}");
        check(DOT, input, copy, shown);
    }

    // Bare shorthand multipliers and non-calc currency-symbol text must fail precheck and return None.
    for rejected in [
        "4k",
        "1.5m",
        "2b",
        "2t",
        "1080p",
        "4k wallpaper",
        "4k video downloader",
        "$HOME",
        "$PATH",
        "€abc",
        "£foo",
        "¥bar",
        "₺baz",
        "$",
        "€",
        "$(echo hi)",
    ] {
        assert!(
            !precheck(rejected, DOT),
            "precheck should reject {rejected:?}"
        );
        none(DOT, rejected);
        assert!(
            eval_with_test_rates(rejected, DOT, Some("TRY")).is_none(),
            "{rejected:?} should give no result with rates"
        );
    }

    // Space-separated physical units must not silently become shorthand multipliers.
    for rejected in ["4 m + 500", "4 m in hex", "-4k", "$100"] {
        none(DOT, rejected);
    }
}
