//! Which folders the dev cache scan offers for cleaning, and how a scan stops.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};

use flash_testkit::Scratch;

use super::scan::{is_safe_cache_target, safe_remove_cache_dir, scan_roots};

const AREA: &str = "flash-core-disk-cache";

fn make_dir_with_file(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("payload.bin"), vec![7u8; 512]).unwrap();
}

fn scanned_paths(root: &Path) -> Vec<PathBuf> {
    let canon_root = fs::canonicalize(root).unwrap();
    scan_roots(&[root.to_path_buf()], &|| false)
        .expect("a scan nobody cancels finishes")
        .into_iter()
        .map(|entry| entry.path.strip_prefix(&canon_root).unwrap().to_path_buf())
        .collect()
}

#[test]
fn plain_build_folder_without_a_project_file_is_not_offered() {
    let scratch = Scratch::new(AREA, "plain-build");
    let root = scratch.path().to_path_buf();
    let build = root.join("notes").join("build");
    make_dir_with_file(&build);

    assert_eq!(scanned_paths(&root), Vec::<PathBuf>::new());
    assert!(!is_safe_cache_target(&build, std::slice::from_ref(&root)));
    assert!(safe_remove_cache_dir(&build, std::slice::from_ref(&root)).is_err());
    assert!(build.join("payload.bin").is_file());
}

#[test]
fn build_folder_beside_its_project_file_is_offered() {
    let scratch = Scratch::new(AREA, "marked-build");
    let root = scratch.path().to_path_buf();
    let project = root.join("app");
    let build = project.join("build");
    make_dir_with_file(&build);
    fs::write(project.join("CMakeLists.txt"), b"project(app)").unwrap();

    assert_eq!(
        scanned_paths(&root),
        vec![PathBuf::from("app").join("build")]
    );
    assert!(is_safe_cache_target(&build, std::slice::from_ref(&root)));
}

#[test]
fn electron_build_resources_beside_package_json_are_not_offered() {
    let scratch = Scratch::new(AREA, "electron-build");
    let root = scratch.path().to_path_buf();
    let project = root.join("desktop-app");
    let build = project.join("build");
    fs::create_dir_all(&build).unwrap();
    fs::write(build.join("icon.icns"), vec![7u8; 512]).unwrap();
    fs::write(build.join("entitlements.mac.plist"), b"<plist/>").unwrap();
    fs::write(
        project.join("package.json"),
        br#"{"devDependencies":{"electron-builder":"*"}}"#,
    )
    .unwrap();

    assert_eq!(scanned_paths(&root), Vec::<PathBuf>::new());
    assert!(!is_safe_cache_target(&build, std::slice::from_ref(&root)));
    assert!(safe_remove_cache_dir(&build, std::slice::from_ref(&root)).is_err());
    assert!(build.join("icon.icns").is_file());
    assert!(build.join("entitlements.mac.plist").is_file());
}

#[test]
fn each_ambiguous_name_needs_its_own_project_file() {
    let scratch = Scratch::new(AREA, "wrong-marker");
    let root = scratch.path().to_path_buf();
    let project = root.join("site");
    // A Rust manifest says nothing about a `dist` or `.venv` folder next to it.
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("Cargo.toml"), b"[package]").unwrap();
    for name in ["dist", ".venv", "node_modules"] {
        make_dir_with_file(&project.join(name));
    }
    make_dir_with_file(&project.join("target"));

    assert_eq!(
        scanned_paths(&root),
        vec![PathBuf::from("site").join("target")]
    );
}

#[test]
fn a_folder_named_like_a_marker_is_not_a_project_file() {
    let scratch = Scratch::new(AREA, "dir-marker");
    let root = scratch.path().to_path_buf();
    let project = root.join("web");
    make_dir_with_file(&project.join("dist"));
    fs::create_dir_all(project.join("package.json")).unwrap();

    assert_eq!(scanned_paths(&root), Vec::<PathBuf>::new());
}

#[test]
fn unambiguous_cache_names_need_no_project_file() {
    let scratch = Scratch::new(AREA, "unambiguous");
    let root = scratch.path().to_path_buf();
    make_dir_with_file(&root.join("scripts").join("__pycache__"));

    assert_eq!(
        scanned_paths(&root),
        vec![PathBuf::from("scripts").join("__pycache__")]
    );
}

#[test]
fn unmarked_cache_name_is_walked_like_any_folder() {
    let scratch = Scratch::new(AREA, "walk-through");
    let root = scratch.path().to_path_buf();
    let project = root.join("build").join("web");
    make_dir_with_file(&project.join("node_modules"));
    fs::write(project.join("package.json"), b"{}").unwrap();

    assert_eq!(
        scanned_paths(&root),
        vec![PathBuf::from("build").join("web").join("node_modules")]
    );
}

#[test]
fn packages_inside_an_unmarked_node_modules_are_not_offered() {
    let scratch = Scratch::new(AREA, "unmarked-packages");
    let root = scratch.path().to_path_buf();
    let package = root.join("tools").join("node_modules").join("pkg");
    make_dir_with_file(&package.join("dist"));
    fs::write(package.join("package.json"), b"{}").unwrap();

    assert_eq!(scanned_paths(&root), Vec::<PathBuf>::new());
    assert!(!is_safe_cache_target(
        &package.join("dist"),
        std::slice::from_ref(&root)
    ));
}

#[test]
fn package_folders_inside_a_marked_node_modules_are_never_cleaned_alone() {
    let scratch = Scratch::new(AREA, "marked-packages");
    let root = scratch.path().to_path_buf();
    let project = root.join("web");
    let package = project.join("node_modules").join("pkg");
    make_dir_with_file(&package.join("dist"));
    fs::write(package.join("package.json"), b"{}").unwrap();
    fs::write(project.join("package.json"), b"{}").unwrap();

    assert_eq!(
        scanned_paths(&root),
        vec![PathBuf::from("web").join("node_modules")]
    );
    assert!(!is_safe_cache_target(
        &package.join("dist"),
        std::slice::from_ref(&root)
    ));
}

#[test]
fn cancelled_scan_stops_at_the_next_entry_and_keeps_nothing() {
    let scratch = Scratch::new(AREA, "cancel");
    let root = scratch.path().to_path_buf();
    for index in 0..40 {
        make_dir_with_file(&root.join(format!("folder{index}")).join("__pycache__"));
    }
    let checks = Cell::new(0u32);
    let is_cancelled = || {
        checks.set(checks.get() + 1);
        checks.get() > 3
    };

    assert_eq!(scan_roots(&[root], &is_cancelled), None);
    assert_eq!(checks.get(), 4);
}

#[test]
fn result_cap_ends_the_walk_with_a_partial_list() {
    let scratch = Scratch::new(AREA, "result-cap");
    let root = scratch.path().to_path_buf();
    // Five more than the 200 results one scan keeps.
    for index in 0..205 {
        make_dir_with_file(&root.join(format!("folder{index}")).join("__pycache__"));
    }

    assert_eq!(scanned_paths(&root).len(), 200);
}
