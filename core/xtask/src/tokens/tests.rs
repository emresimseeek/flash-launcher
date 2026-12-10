use super::checks::contrast_ratio;
use super::parse::{WEIGHTS, duplicate_key, parse_hex, parse_json, parse_value};
use super::render::{csharp, render, swift, xaml};
use super::*;

const BRAND_OK: &str =
    r##"{"brand":{"$type":"color","ink":{"$value":"#1C1A19"},"white":{"$value":"#FFFFFF"}}}"##;
const SIZE_OK: &str = r#"{"launcher":{"$type":"dimension","width":{"$value":"750px"},"rows":{"$type":"number","$value":8}},"font":{"weight":{"$type":"fontWeight","medium":{"$value":500}}}}"#;
const DARK_OK: &str = r#"{"color":{"$type":"color","bg":{"window":{"$value":"{brand.ink}"}},"text":{"primary":{"$value":"{brand.white}"}}}}"#;
const LIGHT_OK: &str = r#"{"color":{"$type":"color","bg":{"window":{"$value":"{brand.white}"}},"text":{"primary":{"$value":"{brand.ink}"}}}}"#;
const MAC_OK: &str = r#"{"radius":{"$type":"dimension","window":{"$value":"12px"}},"font":{"family":{"$type":"fontFamily","ui":{"$value":["SF Pro"]}}}}"#;
const WIN_OK: &str = r#"{"radius":{"$type":"dimension","window":{"$value":"8px"}},"font":{"family":{"$type":"fontFamily","ui":{"$value":["Segoe UI Variable","Segoe UI"]}}}}"#;
const CHECKS_OK: &str = r#"{"contrast":{"pairs":[["color.text.primary","color.bg.window",4.5]]},"windowsHighContrast":{"map":{"color.bg.window":"SystemColorWindowColor","color.text.primary":"SystemColorWindowTextColor"}}}"#;

fn files(overrides: &[(&str, &str)]) -> impl Fn(&str) -> Result<Value, TaskError> {
    let mut map: BTreeMap<String, String> = [
        (BRAND, BRAND_OK),
        (SIZE, SIZE_OK),
        ("theme.dark.tokens.json", DARK_OK),
        ("theme.light.tokens.json", LIGHT_OK),
        ("platform.mac.tokens.json", MAC_OK),
        ("platform.windows.tokens.json", WIN_OK),
        (CHECKS, CHECKS_OK),
    ]
    .iter()
    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
    .collect();
    for (k, v) in overrides {
        map.insert((*k).to_owned(), (*v).to_owned());
    }
    move |file: &str| parse_json(file, &map[file])
}

fn load_with(overrides: &[(&str, &str)]) -> Result<Tokens, TaskError> {
    load_from(&files(overrides))
}

fn message(result: Result<Tokens, TaskError>) -> String {
    result.expect_err("expected a failure").to_string()
}

#[test]
fn aliases_resolve_through_the_brand_file_per_theme() {
    let t = load_with(&[]).unwrap();
    assert_eq!(t.themes["dark"]["color.bg.window"], Val::Color(0x1C_1A19));
    assert_eq!(t.themes["light"]["color.bg.window"], Val::Color(0xFF_FFFF));
    assert_eq!(
        t.alias_of[&("dark".to_owned(), "color.bg.window".to_owned())],
        "brand.ink"
    );
}

#[test]
fn group_types_are_inherited_and_token_types_override() {
    let t = load_with(&[]).unwrap();
    assert_eq!(t.common["launcher.width"], Val::Dimension(750.0));
    assert_eq!(t.common["launcher.rows"], Val::Number(8.0));
    assert_eq!(t.common["font.weight.medium"], Val::Weight(500));
}

#[test]
fn a_role_missing_from_one_theme_is_refused() {
    let light = r##"{"color":{"$type":"color","bg":{"window":{"$value":"#FFFFFF"}}}}"##;
    assert_eq!(
        message(load_with(&[("theme.light.tokens.json", light)])),
        "the theme files must define the same tokens; only in light: []; only in dark: [\"color.text.primary\"]"
    );
}

#[test]
fn a_token_missing_from_one_platform_is_refused() {
    let win = r#"{"radius":{"$type":"dimension","window":{"$value":"8px"}}}"#;
    assert_eq!(
        message(load_with(&[("platform.windows.tokens.json", win)])),
        "the platform files must define the same tokens; only in mac: [\"font.family.ui\"]; only in windows: []"
    );
}

