//! Unit tests for M6a Rich UI surfaces: split-view row detail, sections, filter dropdown,
//! empty views, pagination, V3 20-action lists + `activate_plugin_action`, reserved shortcut
//! stripping, `EXTERNAL_PAGE_ROWS` Action3..8 & `Scope::PluginPage` search forwarding, and
//! live toast / HUD events.

use std::sync::Arc;

use flash_plugin_host::PluginToast;
use flash_plugin_protocol::pages::{GridCellStyle, Layout};
use flash_plugin_protocol::rich_ui::{
    BadgeTone, CheckedRowMetric, EmptyView, FilterOption, ListFilter, Pagination, RowBadge,
    RowDetail,
};
use flash_plugin_protocol::row::{Action as PluginAction, CheckedRow};

use super::layout::{RichLayoutExtras, build_block_layout_rich};
use super::scope::push_row_actions_for;
use super::test_support::{FakeHost, deps, path_str, plugin_folder};
use super::wiring::DiskManifests;
use crate::abi::{Pick, Scope};
use crate::abi_pages::{
    LAYOUT_FLAG_CELL_GLYPH, LAYOUT_FLAG_CELL_SWATCH, LAYOUT_FLAG_DYNAMIC_PAGE,
    LAYOUT_FLAG_HAS_EMPTY_VIEW, LAYOUT_FLAG_HAS_FILTER, LAYOUT_FLAG_HAS_MORE,
    LAYOUT_FLAG_SPLIT_VIEW, LAYOUT_ITEM_LIGHT_INK, LayoutKind, LayoutRecordKind,
};
use crate::action::Action;
use crate::core::{Core, CoreConfig, Event};
use crate::lists::{ROW_ACTION_RECORD_LEN, ROW_ACTION_RECORD_V3_LEN, row_actions_block};
use crate::row_actions::{ActionsOut, RowPlace, ShortcutKey, parse_plugin_shortcut};
use crate::search::SearchRequest;

fn sample_row(id: &str, section: Option<&str>, n_actions: usize) -> CheckedRow {
    let actions = (0..n_actions)
        .map(|i| PluginAction::CopyText {
            title: format!("Action {i}"),
            destructive: i == n_actions - 1,
            text: format!("val-{i}"),
            meta: flash_plugin_protocol::rich_ui::ActionMeta {
                section: (i >= 2).then(|| "More".to_owned()),
                icon: Some("copy".to_owned()),
                shortcut: (i == 3).then(|| "cmd+shift+d".to_owned()),
                confirm: (i == n_actions - 1).then(|| {
                    flash_plugin_protocol::rich_ui::ActionConfirm {
                        title: "Confirm?".to_owned(),
                        message: Some("Proceed".to_owned()),
                        primary: Some("Do it".to_owned()),
                    }
                }),
            },
        })
        .collect();
    CheckedRow {
        id: id.to_owned(),
        title: format!("Row {id}"),
        subtitle: Some("Sub".to_owned()),
        accessory: None,
        image: None,
        start: None,
        end: None,
        all_day: false,
        section: section.map(ToOwned::to_owned),
        icon: Some("code".to_owned()),
        badges: vec![RowBadge {
            text: "Open".to_owned(),
            tone: BadgeTone::Success,
            icon: Some("check".to_owned()),
        }],
        detail: Some(RowDetail {
            markdown: "# Detail\nBody".to_owned(),
            metadata: Vec::new(),
        }),
        metric: None,
        color: None,
        glyph: None,
        visual: None,
        cell: None,
        indent: 0,
        disclosure: flash_plugin_protocol::visuals::RowDisclosure::None,
        actions,
    }
}

