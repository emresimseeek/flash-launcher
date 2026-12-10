use super::super::IndexState;
use super::super::test_support::*;
use crate::abi::{Pick, Scope};
use crate::error::ErrorKind;

#[test]
fn files_settings_are_checked_expanded_and_mark_the_index_stale() {
    let (data, t) = tree("settings");
    let f = start(&data, &[&t], None);
    for (key, bad) in [
        ("files.roots", "[\"relative/path\"]"),
        ("files.roots", "[\"\"]"),
        ("files.skip", "[\"a/b\"]"),
        ("files.skip", "[\"\"]"),
    ] {
        assert_eq!(
            f.core.setting_set(key, bad).map_err(|e| e.kind()),
            Err(ErrorKind::InvalidArgument),
            "{key} = {bad}"
        );
    }
    f.scan();
    assert_eq!(f.status().flags & super::super::INDEX_FLAG_STALE, 0);
    let _ = f.progress_up_to_barrier();
    f.core
        .setting_set("files.skip", "[\"Documents\", \"node_modules\"]")
        .unwrap();
    let events = f.progress_up_to_barrier();
    assert!(
        events
            .iter()
            .any(|s| s.flags & super::super::INDEX_FLAG_STALE != 0),
        "{events:?}"
    );
    assert_eq!(f.status().state, IndexState::Ready, "no scan by itself");
    assert_eq!(f.titles("bdgt")[0], "budget-2026.xlsx");
    f.scan();
    assert_eq!(f.status().flags & super::super::INDEX_FLAG_STALE, 0);
    assert!(!f.titles("bdgt").iter().any(|t| t == "budget-2026.xlsx"));
}

#[test]
fn tilde_roots_expand_to_the_home_folder_and_nested_roots_are_dropped() {
    let home = root("tilde").join("home");
    touch(&home.join("kiwi.txt"));
    let values = crate::settings::read_document(
        "roots = [\"~\", \"~/sub\", \"/abs/x/\", \"/abs/x/inner\"]\nskip = []\nskip_hidden = true\n",
    )
    .unwrap();
    let settings = super::super::FilesSettings::from_table(&values, Some(&home));
    assert_eq!(settings.roots, [s(&home), kept_root("/abs/x")]);
    assert_eq!(settings.nested, 2);
    let none = super::super::FilesSettings::from_table(&values, None);
    assert_eq!(none.homeless, 2);
    assert_eq!(none.roots, [kept_root("/abs/x")]);
}

#[test]
fn roots_are_folded_to_one_spelling_on_their_text() {
    let home = root("lexical").join("home");
    let sep = std::path::MAIN_SEPARATOR_STR;
    let values = crate::settings::read_document(&format!(
        "roots = [{:?}, {:?}]\nskip = []\nskip_hidden = true\n",
        "~/x/../Documents",
        format!("{}{sep}{sep}a{sep}.{sep}b{sep}..{sep}c", s(&home)),
    ))
    .unwrap();
    let settings = super::super::FilesSettings::from_table(&values, Some(&home));
    assert_eq!(
        settings.roots,
        [s(&home.join("Documents")), s(&home.join("a").join("c"))]
    );
    // So a blocked folder covers the root however it was typed.
    let blocked = flash_index::Blocked::new([s(&home.join("Documents"))]);
    assert!(blocked.covers(&settings.roots[0]));
    // `..` never climbs above the top of the path.
    let top = if cfg!(windows) {
        "C:\\..\\.."
    } else {
        "/../.."
    };
    let values = crate::settings::read_document(&format!(
        "roots = [{top:?}]\nskip = []\nskip_hidden = true\n"
    ))
    .unwrap();
    let settings = super::super::FilesSettings::from_table(&values, None);
    assert_eq!(settings.roots, [if cfg!(windows) { "C:\\" } else { "/" }]);
}