#[test]
fn an_alias_cycle_is_refused() {
    let brand = r#"{"brand":{"$type":"color","ink":{"$value":"{brand.white}"},"white":{"$value":"{brand.ink}"}}}"#;
    assert_eq!(
        message(load_with(&[(BRAND, brand)])),
        "alias cycle: brand.ink -> brand.white -> brand.ink"
    );
}

#[test]
fn an_alias_to_another_type_is_refused() {
    let dark = r##"{"color":{"$type":"color","bg":{"window":{"$value":"{launcher.width}"}},"text":{"primary":{"$value":"#FFFFFF"}}}}"##;
    assert_eq!(
        message(load_with(&[("theme.dark.tokens.json", dark)])),
        "color.bg.window is color but its alias launcher.width is dimension"
    );
}

#[test]
fn low_contrast_fails_with_the_ratio() {
    let dark = r##"{"color":{"$type":"color","bg":{"window":{"$value":"#1C1A19"}},"text":{"primary":{"$value":"#3A3A3A"}}}}"##;
    assert_eq!(
        message(load_with(&[("theme.dark.tokens.json", dark)])),
        "contrast too low:\n  dark: color.text.primary on color.bg.window is 1.52, needs 4.5"
    );
}

#[test]
fn every_role_needs_a_high_contrast_mapping() {
    let checks = r#"{"contrast":{"pairs":[]},"windowsHighContrast":{"map":{"color.bg.window":"SystemColorWindowColor"}}}"#;
    assert_eq!(
        message(load_with(&[(CHECKS, checks)])),
        "checks.json: windowsHighContrast.map must name every colour role once; missing [\"color.text.primary\"], unknown []"
    );
}

#[test]
fn a_path_defined_in_two_files_is_refused() {
    let win = r#"{"radius":{"$type":"dimension","window":{"$value":"8px"}},"font":{"family":{"$type":"fontFamily","ui":{"$value":["Segoe UI"]}}},"launcher":{"width":{"$type":"dimension","$value":"700px"}}}"#;
    let mac = r#"{"radius":{"$type":"dimension","window":{"$value":"12px"}},"font":{"family":{"$type":"fontFamily","ui":{"$value":["system"]}}},"launcher":{"width":{"$type":"dimension","$value":"700px"}}}"#;
    assert_eq!(
        message(load_with(&[
            ("platform.mac.tokens.json", mac),
            ("platform.windows.tokens.json", win),
        ])),
        "launcher.width is defined in both size.tokens.json and platform.mac.tokens.json"
    );
}

#[test]
fn a_brand_token_in_the_size_file_is_refused() {
    let size = r#"{"brand":{"$type":"dimension","ink":{"$value":"1px"}}}"#;
    assert_eq!(
        message(load_with(&[(SIZE, size)])),
        "size.tokens.json: brand.ink: colours and the brand group belong in brand.tokens.json or the theme files"
    );
}

#[test]
fn a_brand_file_token_outside_the_brand_group_is_refused() {
    let brand = r##"{"brand":{"$type":"color","ink":{"$value":"#1C1A19"},"white":{"$value":"#FFFFFF"}},"extra":{"$type":"color","x":{"$value":"#000000"}}}"##;
    assert_eq!(
        message(load_with(&[(BRAND, brand)])),
        "brand.tokens.json: extra.x must sit inside the brand group"
    );
}

#[test]
fn bad_literals_name_the_file_and_token() {
    let size = r#"{"launcher":{"$type":"dimension","width":{"$value":"750"}}}"#;
    assert_eq!(
        message(load_with(&[(SIZE, size)])),
        "size.tokens.json: launcher.width: a dimension must end in px"
    );
}

#[test]
fn contrast_math_matches_the_wcag_extremes() {
    assert!((contrast_ratio(0x00_0000, 0xFF_FFFF) - 21.0).abs() < 1e-9);
    assert!((contrast_ratio(0x77_7777, 0x77_7777) - 1.0).abs() < 1e-9);
}

#[test]
fn outputs_are_stable() {
    let texts = |tokens: &Tokens| render(tokens).map(|(_, text)| text);
    assert_eq!(
        texts(&load_with(&[]).unwrap()),
        texts(&load_with(&[]).unwrap())
    );
}