#[test]
fn rich_layout_emits_split_view_sections_badges_filter_empty_and_pagination() {
    let rows = vec![
        sample_row("a", Some("Pinned"), 2),
        sample_row("b", Some("Pinned"), 2),
        sample_row("c", Some("Other"), 2),
    ];
    let filter = ListFilter {
        placeholder: Some("State".to_owned()),
        options: vec![
            FilterOption {
                value: "open".to_owned(),
                title: "Open".to_owned(),
            },
            FilterOption {
                value: "closed".to_owned(),
                title: "Closed".to_owned(),
            },
        ],
        selected: Some("open".to_owned()),
        style: flash_plugin_protocol::visuals::FilterStyle::Dropdown,
    };
    let empty = EmptyView {
        title: "Nothing here".to_owned(),
        description: Some("Change filter".to_owned()),
        icon: Some("check".to_owned()),
    };
    let pg = Pagination {
        has_more: true,
        cursor: Some("cur-2".to_owned()),
    };
    let (info, recs) = build_block_layout_rich(
        &Layout::List { split_view: true },
        &rows,
        0,
        None,
        false,
        RichLayoutExtras {
            filter: Some(&filter),
            empty_view: Some(&empty),
            pagination: Some(&pg),
            hero: None,
            window: None,
            dynamic_page: true,
            rich_ui_enabled: true,
            ..RichLayoutExtras::default()
        },
    );
    assert_ne!(info.flags & LAYOUT_FLAG_SPLIT_VIEW, 0);
    assert_ne!(info.flags & LAYOUT_FLAG_HAS_FILTER, 0);
    assert_ne!(info.flags & LAYOUT_FLAG_HAS_EMPTY_VIEW, 0);
    assert_ne!(info.flags & LAYOUT_FLAG_HAS_MORE, 0);
    assert_ne!(info.flags & LAYOUT_FLAG_DYNAMIC_PAGE, 0);
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::Section && r.text == "Pinned" && r.count == 2)
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::Section && r.text == "Other" && r.row == 2)
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::Badge && r.text == "Open" && r.flags == 2)
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::RowIcon && r.image_ref == "code")
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::FilterPlaceholder && r.text == "State")
    );
    assert!(
        recs.iter().any(|r| r.kind == LayoutRecordKind::FilterOption
            && r.row == 1
            && r.image_ref == "open")
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::EmptyState
                && r.text == "Nothing here\nChange filter")
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::PaginationCursor && r.text == "cur-2")
    );
}

#[test]
fn api_1_13_dashboard_hero_metrics_and_sparklines() {
    let mut dl = sample_row("download", None, 1);
    dl.metric = Some(CheckedRowMetric {
        value: "412.6 Mbps".to_owned(),
        progress_permille: Some(825),
        tone: BadgeTone::Accent,
        sparkline: vec![0, 500, 1000],
    });
    let mut ul = sample_row("upload", None, 1);
    ul.metric = Some(CheckedRowMetric {
        value: "94.2 Mbps".to_owned(),
        progress_permille: None,
        tone: BadgeTone::Success,
        sparkline: Vec::new(),
    });
    let rows = vec![dl.clone(), ul.clone()];

    // Dashboard emits columns (default 3 when None, clamped 2..=4), Hero, Metric, and Sparkline.
    let (info, recs) = build_block_layout_rich(
        &Layout::Dashboard { columns: Some(3) },
        &rows,
        0,
        None,
        false,
        RichLayoutExtras {
            hero: Some("download"),
            rich_ui_enabled: true,
            ..RichLayoutExtras::default()
        },
    );
    assert_eq!(info.kind, LayoutKind::Dashboard);
    assert_eq!(info.columns, 3);
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::Hero && r.row == 0)
    );
    assert!(recs.iter().any(|r| {
        r.kind == LayoutRecordKind::Metric
            && r.row == 0
            && r.flags == BadgeTone::Accent.as_u32()
            && r.count == 826
            && r.text == "412.6 Mbps"
    }));
    assert!(recs.iter().any(|r| {
        r.kind == LayoutRecordKind::Sparkline
            && r.row == 0
            && r.flags == BadgeTone::Accent.as_u32()
            && r.count == 3
            && r.text == "0,500,1000"
    }));
    assert!(recs.iter().any(|r| {
        r.kind == LayoutRecordKind::Metric
            && r.row == 1
            && r.flags == BadgeTone::Success.as_u32()
            && r.count == 0
            && r.text == "94.2 Mbps"
    }));

    // On List, Hero is emitted and only the hero row keeps its metric; non-hero metrics are dropped.
    let (list_info, list_recs) = build_block_layout_rich(
        &Layout::List { split_view: false },
        &rows,
        0,
        None,
        false,
        RichLayoutExtras {
            hero: Some("download"),
            rich_ui_enabled: true,
            ..RichLayoutExtras::default()
        },
    );
    assert_eq!(list_info.kind, LayoutKind::List);
    assert!(
        list_recs
            .iter()
            .any(|r| r.kind == LayoutRecordKind::Hero && r.row == 0)
    );
    assert!(
        list_recs
            .iter()
            .any(|r| r.kind == LayoutRecordKind::Metric && r.row == 0)
    );
    assert!(
        !list_recs
            .iter()
            .any(|r| r.kind == LayoutRecordKind::Metric && r.row == 1)
    );

    // On List without hero, all row metrics are dropped silently.
    let (_, plain_recs) = build_block_layout_rich(
        &Layout::List { split_view: false },
        &rows,
        0,
        None,
        false,
        RichLayoutExtras {
            hero: None,
            rich_ui_enabled: true,
            ..RichLayoutExtras::default()
        },
    );
    assert!(!plain_recs.iter().any(|r| r.kind == LayoutRecordKind::Hero));
    assert!(
        !plain_recs
            .iter()
            .any(|r| r.kind == LayoutRecordKind::Metric)
    );
}