#[test]
fn a_tilde_root_is_the_home_folder_of_the_core_config() {
    let base = root("tilde-core");
    let home = base.join("home");
    touch(&home.join("kiwi.txt"));
    let data = base.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("config.toml"), "[files]\nroots = [\"~\"]\n").unwrap();
    let f = start_with(&data, None, None, Some(home.clone()), (false, false));
    f.scan();
    let rows = f.files("kiwi");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].subtitle, s(&home));
}

#[test]
fn paths_names_and_settings_never_reach_the_log() {
    let marker = "zqxmarker";
    let base = root("privacy");
    let t = base.join(format!("tree-{marker}"));
    touch(&t.join(format!("{marker}-dir/{marker}-file.txt")));
    let data = base.join("data");
    let _ = crate::test_log::capture();
    let f = start(&data, &[&t], None);
    f.core.setting_set("core.developer_mode", "true").unwrap();
    f.scan();
    let (q, b, rows) = f.search_in(marker, Scope::Files, 1);
    assert_ne!(rows.len(), 0);
    f.core.activate(q, b, 0, Pick::Primary).unwrap();
    let file = t.join(format!("{marker}-dir/{marker}-file.txt"));
    let moved = t.join(format!("{marker}-dir/{marker}-moved.txt"));
    std::fs::rename(&file, &moved).unwrap();
    f.changes(&[renamed(&s(&file), &s(&moved), false)], 9);
    std::fs::remove_file(&moved).unwrap();
    f.changes(&[removed(&s(&moved))], 10);
    drop(f);
    let lines = crate::test_log::capture().all_lines();
    assert_ne!(lines.len(), 0);
    for line in lines {
        assert!(!line.contains(marker), "{line}");
    }
}

#[test]
fn the_files_section_of_a_lived_in_config_parses() {
    // A section as a user leaves it after editing by hand: the default comments kept, roots written
    // the way the OS spells an absolute path (escaped for TOML on Windows).
    let roots = if cfg!(windows) {
        r#"["C:\\Users\\someone\\Documents", "D:\\Work\\Projects"]"#
    } else {
        r#"["/Users/someone/Documents", "/Volumes/Work/Projects"]"#
    };
    let text = format!(
        "[files]\n# Folders the file index covers; \"~\" is your home folder.\n\
         roots = {roots}\n\
         # Folder names that are never entered (compared without case).\nskip = [\"node_modules\"]\n\
         # Skip folders whose name starts with a dot.\nskip_hidden = false\n\n[notes]\nhistory = 1000\n"
    );
    let text = text.as_str();
    let (snapshot, warnings) =
        crate::settings::parse(text, &[&super::super::FILES_SCHEMA]).unwrap();
    assert_eq!(warnings.len(), 1);
    assert_eq!(snapshot.get("files.skip_hidden").as_deref(), Some("false"));
    assert_eq!(
        snapshot.get("files.skip").as_deref(),
        Some("[\"node_modules\"]")
    );
}

#[test]
fn nested_roots_are_found_whatever_the_case() {
    let values = crate::settings::read_document(
        "roots = [\"/Users/me/Documents\", \"/users/ME/documents/Work\", \"/USERS/me/documents\"]\nskip = []\nskip_hidden = true\n",
    )
    .unwrap();
    let settings = super::super::FilesSettings::from_table(&values, None);
    assert_eq!(settings.roots, [kept_root("/Users/me/Documents")]);
    assert_eq!(settings.nested, 1, "the other spelling is a duplicate");
    #[cfg(windows)]
    {
        let values = crate::settings::read_document(
            "roots = [\"C:\\\\Users\\\\me\", \"C:/Users/me/Projects\"]\nskip = []\nskip_hidden = true\n",
        )
        .unwrap();
        let settings = super::super::FilesSettings::from_table(&values, None);
        assert_eq!(settings.roots, ["C:\\Users\\me".to_owned()]);
    }
}

