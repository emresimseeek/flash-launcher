use super::super::test_support::*;

#[test]
fn root_leaves_out_app_bundles_in_application_folders() {
    let (data, home) = app_tree("apps-hidden");
    let f = start_with_home(&data, &[&home], &home);
    f.scan();
    let titles = root_titles(&f, "quokka");
    assert!(!titles.iter().any(|t| t == "Quokkamail.app"), "{titles:?}");
    assert!(!titles.iter().any(|t| t == "Quokkatool.app"), "{titles:?}");
    assert!(
        titles.iter().any(|t| t == "quokka-notes.txt"),
        "a file there stays: {titles:?}"
    );
}

#[test]
fn root_keeps_app_bundles_elsewhere() {
    let (data, home) = app_tree("apps-elsewhere");
    let f = start_with_home(&data, &[&home], &home);
    f.scan();
    let titles = root_titles(&f, "quokkabeta");
    assert_eq!(titles, ["Quokkabeta.app"]);
}

#[test]
fn files_scope_keeps_app_bundles() {
    let (data, home) = app_tree("apps-scope");
    let f = start_with_home(&data, &[&home], &home);
    f.scan();
    let titles = f.titles("quokka");
    for name in ["Quokkamail.app", "Quokkatool.app", "Quokkabeta.app"] {
        assert!(titles.iter().any(|t| t == name), "{name}: {titles:?}");
    }
}
