use serde_json::json;

use super::*;

#[test]
fn empty_settings_are_the_defaults() {
    let c = ShellConfig::read(&json!({}));
    assert_eq!(c, ShellConfig::default());
    assert!(!c.dock.enabled);
    assert_eq!(c.theme.dark, None);
}

#[test]
fn the_host_shape_reads_back() {
    let c = ShellConfig::read(&json!({
        "dock": {
            "enabled": true, "edge": "Left", "monitors": "All", "icon_size": 40, "spacing": 4,
            "magnify": true, "magnification": 0.5, "auto_hide": "Smart", "reserve": true,
            "hide_taskbar": true, "recycle_bin": false, "glass": "TrueBlack", "glass_opacity": 0.7,
            "pins": [
                {"target": "C:\\Apps\\a.exe", "match": "C:\\Apps\\A.EXE", "label": "A", "icon": "C:\\i\\a.png"},
                {"target": "shell:AppsFolder\\B!App", "match": "B!App", "label": "B"}
            ],
            "icons": {"b!app": "C:\\i\\b.png"},
            "stacks": ["C:\\Users\\x\\Downloads"]
        },
        "theme": {"dark": false, "transparency": true}
    }));
    let d = &c.dock;
    assert!(d.enabled);
    assert_eq!(d.edge, Edge::Left);
    assert_eq!(d.monitors, MonitorMode::All);
    assert!((d.icon_size - 40.0).abs() < 1e-6);
    assert!((d.magnification - 0.5).abs() < 1e-6);
    assert_eq!(d.auto_hide, AutoHide::Smart);
    assert!(d.reserve && d.hide_taskbar && !d.recycle_bin);
    assert_eq!(d.glass, SurfaceMode::TrueBlack);
    assert_eq!(d.pins.len(), 2);
    assert_eq!(d.pins[0].key, "c:\\apps\\a.exe");
    assert_eq!(d.pins[0].icon.as_deref(), Some("C:\\i\\a.png"));
    assert_eq!(d.pins[1].icon.as_deref(), Some("C:\\i\\b.png"));
    assert_eq!(d.stacks, vec!["C:\\Users\\x\\Downloads".to_owned()]);
    assert_eq!(
        c.theme,
        Theme {
            dark: Some(false),
            transparency: Some(true),
            accent: None,
        }
    );
}

#[test]
fn bad_values_keep_defaults_or_clamp() {
    let d = ShellConfig::read(&json!({"dock": {
        "enabled": "yes", "edge": "Top", "icon_size": 1000, "spacing": -5,
        "magnification": 9, "auto_hide": 3, "glass_opacity": -1,
        "pins": [{"target": ""}, {"label": "no target"}, 5,
                 {"target": "a.exe"}, {"target": "A.EXE"}],
        "stacks": ["", "C:\\x", "c:\\X", 7]
    }}))
    .dock;
    assert!(!d.enabled);
    assert_eq!(d.edge, Edge::Bottom);
    assert!((d.icon_size - ICON_SIZE.2).abs() < 1e-6);
    assert!(d.spacing.abs() < 1e-6);
    assert!((d.magnification - MAGNIFICATION.1).abs() < 1e-6);
    assert_eq!(d.auto_hide, AutoHide::Never);
    assert_eq!(d.monitors, MonitorMode::All);
    assert!(d.glass_opacity.abs() < 1e-6);
    // Duplicate keys collapse; empty targets are skipped.
    assert_eq!(d.pins.len(), 1);
    assert_eq!(d.stacks.len(), 1);
}

#[test]
fn magnify_off_means_no_magnification() {
    let d = ShellConfig::read(&json!({"dock": {"magnify": false, "magnification": 0.5}})).dock;
    assert!(d.magnification.abs() < 1e-6);
}

