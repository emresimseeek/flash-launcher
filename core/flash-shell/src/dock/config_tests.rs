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
            "enabled": true, "edge": "Left", "monitors": "All", "icon_size": 56, "spacing": 4,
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
    assert!((d.icon_size - 56.0).abs() < 1e-6);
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
            transparency: Some(true)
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