#[test]
fn api_1_13_grid_swatch_and_glyph_cell_styles() {
    // Grid cellStyle=swatch sets CELL_SWATCH flag and computes WCAG LIGHT_INK per item.
    let mut dark_swatch = sample_row("dark", None, 1);
    dark_swatch.color = Some("#1E3A8A".to_owned());
    let mut light_swatch = sample_row("light", None, 1);
    light_swatch.color = Some("#FFF1F2".to_owned());
    let (sw_info, sw_recs) = build_block_layout_rich(
        &Layout::Grid {
            columns: Some(6),
            aspect: None,
            fit: None,
            cell_style: GridCellStyle::Swatch,
        },
        &[dark_swatch, light_swatch],
        0,
        None,
        false,
        RichLayoutExtras {
            rich_ui_enabled: true,
            ..RichLayoutExtras::default()
        },
    );
    assert_eq!(sw_info.kind, LayoutKind::Grid);
    assert_ne!(sw_info.flags & LAYOUT_FLAG_CELL_SWATCH, 0);
    assert_eq!(sw_info.flags & LAYOUT_FLAG_CELL_GLYPH, 0);
    assert!(sw_recs.iter().any(|r| {
        r.kind == LayoutRecordKind::Item
            && r.row == 0
            && r.image_ref == "#1E3A8A"
            && (r.flags & LAYOUT_ITEM_LIGHT_INK) != 0
    }));
    assert!(sw_recs.iter().any(|r| {
        r.kind == LayoutRecordKind::Item
            && r.row == 1
            && r.image_ref == "#FFF1F2"
            && (r.flags & LAYOUT_ITEM_LIGHT_INK) == 0
    }));

    // Grid cellStyle=glyph sets CELL_GLYPH flag and stores glyph text in Item.text.
    let mut glyph_row = sample_row("cmd", None, 1);
    glyph_row.glyph = Some("⌘".to_owned());
    let (gl_info, gl_recs) = build_block_layout_rich(
        &Layout::Grid {
            columns: Some(6),
            aspect: None,
            fit: None,
            cell_style: GridCellStyle::Glyph,
        },
        &[glyph_row],
        0,
        None,
        false,
        RichLayoutExtras {
            rich_ui_enabled: true,
            ..RichLayoutExtras::default()
        },
    );
    assert_ne!(gl_info.flags & LAYOUT_FLAG_CELL_GLYPH, 0);
    assert!(gl_recs.iter().any(|r| {
        r.kind == LayoutRecordKind::Item && r.row == 0 && r.text == "⌘" && r.image_ref.is_empty()
    }));
}

