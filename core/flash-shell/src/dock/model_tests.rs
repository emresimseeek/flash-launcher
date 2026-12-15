use super::*;

#[test]
fn a_hidden_dock_slides_at_least_72_dip_and_clears_itself() {
    assert!((hidden_offset(40.0, 10.0, 1.0) - 72.0).abs() < 1e-6);
    assert!((hidden_offset(40.0, 10.0, 1.5) - 108.0).abs() < 1e-6);
    // A tall dock slides past its own extent plus 16 DIP, or its shadow if that reaches further.
    assert!((hidden_offset(90.0, 10.0, 1.0) - 106.0).abs() < 1e-6);
    assert!((hidden_offset(90.0, 30.0, 1.0) - 120.0).abs() < 1e-6);
    assert!((edge_band(1.0) - 7.0).abs() < 1e-6);
    assert!((edge_band(1.5) - 10.0).abs() < 1e-6);
    assert!((edge_band(0.5) - 6.0).abs() < 1e-6);
}

#[test]
fn only_the_frontmost_window_per_monitor_decides_fullscreen() {
    // Monitor 1: a fullscreen game in front. Monitor 2: a browser in front of a fullscreen video.
    let z = [(1, true), (2, false), (2, true), (1, false)];
    assert_eq!(fullscreen_monitors(&z), vec![1]);
    assert_eq!(fullscreen_monitors(&[]), Vec::<isize>::new());
    assert_eq!(fullscreen_monitors(&[(2, true), (1, true)]), vec![2, 1]);
}

fn pin(target: &str, key: &str) -> Pin {
    Pin {
        target: target.to_owned(),
        key: key.to_owned(),
        label: key.to_owned(),
        icon: None,
    }
}

fn win(handle: isize, app_id: Option<&str>, exe: Option<&str>) -> AppWindow {
    AppWindow {
        handle,
        app_id: app_id.map(str::to_owned),
        exe: exe.map(str::to_owned),
        name: "App".to_owned(),
        minimized: false,
    }
}

#[test]
fn pins_meet_their_windows_by_app_id_or_program() {
    let pins = [
        pin("C:\\a.exe", "c:\\a.exe"),
        pin("shell:AppsFolder\\B!x", "b!x"),
    ];
    let windows = [
        win(1, None, Some("C:\\A.exe")),
        win(2, Some("B!X"), Some("C:\\host.exe")),
        win(3, None, Some("C:\\A.EXE")),
    ];
    let items = build(&pins, &windows, 3, &[], None);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].windows, vec![1, 3]);
    assert!(items[0].active);
    assert_eq!(items[1].windows, vec![2]);
    assert!(!items[1].active);
    assert_eq!(items[0].icon, IconSource::Shell("C:\\a.exe".to_owned()));
}

#[test]
fn unpinned_windows_group_after_a_divider() {
    let pins = [pin("C:\\a.exe", "c:\\a.exe")];
    let windows = [
        win(1, None, Some("C:\\b.exe")),
        win(2, Some("Term!App"), Some("C:\\t.exe")),
        win(3, None, Some("c:\\B.exe")),
        win(4, None, None),
    ];
    let items = build(&pins, &windows, 0, &[], None);
    let kinds: Vec<ItemKind> = items.iter().map(|i| i.kind).collect();
    assert_eq!(
        kinds,
        vec![
            ItemKind::App,
            ItemKind::Divider,
            ItemKind::App,
            ItemKind::App
        ]
    );
    assert_eq!(items[2].windows, vec![1, 3]);
    assert!(!items[2].pinned);
    assert_eq!(items[3].target, "shell:AppsFolder\\Term!App");
}

#[test]
fn stacks_and_recycle_bin_close_the_dock() {
    let items = build(
        &[pin("a", "a")],
        &[],
        0,
        &["C:\\Users\\x\\Downloads\\".to_owned()],
        Some(true),
    );
    let kinds: Vec<ItemKind> = items.iter().map(|i| i.kind).collect();
    assert_eq!(
        kinds,
        vec![
            ItemKind::App,
            ItemKind::Divider,
            ItemKind::Stack,
            ItemKind::RecycleBin
        ]
    );
    assert_eq!(items[2].label, "Downloads");
    assert_eq!(items[3].icon, IconSource::RecycleBin(true));
    // No leading divider when the dock has nothing else.
    let only = build(&[], &[], 0, &[], Some(false));
    assert_eq!(only.len(), 1);
    assert_eq!(build(&[], &[], 0, &[], None), Vec::new());
}