#[test]
fn shell_buttons_effects_and_genie_read_back() {
    let c = ShellConfig::read(&json!({
        "dock": {
            "start_button": true, "file_explorer_button": true, "search_button": true, "task_view_button": false,
            "show_desktop_button": true, "tray_button": true, "tray_peek": true,
            "search_opens": "Windows",
            "icon_animation": "Playful", "genie": true,
            "effects": {"mouseover": "Spin", "attention": "None", "launch": "Nope"}
        }
    }));
    let d = &c.dock;
    assert_eq!(
        d.buttons,
        Buttons {
            start: true,
            file_explorer: true,
            search: true,
            task_view: false,
            show_desktop: true,
            tray: true,
        }
    );
    assert!(d.tray_peek);
    assert_eq!(d.search, SearchTarget::Windows);
    assert_eq!(d.animation, Preset::Playful);
    assert!(d.genie);
    let hover = d.effect(Trigger::Mouseover);
    assert_eq!(hover.effect, Effect::Spin);
    assert!((hover.seconds - Preset::Playful.spec(Trigger::Mouseover).seconds).abs() < 1e-6);
    assert_eq!(d.effect(Trigger::Attention).effect, Effect::None);
    // An unknown name keeps the preset's choice.
    assert_eq!(
        d.effect(Trigger::Launch),
        Preset::Playful.spec(Trigger::Launch)
    );
}

#[test]
fn new_fields_default_when_missing_or_mistyped() {
    let c = ShellConfig::read(&json!({
        "dock": {"start_button": "yes", "file_explorer_button": 1, "search_opens": 3, "icon_animation": "Wild", "genie": 1}
    }));
    let d = &c.dock;
    assert_eq!(d.buttons, Buttons::NONE);
    assert_eq!(d.search, SearchTarget::Flash);
    assert_eq!(d.animation, Preset::Subtle);
    assert!(!d.genie);
    assert_eq!(d.effect(Trigger::Mouseover).effect, Effect::None);
    assert_eq!(d.effect(Trigger::Launch).effect, Effect::Bounce);
}

#[test]
fn a_per_event_pick_on_a_quiet_preset_gets_a_default_timing() {
    let c = ShellConfig::read(&json!({
        "dock": {"icon_animation": "Off", "effects": {"restore": "Pulse"}}
    }));
    let r = c.dock.effect(Trigger::Restore);
    assert_eq!(r.effect, Effect::Pulse);
    assert!((r.seconds - 0.5).abs() < 1e-6 && r.repeat == 1);
    assert_eq!(c.dock.effect(Trigger::Launch).effect, Effect::None);
}

#[test]
fn island_and_top_bar_read_with_defaults_for_what_is_missing() {
    let c = ShellConfig::read(&serde_json::json!({
        "island": {"enabled": true, "hide_idle": false},
        "top_bar": {"enabled": true, "reserve": true, "chips": {"clock": false, "weather": true}}
    }));
    assert!(c.island.enabled && !c.island.hide_idle && c.island.hover_expand && c.island.ambient);
    assert!(c.top_bar.enabled && c.top_bar.reserve && c.top_bar.app_name);
    assert!(!c.top_bar.shows(crate::chips::model::Chip::Clock));
    assert!(c.top_bar.shows(crate::chips::model::Chip::Weather));
    assert!(
        c.top_bar.shows(crate::chips::model::Chip::Audio),
        "a chip not mentioned keeps its default"
    );
    assert!(!c.top_bar.shows(crate::chips::model::Chip::Telemetry));
    let none = ShellConfig::read(&serde_json::json!({}));
    assert!(!none.island.enabled && !none.top_bar.enabled);
}

#[test]
fn a_dock_hides_the_taskbar_unless_told_not_to() {
    let on = ShellConfig::read(&serde_json::json!({"dock": {"enabled": true}})).dock;
    assert!(on.hide_taskbar);
    let kept =
        ShellConfig::read(&serde_json::json!({"dock": {"enabled": true, "hide_taskbar": false}}))
            .dock;
    assert!(!kept.hide_taskbar);
}

#[test]
fn the_accent_reads_from_hex() {
    let c = ShellConfig::read(&json!({"theme": {"dark": false, "accent": "#4C8DFF"}}));
    assert_eq!(c.theme.accent, Some([0x4C, 0x8D, 0xFF]));
    assert_eq!(c.theme.dark, Some(false));
    assert_eq!(hex_rgb("4C8DFF"), None);
    assert_eq!(hex_rgb("#4C8DF"), None);
    assert_eq!(hex_rgb("#GG0000"), None);
}