#[test]
fn the_swift_output_carries_the_mac_platform_and_both_themes() {
    let swift = swift(&load_with(&[]).unwrap());
    assert!(swift.contains("static let window: Double = 12"), "{swift}");
    assert!(
        swift.contains("static let window = FlashThemedColor(light: 0xFFFFFF, dark: 0x1C1A19)"),
        "{swift}"
    );
}

#[test]
fn the_xaml_output_carries_the_windows_platform_and_its_high_contrast_resource() {
    let xaml = xaml(&load_with(&[]).unwrap());
    assert!(
        xaml.contains("<CornerRadius x:Key=\"FlashRadiusWindow\">8</CornerRadius>"),
        "{xaml}"
    );
    assert!(
        xaml.contains("<Color x:Key=\"FlashBgWindowColor\">#FF1C1A19</Color>"),
        "{xaml}"
    );
    assert!(
        xaml.contains("ResourceKey=\"SystemColorWindowColor\""),
        "{xaml}"
    );
}

#[test]
fn the_csharp_output_carries_the_windows_platform() {
    let cs = csharp(&load_with(&[]).unwrap());
    assert!(cs.contains("public const double Window = 8;"), "{cs}");
    assert!(
        cs.contains("public static readonly IReadOnlyList<string> Ui = [\"Segoe UI Variable\", \"Segoe UI\"];"),
        "{cs}"
    );
}

#[test]
fn apps_read_roles_never_brand_values() {
    let swift = swift(&load_with(&[]).unwrap());
    assert!(!swift.contains("brand"), "{swift}");
}

#[test]
fn a_key_repeated_in_one_object_is_refused() {
    let checks = r#"{"contrast":{"pairs":[]},"windowsHighContrast":{"map":{"color.bg.window":"SystemColorWindowColor","color.bg.window":"SystemColorButtonFaceColor","color.text.primary":"SystemColorWindowTextColor"}}}"#;
    assert_eq!(
        message(load_with(&[(CHECKS, checks)])),
        "checks.json: key \"color.bg.window\" appears twice in one object"
    );
}