#[test]
fn row_actions_v3_and_reserved_shortcut_stripping() {
    // Reserved shortcuts are stripped; custom safe shortcuts parse cleanly.
    assert!(parse_plugin_shortcut("cmd+k").is_none());
    assert!(parse_plugin_shortcut("cmd+p").is_none());
    assert!(parse_plugin_shortcut("cmd+1").is_none());
    assert!(parse_plugin_shortcut("enter").is_none());
    assert!(parse_plugin_shortcut("tab").is_none());
    let ok = parse_plugin_shortcut("cmd+shift+d").expect("safe shortcut");
    assert_eq!(ok.key, ShortcutKey::Letter(b'D'));
    let f5 = parse_plugin_shortcut("f5").expect("f5 shortcut");
    assert_eq!(f5.key, ShortcutKey::Function(5));

    // 12 actions encode as V3 (96-byte records); plain built-in row keeps V2 (52-byte records).
    let row = sample_row("x", None, 12);
    let mut out = ActionsOut::new(RowPlace::Search, false);
    push_row_actions_for(&row, true, &mut out);
    let out_actions = out.finish();
    assert_eq!(out_actions.len(), 12);
    let v3_block = row_actions_block(&out_actions).expect("v3 block");
    let rec_size = u32::from_le_bytes(v3_block[8..12].try_into().unwrap()) as usize;
    assert_eq!(rec_size, ROW_ACTION_RECORD_V3_LEN);

    let mut plain = ActionsOut::new(RowPlace::Search, false);
    plain.push(crate::row_actions::RowAction::activate_unkeyed(
        Pick::Primary,
        "Open",
        "Open",
    ));
    let plain_actions = plain.finish();
    let v2_block = row_actions_block(&plain_actions).expect("v2 block");
    let v2_size = u32::from_le_bytes(v2_block[8..12].try_into().unwrap()) as usize;
    assert_eq!(v2_size, ROW_ACTION_RECORD_LEN);
}

#[test]
fn core_m6a_split_view_detail_action_index_plugin_page_and_toast() {
    let dir = flash_testkit::Scratch::new("core", "m6a_rich_ui");
    let root = flash_testkit::Scratch::new("core", "m6a_rich_ui_plugins");
    let manifest = r#"{
        "id": "acme/rich",
        "name": "Rich",
        "version": "1.0.0",
        "description": "Rich UI demo",
        "author": "Acme",
        "api": "1.0",
        "runtime": "node",
        "main": "main.mts"
    }"#;
    let folder = plugin_folder(root.path(), "rich", manifest);
    let fake_host = Arc::new(FakeHost::default());
    let (tx, rx) = std::sync::mpsc::channel();
    let sink: crate::core::EventSink = Arc::new(move |ev| {
        let _ = tx.send(ev);
    });

    let core = Core::with_external(
        CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(sink),
            plugin_views: true,
            plugin_rich_ui: true,
            ..CoreConfig::default()
        },
        deps(&fake_host, Arc::new(DiskManifests)),
    )
    .expect("core");
    core.plugin_install(path_str(&folder)).expect("install");

    // Feed a rich query reply with 10 actions + split-view detail + push list page.
    let mut acts = Vec::new();
    for i in 0..10 {
        acts.push(format!(
            r#"{{"kind":"copyText","title":"Copy {i}","text":"v{i}"}}"#
        ));
    }
    let query_json = format!(
        r###"{{"layout":{{"kind":"list","splitView":true}},"rows":[{{"id":"r1","title":"Item One","detail":{{"markdown":"## Hello\nWorld"}},"actions":[{}]}}]}}"###,
        acts.join(",")
    );
    core.test_plugin_feed("acme/rich", "query", &query_json)
        .expect("feed query");

    let qno = core
        .search(&SearchRequest {
            text: "",
            scope: Scope::Plugin,
            limit: 10,
            offset: 0,
            plugin: "acme/rich",
            clip_kinds: 0,
            tag: "",
        })
        .expect("search");
    let block_no = wait_results_block(&rx, qno);

    // Lazy split-view row detail compiles cleanly.
    let doc_bytes = core
        .plugin_row_detail(qno, block_no, 0)
        .expect("row detail");
    assert!(!doc_bytes.is_empty());

    // 10th action (index 9, beyond 8-pick limit) activates cleanly via `activate_plugin_action`.
    let tenth_result = core
        .activate_plugin_action(qno, block_no, 0, 9)
        .expect("activate index 9");
    assert_eq!(tenth_result, Action::CopyText("v9".to_owned()));

    // Push a List page with 4 actions and verify BOTH `Scope::PluginPage` search forwarding AND `Pick::Action4` work!
    let page_json = r#"{"then":{"kind":"push","view":{"kind":"list","id":"sub","title":"Sub","rows":[{"id":"p1","title":"Page Row","actions":[{"kind":"copyText","title":"A1","text":"1"},{"kind":"copyText","title":"A2","text":"2"},{"kind":"copyText","title":"A3","text":"3"},{"kind":"copyText","title":"A4","text":"4"}]}]}}}"#;
    core.test_plugin_feed("acme/rich", "action", page_json)
        .expect("feed push");
    let pqno = core
        .search(&SearchRequest {
            text: "",
            scope: Scope::PluginPage,
            limit: 10,
            offset: 0,
            plugin: "acme/rich",
            clip_kinds: 0,
            tag: "",
        })
        .expect("page search");
    let pblock = wait_results_block(&rx, pqno);
    let page_act4 = core
        .activate(pqno, pblock, 0, Pick::Action4)
        .expect("Action4 on EXTERNAL_PAGE_ROWS");
    assert_eq!(page_act4, Action::CopyText("4".to_owned()));

    // Live toast / HUD notification arrives via `Event::PluginToast`.
    fake_host.events().plugin_toast(
        "acme/rich",
        PluginToast {
            id: "t-1".to_owned(),
            style: 2,
            is_hud: false,
            title: "Syncing".to_owned(),
            message: "Step 1".to_owned(),
            icon: String::new(),
        },
    );
    assert_toast_received(&rx, "t-1", "Syncing");
    core.shutdown();
}