#[test]
fn a_pin_icon_file_wins() {
    let mut p = pin("a.exe", "a.exe");
    p.icon = Some("C:\\icons\\a.png".to_owned());
    let items = build(&[p], &[], 0, &[], None);
    assert_eq!(
        items[0].icon,
        IconSource::File("C:\\icons\\a.png".to_owned())
    );
}

#[test]
fn folder_names() {
    assert_eq!(folder_name("C:\\Users\\x\\Downloads"), "Downloads");
    assert_eq!(folder_name("C:\\Users\\x\\Downloads\\"), "Downloads");
    assert_eq!(folder_name("C:\\"), "C:");
    assert_eq!(folder_name("/tmp/a/"), "a");
}

#[test]
fn program_names_read_like_names() {
    assert_eq!(program_name("C:\\x\\goodbyedpi.exe"), "Goodbyedpi");
    assert_eq!(program_name("C:\\x\\my_tool-cli.EXE"), "My Tool-Cli");
    assert_eq!(program_name("C:\\x\\T3 Code (Beta).exe"), "T3 Code (Beta)");
    assert_eq!(program_name("C:\\x\\PowerToys.exe"), "PowerToys");
    assert_eq!(program_name("C:\\x\\notepad++.exe"), "Notepad++");
    assert_eq!(program_name("tool"), "Tool");
}

#[test]
fn reorder_moves_one_pin() {
    let keys: Vec<String> = ["a", "b", "c", "d"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    assert_eq!(reorder(&keys, 0, 2), ["b", "c", "a", "d"]);
    assert_eq!(reorder(&keys, 3, 0), ["d", "a", "b", "c"]);
    assert_eq!(reorder(&keys, 1, 99), ["a", "c", "d", "b"]);
    assert_eq!(reorder(&keys, 9, 0), keys);
}

#[test]
fn eligibility_follows_the_taskbar_rule() {
    let app = WindowFacts {
        visible: true,
        titled: true,
        ..WindowFacts::default()
    };
    assert!(eligible(app));
    for f in [
        WindowFacts {
            visible: false,
            ..app
        },
        WindowFacts {
            cloaked: true,
            ..app
        },
        WindowFacts { owned: true, ..app },
        WindowFacts { tool: true, ..app },
        WindowFacts {
            no_activate: true,
            ..app
        },
        WindowFacts {
            titled: false,
            ..app
        },
        WindowFacts { empty: true, ..app },
        WindowFacts { own: true, ..app },
        WindowFacts { shell: true, ..app },
    ] {
        assert!(!eligible(f), "{f:?}");
    }
    // WS_EX_APPWINDOW wins over owner and tool flags, never over cloaking.
    assert!(eligible(WindowFacts {
        owned: true,
        tool: true,
        app_window: true,
        ..app
    }));
    assert!(!eligible(WindowFacts {
        cloaked: true,
        app_window: true,
        ..app
    }));
}

#[test]
fn visibility_table() {
    let base = Visibility::default();
    assert!(shows(base));
    assert!(!shows(Visibility { game: true, ..base }));
    assert!(!shows(Visibility {
        game: true,
        pointer_inside: true,
        ..base
    }));
    assert!(!shows(Visibility {
        fullscreen: true,
        ..base
    }));
    assert!(shows(Visibility {
        fullscreen: true,
        holding: true,
        ..base
    }));
    let smart = Visibility {
        mode: AutoHide::Smart,
        ..base
    };
    assert!(shows(smart));
    assert!(!shows(Visibility {
        overlapped: true,
        ..smart
    }));
    assert!(shows(Visibility {
        overlapped: true,
        pointer_at_edge: true,
        ..smart
    }));
    assert!(shows(Visibility {
        overlapped: true,
        pointer_inside: true,
        ..smart
    }));
    let always = Visibility {
        mode: AutoHide::Always,
        ..base
    };
    assert!(!shows(always));
    assert!(shows(Visibility {
        pointer_at_edge: true,
        ..always
    }));
    assert!(shows(Visibility {
        holding: true,
        ..always
    }));
}