#[test]
fn windows_roots_are_spelled_with_backslashes_only() {
    for (typed, want) in [
        ("C:/Users/me/Docs", "C:\\Users\\me\\Docs"),
        ("C:\\Users\\me\\a/b", "C:\\Users\\me\\a\\b"),
        ("C:\\Users\\me", "C:\\Users\\me"),
        ("C:/", "C:\\"),
        ("//server/share/x", "\\\\server\\share\\x"),
        ("//?/C:/Users/me", "\\\\?\\C:\\Users\\me"),
    ] {
        assert_eq!(super::super::backslashed(typed), want, "{typed}");
    }
    assert_eq!(
        super::super::trim_end_separators(&super::super::backslashed("C:/")),
        "C:\\"
    );
}

#[cfg(not(windows))]
#[test]
fn unix_roots_keep_a_backslash_as_a_name_byte() {
    let values = crate::settings::read_document(
        "roots = [\"/abs/back\\\\slash/x\"]\nskip = []\nskip_hidden = true\n",
    )
    .unwrap();
    let settings = super::super::FilesSettings::from_table(&values, None);
    assert_eq!(settings.roots, ["/abs/back\\slash/x".to_owned()]);
}

#[cfg(windows)]
#[test]
fn windows_roots_typed_with_slashes_or_tilde_become_backslashed() {
    use std::path::Path;
    let values = crate::settings::read_document(
        "roots = [\"C:/Users/me/Docs/\", \"~/a/b\"]\nskip = []\nskip_hidden = true\n",
    )
    .unwrap();
    let settings =
        super::super::FilesSettings::from_table(&values, Some(Path::new("C:\\Users\\me")));
    assert_eq!(
        settings.roots,
        [
            "C:\\Users\\me\\Docs".to_owned(),
            "C:\\Users\\me\\a\\b".to_owned()
        ]
    );
}

#[cfg(windows)]
#[test]
fn a_root_typed_with_slashes_matches_backslash_events_on_windows() {
    use std::path::Path;
    let (data, t) = tree("slash-root");
    let typed = s(&t).replace('\\', "/");
    let f = start(&data, &[Path::new(&typed)], None);
    f.scan();
    let skipped = f.status().skipped;
    let kiwi = t.join("kiwi.txt");
    touch(&kiwi);
    f.changes(&[created(&s(&kiwi), false)], 0);
    assert_eq!(f.titles("kiwi"), ["kiwi.txt"]);
    assert_eq!(row(&f, "kiwi", "kiwi.txt").subtitle, s(&t));
    assert_eq!(f.status().skipped, skipped);
}

#[test]
fn files_limit_refusal_messages_match_constants() {
    use super::super::{FILES_SCHEMA, MAX_CHANGE_PATH_BYTES, MAX_NAME_BYTES, MAX_SKIP_NAMES};
    use crate::settings::Value;
    use flash_index::MAX_ROOTS;

    let check_roots = FILES_SCHEMA.settings[0].check.unwrap();
    let check_skip = FILES_SCHEMA.settings[1].check.unwrap();

    let too_many_roots = Value::Array(vec![Value::String("~".into()); MAX_ROOTS + 1]);
    assert_eq!(
        check_roots(&too_many_roots),
        Err(format!("more than {MAX_ROOTS} folders").as_str())
    );
    let too_long_root = Value::Array(vec![Value::String(format!(
        "/{}",
        "a".repeat(MAX_CHANGE_PATH_BYTES)
    ))]);
    assert_eq!(
        check_roots(&too_long_root),
        Err(format!("a folder is empty or longer than {MAX_CHANGE_PATH_BYTES} bytes").as_str())
    );

    let too_many_skip = Value::Array(vec![Value::String("x".into()); MAX_SKIP_NAMES + 1]);
    assert_eq!(
        check_skip(&too_many_skip),
        Err(format!("more than {MAX_SKIP_NAMES} names").as_str())
    );
    let too_long_skip = Value::Array(vec![Value::String("a".repeat(MAX_NAME_BYTES + 1))]);
    assert_eq!(
        check_skip(&too_long_skip),
        Err(format!("a name is empty or longer than {MAX_NAME_BYTES} bytes").as_str())
    );
}