fn assert_toast_received(rx: &std::sync::mpsc::Receiver<Event>, want_id: &str, want_title: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        if let Ok(Event::PluginToast(t)) = rx.recv_timeout(std::time::Duration::from_millis(50))
            && t.id == want_id
            && t.title == want_title
        {
            return;
        }
    }
    panic!("expected Event::PluginToast id={want_id} title={want_title}");
}

fn wait_results_block(rx: &std::sync::mpsc::Receiver<Event>, want_qno: u64) -> u64 {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if let Ok(Event::Results(block)) = rx.recv_timeout(std::time::Duration::from_millis(50)) {
            let qno = u64::from_le_bytes(block[8..16].try_into().unwrap());
            let bno = u64::from_le_bytes(block[24..32].try_into().unwrap());
            if qno == want_qno {
                return bno;
            }
        }
    }
    panic!("timed out waiting for block of query {want_qno}");
}

#[test]
fn window_preset_and_instant_flags_encode_cleanly() {
    use flash_plugin_protocol::pages::WindowPreset;

    let (studio_info, _) = build_block_layout_rich(
        &Layout::List { split_view: false },
        &[],
        0,
        None,
        false,
        RichLayoutExtras {
            window: Some(WindowPreset::Studio),
            ..RichLayoutExtras::default()
        },
    );
    assert_ne!(
        studio_info.flags & crate::abi_pages::LAYOUT_FLAG_WINDOW_STUDIO,
        0
    );
    assert_eq!(
        studio_info.flags & crate::abi_pages::LAYOUT_FLAG_WINDOW_BROWSER,
        0
    );

    let (browser_info, _) = build_block_layout_rich(
        &Layout::List { split_view: false },
        &[],
        0,
        None,
        false,
        RichLayoutExtras {
            window: Some(WindowPreset::Browser),
            ..RichLayoutExtras::default()
        },
    );
    assert_ne!(
        browser_info.flags & crate::abi_pages::LAYOUT_FLAG_WINDOW_BROWSER,
        0
    );
    assert_eq!(
        browser_info.flags & crate::abi_pages::LAYOUT_FLAG_WINDOW_STUDIO,
        0
    );
}

