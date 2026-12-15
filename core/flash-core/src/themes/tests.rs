//! Hermetic tests for Theme Studio, `.flashtheme` v1 schema, WCAG 2.1 AA contrast, and storage.

use std::collections::BTreeMap;

use super::contrast::{contrast_ratio, evaluate_contrast};
use super::schema::{
    ALL_COLOR_ROLES, THEME_FORMAT, THEME_VERSION, ThemeDocument, ThemeGlass, ThemePaletteInput,
};
use super::store::ThemeStore;

fn sample_dark_theme(id: &str) -> ThemeDocument {
    ThemeDocument {
        format: THEME_FORMAT.to_owned(),
        version: THEME_VERSION,
        id: id.to_owned(),
        name: "Obsidian Ember".to_owned(),
        author: "Flash Team".to_owned(),
        appearance: "dark".to_owned(),
        glass: ThemeGlass {
            opacity: 0.76,
            tint_alpha: 0.14,
            blur_style: "regular".to_owned(),
        },
        palette: ThemePaletteInput {
            surface: "#12141A".to_owned(),
            surface_elevated: "#1C2029".to_owned(),
            border: "#343B4D".to_owned(),
            text_primary: "#F5F7FA".to_owned(),
            text_secondary: "#B8C0D0".to_owned(),
            accent: "#FF5E3A".to_owned(),
            status_danger: Some("#FF5C5C".to_owned()),
            status_success: Some("#4CD964".to_owned()),
            status_warning: Some("#FFC145".to_owned()),
            overrides: BTreeMap::new(),
        },
    }
}

#[test]
fn contrast_ratio_matches_wcag_reference_values() {
    let bw = contrast_ratio(0xFF_FFFF, 0x00_0000);
    assert!(
        (bw - 21.0).abs() < 0.01,
        "white/black should be 21:1, got {bw}"
    );
    let same = contrast_ratio(0x33_6699, 0x33_6699);
    assert!((same - 1.0).abs() < 0.001, "identical colors should be 1:1");
}

#[test]
fn resolve_derives_all_31_roles_and_passes_wcag_aa() {
    let doc = sample_dark_theme("obsidian_ember");
    let preview = doc.preview().expect("preview should succeed");
    assert_eq!(preview.resolved.roles.len(), ALL_COLOR_ROLES.len());
    assert_eq!(preview.resolved.roles_rgb.len(), 31);
    assert!(preview.resolved.is_dark);
    assert!(
        preview.contrast.passes_aa,
        "expected AA pass: {:?}",
        preview.contrast
    );
    for role in ALL_COLOR_ROLES {
        assert!(
            preview.resolved.roles.contains_key(*role),
            "missing role {role}"
        );
    }
}

#[test]
fn low_contrast_theme_fails_wcag_aa_report_but_still_resolves() {
    let mut doc = sample_dark_theme("muted_gray");
    doc.palette.text_primary = "#252932".to_owned();
    doc.palette.text_secondary = "#1F222B".to_owned();
    let preview = doc.preview().expect("preview should still resolve");
    assert!(!preview.contrast.passes_aa);
    assert!(
        preview
            .contrast
            .checks
            .iter()
            .any(|c| !c.advisory && !c.pass)
    );
}

#[test]
fn rejects_builtin_slugs_traversal_and_bad_hex() {
    for reserved in [
        "system",
        "default",
        "flash_classic",
        "midnight",
        "sunset",
        "light",
    ] {
        let doc = sample_dark_theme(reserved);
        assert!(
            doc.validate_and_normalize().is_err(),
            "{reserved} must be rejected"
        );
    }
    let traversal = sample_dark_theme("../evil");
    assert!(traversal.validate_and_normalize().is_err());

    let mut bad_hex = sample_dark_theme("bad_hex");
    bad_hex.palette.accent = "not-a-color".to_owned();
    assert!(bad_hex.validate_and_normalize().is_err());
}

#[test]
fn store_save_list_export_import_and_delete_roundtrip() {
    let tmp = flash_testkit::Scratch::new("flash-core", "themes_roundtrip");
    let store = ThemeStore::new(tmp.path());
    assert_eq!(store.list().unwrap().len(), 0);

    let doc = sample_dark_theme("nordic_night");
    let saved = store.save(&doc).unwrap();
    assert_eq!(saved.id, "nordic_night");
    assert!(saved.passes_aa);

    let list = store.list().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "nordic_night");

    let exported = store.export("nordic_night").unwrap();
    assert_eq!(exported.file_name, "nordic_night.flashtheme");

    store.delete("nordic_night").unwrap();
    assert_eq!(store.list().unwrap().len(), 0);

    let imported = store.import_json(&exported.json).unwrap();
    assert_eq!(imported.id, "nordic_night");
    assert_eq!(imported.name, "Obsidian Ember");
}

#[test]
fn overrides_replace_derived_role() {
    let mut doc = sample_dark_theme("custom_card");
    doc.palette
        .overrides
        .insert("bg_card".to_owned(), "#222836".to_owned());
    let resolved = doc.resolve().unwrap();
    assert_eq!(
        resolved.roles.get("bg_card").map(String::as_str),
        Some("#222836")
    );
    let report = evaluate_contrast(&resolved);
    assert!(report.passes_aa);
}
