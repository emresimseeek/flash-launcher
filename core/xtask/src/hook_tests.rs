//! The pre-push hook (`.githooks/pre-push`), run in a scratch repository whose justfile's `check`
//! and `release-check` only say that they ran.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ZERO: &str = "0000000000000000000000000000000000000000";

/// Runs git in `repo` with its own identity and no signing or global hooks, so the scratch
/// repository behaves the same on every machine.
fn git(repo: &Path, args: &[&str]) -> String {
    let no_hooks = repo.join(".no-hooks");
    std::fs::create_dir_all(&no_hooks).unwrap();
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args([
            "-c",
            "user.name=flash-test",
            "-c",
            "user.email=test@invalid",
        ])
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .arg("-c")
        .arg(format!("core.hooksPath={}", no_hooks.display()))
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// A repository with one commit and an annotated tag `v1` on it.
fn repo(name: &str) -> PathBuf {
    let dir = flash_testkit::held("xtask-hook", name);
    git(&dir, &["init", "-q"]);
    std::fs::write(
        dir.join("justfile"),
        "check:\n    @echo ran check\n\nrelease-check:\n    @echo ran release-check\n",
    )
    .unwrap();
    std::fs::write(dir.join(".gitignore"), ".no-hooks/\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "init"]);
    git(&dir, &["tag", "-a", "v1", "-m", "v1"]);
    dir
}

fn stamp(repo: &Path, name: &str, tree: &str) {
    let path = git(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-path", name],
    );
    std::fs::write(path, format!("{tree}\n")).unwrap();
}

/// Pushes `local_ref` at `sha` to the same remote ref through the hook; its exit and its output.
fn push(repo: &Path, local_ref: &str, sha: &str) -> (bool, String) {
    let hook = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.githooks/pre-push");
    let mut child = Command::new("bash")
        .arg(hook)
        .current_dir(repo)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(format!("{local_ref} {sha} {local_ref} {ZERO}\n").as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

#[test]
fn an_annotated_tag_of_head_runs_the_release_check() {
    let repo = repo("annotated");
    let tag = git(&repo, &["rev-parse", "v1"]);
    assert_ne!(
        tag,
        git(&repo, &["rev-parse", "HEAD"]),
        "v1 must be a tag object"
    );

    let (passed, output) = push(&repo, "refs/tags/v1", &tag);

    assert!(passed, "{output}");
    assert_eq!(output.trim(), "ran release-check");
}

#[test]
fn a_tag_reuses_a_real_app_run_on_exactly_its_tree() {
    let repo = repo("reuse");
    let tree = git(&repo, &["rev-parse", "HEAD^{tree}"]);
    stamp(&repo, "flash-check-pass", &tree);
    stamp(&repo, "flash-check-ui-pass", &tree);

    let (passed, output) = push(&repo, "refs/tags/v1", &git(&repo, &["rev-parse", "v1"]));

    assert!(passed, "{output}");
    assert_eq!(
        output.trim(),
        format!("already checked with the real-app suite: {tree}")
    );
}

#[test]
fn a_tag_whose_real_app_run_was_reused_runs_the_release_check() {
    let repo = repo("reused-ui");
    let tree = git(&repo, &["rev-parse", "HEAD^{tree}"]);
    stamp(&repo, "flash-check-pass", &tree);
    stamp(&repo, "flash-check-ui-pass", "an-older-tree");

    let (passed, output) = push(&repo, "refs/tags/v1", &git(&repo, &["rev-parse", "v1"]));

    assert!(passed, "{output}");
    assert_eq!(output.trim(), "ran release-check");
}

#[test]
fn a_branch_with_a_stamped_tree_is_not_checked_again() {
    let repo = repo("branch");
    let tree = git(&repo, &["rev-parse", "HEAD^{tree}"]);
    stamp(&repo, "flash-check-pass", &tree);

    let (passed, output) = push(
        &repo,
        "refs/heads/main",
        &git(&repo, &["rev-parse", "HEAD"]),
    );

    assert!(passed, "{output}");
    assert_eq!(output.trim(), format!("already checked: {tree}"));
}

#[test]
fn a_tag_of_another_commit_is_refused() {
    let repo = repo("other-commit");
    std::fs::write(repo.join("more.txt"), "more\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "more"]);
    let tag = git(&repo, &["rev-parse", "v1"]);

    let (passed, output) = push(&repo, "refs/tags/v1", &tag);

    assert!(!passed);
    assert!(output.contains("is not HEAD"), "{output}");
}