#[test]
fn api_1_14_visual_primitives_math_and_sanitization() {
    use flash_plugin_protocol::visuals::{
        CONTRAST_PASS_AA_LARGE, CONTRAST_PASS_AA_NORMAL, CONTRAST_PASS_AAA_NORMAL,
        CheckedRowVisual, RowCell, RowVisual, check_row_cell, check_row_visual,
        sanitize_inline_svg, speed_mbps_permille,
    };

    // Piecewise-linear Mbps speedometer ticks: 0 -> 0, 100 (tick 4/8) -> 500, 1000 -> 1000.
    assert_eq!(speed_mbps_permille(0.0), 0);
    assert_eq!(speed_mbps_permille(100.0), 500);
    assert_eq!(speed_mbps_permille(1000.0), 1000);
    assert_eq!(speed_mbps_permille(2500.0), 1000);

    // SVG sanitizer allows clean vector markup and refuses script/event handlers/remote href.
    assert!(sanitize_inline_svg("<svg viewBox=\"0 0 24 24\"><circle r=\"10\"/></svg>").is_some());
    assert!(sanitize_inline_svg("<svg><script>alert(1)</script></svg>").is_none());
    assert!(sanitize_inline_svg("<svg onload=\"x()\"></svg>").is_none());
    assert!(sanitize_inline_svg("<svg><image href=\"https://evil.test/x.png\"/></svg>").is_none());

    // WCAG contrast math in core: black on white = 21.00:1 (AA + AAA).
    let contrast = check_row_visual(
        Some(RowVisual::Contrast {
            foreground: "#000000".to_owned(),
            background: "#FFFFFF".to_owned(),
            sample: Some("Flash".to_owned()),
        }),
        false,
    )
    .expect("valid contrast");
    let CheckedRowVisual::Contrast {
        ratio_x100,
        pass_flags,
        ..
    } = contrast
    else {
        panic!("expected contrast visual");
    };
    assert_eq!(ratio_x100, 2100);
    assert_ne!(pass_flags & CONTRAST_PASS_AA_NORMAL, 0);
    assert_ne!(pass_flags & CONTRAST_PASS_AA_LARGE, 0);
    assert_ne!(pass_flags & CONTRAST_PASS_AAA_NORMAL, 0);

    // Bento cell placement validation against 6-column dashboard limit.
    assert!(
        check_row_cell(Some(RowCell {
            x: 0,
            y: 0,
            w: 6,
            h: 2
        }))
        .is_some()
    );
    assert!(
        check_row_cell(Some(RowCell {
            x: 5,
            y: 0,
            w: 2,
            h: 2
        }))
        .is_none()
    );
}

#[test]
fn api_1_14_visual_primitives_layout_records() {
    use flash_plugin_protocol::visuals::{
        BackdropToken, BlockProgress, FilterStyle, GaugeScale, RowCell, RowDisclosure, RowVisual,
        StripItem, check_row_visual,
    };

    // Layout encoder emits Gauge, Strip, Placement, Backdrop, Progress, RowHierarchy, Tabs, Multiline.
    let mut r0 = sample_row("g", None, 1);
    r0.visual = check_row_visual(
        Some(RowVisual::Gauge {
            value: 100.0,
            max: None,
            unit: Some("Mbps".to_owned()),
            scale: GaugeScale::SpeedMbps,
            tone: BadgeTone::Accent,
            label: Some("Download".to_owned()),
        }),
        false,
    );
    r0.cell = Some(RowCell {
        x: 0,
        y: 0,
        w: 4,
        h: 5,
    });
    r0.indent = 2;
    r0.disclosure = RowDisclosure::Expanded;

    let mut r1 = sample_row("s", None, 1);
    r1.visual = check_row_visual(
        Some(RowVisual::Strip {
            items: vec![StripItem {
                label: "Now".to_owned(),
                value: "19°".to_owned(),
                icon: Some("sun".to_owned()),
                tone: BadgeTone::Warning,
            }],
        }),
        false,
    );

    let tab_filter = ListFilter {
        placeholder: Some("Mode".to_owned()),
        options: vec![FilterOption {
            value: "tree".to_owned(),
            title: "Tree".to_owned(),
        }],
        selected: Some("tree".to_owned()),
        style: FilterStyle::Tabs,
    };
    let progress = BlockProgress {
        permille: 650,
        label: Some("Downloading".to_owned()),
        tone: BadgeTone::Accent,
    };

    let (info, recs) = build_block_layout_rich(
        &Layout::Dashboard { columns: Some(6) },
        &[r0, r1],
        0,
        None,
        false,
        RichLayoutExtras {
            filter: Some(&tab_filter),
            backdrop: Some(BackdropToken::ClearDay),
            progress: Some(&progress),
            multiline: true,
            rich_ui_enabled: true,
            visuals_enabled: true,
            ..RichLayoutExtras::default()
        },
    );
    assert_eq!(info.columns, 6);
    assert_ne!(info.flags & crate::abi_pages::LAYOUT_FLAG_FILTER_TABS, 0);
    assert_ne!(
        info.flags & crate::abi_pages::LAYOUT_FLAG_MULTILINE_INPUT,
        0
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::Gauge && r.text == "100 Mbps")
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::Strip && r.text == "Now\t19°")
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::Placement && r.count == ((4 << 8) | 5))
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::Backdrop && r.text == "clear-day")
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::Progress && r.count == 650)
    );
    assert!(
        recs.iter()
            .any(|r| r.kind == LayoutRecordKind::RowHierarchy && r.flags == 2 && r.count == 2)
    );
}