#[test]
fn a_key_in_two_objects_or_inside_a_string_is_no_repeat() {
    assert_eq!(duplicate_key(r#"{"a":{"b":1},"c":{"b":2}}"#), None);
    assert_eq!(duplicate_key(r#"{"a":"{\"b\":1,\"b\":2}"}"#), None);
}

#[test]
fn a_misspelt_dollar_key_is_refused() {
    let size = r#"{"launcher":{"$type":"dimension","width":{"$valu":"750px"}}}"#;
    assert_eq!(
        message(load_with(&[(SIZE, size)])),
        "size.tokens.json: launcher.width has \"$valu\"; a group allows $type and $description (a token needs $value)"
    );
}

#[test]
fn a_child_inside_a_token_is_refused() {
    let size =
        r#"{"launcher":{"$type":"dimension","width":{"$value":"750px","max":{"$value":"900px"}}}}"#;
    assert_eq!(
        message(load_with(&[(SIZE, size)])),
        "size.tokens.json: launcher.width is a token, so \"max\" is not allowed inside it"
    );
}

#[test]
fn a_keyword_name_is_refused() {
    let size = r#"{"space":{"$type":"dimension","default":{"$value":"8px"}}}"#;
    assert_eq!(
        message(load_with(&[(SIZE, size)])),
        "size.tokens.json: name \"default\" is a Swift or C# keyword or type; pick another"
    );
}

/// The refusal every description that is not one line of plain text gets.
const NOT_PLAIN: &str = "size.tokens.json: launcher.width: $description must be one line of plain text, without '|', '<', '>' or '&'";

fn with_description(description: &str) -> String {
    format!(
        r#"{{"launcher":{{"$type":"dimension","width":{{"$value":"750px","$description":"{description}"}}}}}}"#
    )
}

#[test]
fn a_description_must_be_one_line_without_pipes() {
    for bad in ["one\\ntwo", "a | b"] {
        let size = with_description(bad);
        assert_eq!(message(load_with(&[(SIZE, &size)])), NOT_PLAIN, "{bad}");
    }
}

#[test]
fn descriptions_refuse_every_line_break_c_sharp_knows() {
    for bad in ["\\u0085", "\\u2028", "\\u2029", "a < b"] {
        let size = with_description(&format!("x{bad}y"));
        assert_eq!(message(load_with(&[(SIZE, &size)])), NOT_PLAIN, "{bad}");
    }
}

// The generated XAML and the Swift doc comments take a description as it is, so `&` must never
// reach them.
#[test]
fn a_description_with_an_ampersand_is_refused() {
    let size = with_description("fast & small");
    assert_eq!(message(load_with(&[(SIZE, &size)])), NOT_PLAIN);
}

#[test]
fn hex_parses_six_hex_digits() {
    assert_eq!(parse_hex("#a0B1c2").unwrap(), 0x00A0_B1C2);
}

#[test]
fn hex_without_six_hex_digits_is_refused() {
    for bad in ["#FFF", "#GGGGGG", "#+12345", "#-12345"] {
        assert_eq!(
            parse_hex(bad).unwrap_err().to_string(),
            format!("{bad:?} is not #RRGGBB")
        );
    }
}

#[test]
fn a_token_that_is_also_a_group_is_refused() {
    let mac = r#"{"radius":{"$type":"dimension","window":{"$value":"12px"}},"font":{"family":{"$type":"fontFamily","ui":{"$value":["system"]}},"weight":{"$type":"fontWeight","$value":400}}}"#;
    let win = r#"{"radius":{"$type":"dimension","window":{"$value":"8px"}},"font":{"family":{"$type":"fontFamily","ui":{"$value":["Segoe UI"]}},"weight":{"$type":"fontWeight","$value":400}}}"#;
    assert_eq!(
        message(load_with(&[
            ("platform.mac.tokens.json", mac),
            ("platform.windows.tokens.json", win),
        ])),
        "font.weight is a token and also the group of font.weight.medium; rename one"
    );
}

#[test]
fn a_platform_token_may_not_redefine_a_theme_role() {
    let mac = r##"{"radius":{"$type":"dimension","window":{"$value":"12px"}},"font":{"family":{"$type":"fontFamily","ui":{"$value":["system"]}}},"color":{"bg":{"window":{"$type":"color","$value":"#123456"}}}}"##;
    let win = r##"{"radius":{"$type":"dimension","window":{"$value":"8px"}},"font":{"family":{"$type":"fontFamily","ui":{"$value":["Segoe UI"]}}},"color":{"bg":{"window":{"$type":"color","$value":"#123456"}}}}"##;
    assert_eq!(
        message(load_with(&[
            ("platform.mac.tokens.json", mac),
            ("platform.windows.tokens.json", win),
        ])),
        "platform.mac.tokens.json: color.bg.window: colours and the brand group belong in brand.tokens.json or the theme files"
    );
}

#[test]
fn platform_tokens_must_agree_on_type() {
    let win = r#"{"radius":{"$type":"dimension","window":{"$type":"number","$value":8}},"font":{"family":{"$type":"fontFamily","ui":{"$value":["Segoe UI"]}}}}"#;
    assert_eq!(
        message(load_with(&[("platform.windows.tokens.json", win)])),
        "radius.window is dimension in mac but number in windows"
    );
}

#[test]
fn only_the_eight_contrast_theme_colours_are_accepted() {
    let checks = r#"{"contrast":{"pairs":[]},"windowsHighContrast":{"map":{"color.bg.window":"SystemColorFooColor","color.text.primary":"SystemColorWindowTextColor"}}}"#;
    assert_eq!(
        message(load_with(&[(CHECKS, checks)])),
        "checks.json: color.bg.window must map to one of the contrast-theme colours [\"SystemColorWindowColor\", \"SystemColorWindowTextColor\", \"SystemColorHotlightColor\", \"SystemColorGrayTextColor\", \"SystemColorHighlightTextColor\", \"SystemColorHighlightColor\", \"SystemColorButtonTextColor\", \"SystemColorButtonFaceColor\"]"
    );
}

#[test]
fn a_pair_must_keep_its_system_colours_together() {
    let checks = r#"{"contrast":{"pairs":[["color.text.primary","color.bg.window",4.5]]},"windowsHighContrast":{"map":{"color.bg.window":"SystemColorHighlightColor","color.text.primary":"SystemColorWindowTextColor"}}}"#;
    assert_eq!(
        message(load_with(&[(CHECKS, checks)])),
        "checks.json: in high contrast these pairs mix system colours that do not belong together:\n  color.text.primary on color.bg.window becomes SystemColorWindowTextColor on SystemColorHighlightColor"
    );
}

#[test]
fn two_paths_with_one_xaml_key_are_refused() {
    let size = r#"{"launcher":{"$type":"dimension","rowHeight":{"$value":"38px"},"row":{"height":{"$value":"40px"}}}}"#;
    assert_eq!(
        message(load_with(&[(SIZE, size)])),
        "launcher.row.height and launcher.rowHeight both become the XAML key FlashLauncherRowHeight; rename one"
    );
}

#[test]
fn an_escaped_spelling_of_a_key_still_counts_as_a_repeat() {
    let text = "{\"a\":1,\"\\u0061\":2}";
    assert_eq!(duplicate_key(text).as_deref(), Some("a"));
}

#[test]
fn a_font_family_parses_to_its_names() {
    assert_eq!(
        parse_value("fontFamily", &serde_json::json!(["Segoe UI Variable"])).unwrap(),
        Val::Family(vec!["Segoe UI Variable".to_owned()])
    );
}

#[test]
fn a_font_name_that_is_not_plain_is_refused() {
    for bad in [serde_json::json!(["A&B"]), serde_json::json!(["a|b"])] {
        assert_eq!(
            parse_value("fontFamily", &bad).unwrap_err().to_string(),
            "a font name holds ASCII letters, digits, spaces and '-'",
            "{bad}"
        );
    }
}

#[test]
fn an_empty_font_family_is_refused() {
    assert_eq!(
        parse_value("fontFamily", &serde_json::json!([]))
            .unwrap_err()
            .to_string(),
        "a font family is a name or a non-empty list of names"
    );
}

#[test]
fn dimensions_in_px_parse_to_their_value() {
    for (text, value) in [("8px", 8.0), ("0.25px", 0.25), ("750px", 750.0)] {
        assert_eq!(
            parse_value("dimension", &serde_json::json!(text)).unwrap(),
            Val::Dimension(value),
            "{text}"
        );
    }
}

#[test]
fn a_dimension_that_is_not_digits_and_px_is_refused() {
    for bad in ["+8px", "-0px", "1e3px", ".5px", "5.px"] {
        assert_eq!(
            parse_value("dimension", &serde_json::json!(bad))
                .unwrap_err()
                .to_string(),
            format!("{bad:?} is not <digits>[.<digits>]px"),
            "{bad}"
        );
    }
}

#[test]
fn a_dimension_without_px_is_refused() {
    assert_eq!(
        parse_value("dimension", &serde_json::json!("8"))
            .unwrap_err()
            .to_string(),
        "a dimension must end in px"
    );
}

#[test]
fn a_named_weight_parses_to_its_number() {
    assert_eq!(
        parse_value("fontWeight", &serde_json::json!(600)).unwrap(),
        Val::Weight(600)
    );
}

#[test]
fn a_weight_without_a_name_on_both_platforms_is_refused() {
    assert_eq!(
        parse_value("fontWeight", &serde_json::json!(450))
            .unwrap_err()
            .to_string(),
        format!("font weight 450 is not one of {WEIGHTS:?}")
    );
}

#[test]
fn structure_mistakes_are_refused() {
    let cases = [
        (
            r#"{"launcher":{"$type":3,"width":{"$value":"750px"}}}"#,
            "size.tokens.json: launcher: $type must be a string",
        ),
        (
            r#"{"launcher":{"$type":"dimension","width":{}}}"#,
            "size.tokens.json: launcher.width has neither $value nor tokens inside it",
        ),
        (
            r#"{"any":{"$type":"dimension","width":{"$value":"750px"}}}"#,
            "size.tokens.json: name \"any\" is a Swift or C# keyword or type; pick another",
        ),
        (
            r#"{"gap":{"$type":"dimension","gap":{"$value":"8px"}}}"#,
            "size.tokens.json: \"gap\" repeats its group's name; pick another",
        ),
    ];
    for (size, expected) in cases {
        assert_eq!(message(load_with(&[(SIZE, size)])), expected, "{size}");
    }
}

#[test]
fn only_the_dark_theme_describes_roles() {
    let light = r#"{"color":{"$type":"color","bg":{"window":{"$value":"{brand.white}","$description":"x"}},"text":{"primary":{"$value":"{brand.ink}"}}}}"#;
    assert_eq!(
        message(load_with(&[("theme.light.tokens.json", light)])),
        "theme.light.tokens.json: color.bg.window: describe colour roles in theme.dark.tokens.json only"
    );
}

/// A check file with one primary-text-on-window pair (`kind` appended to it) whose text maps
/// to Highlight in high contrast.
fn highlight_text_checks(min: &str, kind: &str) -> String {
    format!(
        r#"{{"contrast":{{"pairs":[["color.text.primary","color.bg.window",{min}{kind}]]}},"windowsHighContrast":{{"map":{{"color.bg.window":"SystemColorWindowColor","color.text.primary":"SystemColorHighlightColor"}}}}}}"#
    )
}

#[test]
fn a_glyph_may_be_highlight_on_window() {
    assert!(load_with(&[(CHECKS, &highlight_text_checks("3.0", ",\"glyph\""))]).is_ok());
}

#[test]
fn text_may_not_be_highlight_on_window() {
    assert_eq!(
        message(load_with(&[(CHECKS, &highlight_text_checks("3.0", ""))])),
        "checks.json: in high contrast these pairs mix system colours that do not belong together:\n  color.text.primary on color.bg.window becomes SystemColorHighlightColor on SystemColorWindowColor"
    );
}

// Highlight on Window would be refused as text; a fill pair names two surfaces, and in high
// contrast a selected row is Highlight with HighlightText, which the text pairs check.
#[test]
fn a_fill_pair_skips_the_high_contrast_pairing() {
    assert!(load_with(&[(CHECKS, &highlight_text_checks("1.1", ",\"fill\""))]).is_ok());
}

#[test]
fn a_fill_pair_is_held_to_its_floor() {
    assert_eq!(
        message(load_with(&[(
            CHECKS,
            &highlight_text_checks("40.0", ",\"fill\"")
        )])),
        "contrast too low:\n  dark: color.text.primary on color.bg.window is 17.34, needs 40\n  light: color.text.primary on color.bg.window is 17.34, needs 40"
    );
}

#[test]
fn a_pair_of_an_unknown_kind_is_refused() {
    assert_eq!(
        message(load_with(&[(
            CHECKS,
            &highlight_text_checks("1.1", ",\"edge\"")
        )])),
        "checks.json: each pair is [text, background, minimum], [glyph, background, minimum, \"glyph\"], [fill, background, minimum, \"fill\"], [text, background, minimum, \"dark\"], or [text, background, minimum, \"light\"]"
    );
}

#[test]
fn a_dark_scoped_pair_checks_dark_and_skips_light() {
    let dark = r##"{"color":{"$type":"color","bg":{"window":{"$value":"#2E3440"}},"text":{"primary":{"$value":"#F8AF8F"}}}}"##;
    let light = r##"{"color":{"$type":"color","bg":{"window":{"$value":"#2E3440"}},"text":{"primary":{"$value":"#BF440D"}}}}"##;
    let checks = r#"{"contrast":{"pairs":[["color.text.primary","color.bg.window",4.5,"dark"]]},"windowsHighContrast":{"map":{"color.bg.window":"SystemColorWindowColor","color.text.primary":"SystemColorWindowTextColor"}}}"#;
    assert!(
        load_with(&[
            ("theme.dark.tokens.json", dark),
            ("theme.light.tokens.json", light),
            (CHECKS, checks),
        ])
        .is_ok()
    );
    let too_dim = r##"{"color":{"$type":"color","bg":{"window":{"$value":"#2E3440"}},"text":{"primary":{"$value":"#F27036"}}}}"##;
    assert_eq!(
        message(load_with(&[
            ("theme.dark.tokens.json", too_dim),
            ("theme.light.tokens.json", light),
            (CHECKS, checks),
        ])),
        "contrast too low:\n  dark: color.text.primary on color.bg.window is 4.25, needs 4.5"
    );
}

#[test]
fn csharp_colours_carry_their_high_contrast_resource() {
    let cs = csharp(&load_with(&[]).unwrap());
    assert!(
        cs.contains("new(0xFFFFFF, 0x1C1A19, \"SystemColorWindowColor\")"),
        "{cs}"
    );
}
