use std::path::Path;
use std::process::Command;

use flash_plugin_host::program::RunStop;

use crate::AgentError;
use crate::model::DriverKind;
use crate::workspace::diff::{DiffFileStatus, diff_file, diff_summary};
use crate::workspace::memory::{
    HandoffContextInput, HandoffTurn, InstructionLayer, MAX_HANDOFF_CONTEXT_BYTES,
    MAX_PROJECT_MEMORY_BYTES, MAX_TOTAL_INSTRUCTIONS_BYTES, append_project_memory,
    build_driver_handoff_context, compose_instructions,
};
use crate::workspace::resolve_git_binary;
use crate::workspace::worktree::{
    check_apply_patch, create_worktree, is_dirty, remove_worktree, worktree_dir,
};

fn git_cmd(repo: &Path, args: &[&str]) {
    let git = resolve_git_binary().expect("git must be installed in test environment");
    let status = Command::new(git)
        .current_dir(repo)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .status()
        .expect("spawn git");
    assert!(status.success(), "git {args:?} failed with {status}");
}

fn init_temp_repo(root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    git_cmd(root, &["init", "-b", "main"]);
    git_cmd(root, &["config", "user.name", "Flash Test"]);
    git_cmd(root, &["config", "user.email", "test@flash.local"]);
    std::fs::write(root.join("README.md"), "# Demo\nline 2\nline 3\n").unwrap();
    git_cmd(root, &["add", "README.md"]);
    git_cmd(root, &["commit", "-m", "initial commit"]);
}

#[test]
fn worktree_lifecycle_diff_and_patch_check_in_real_git_repo() {
    let scratch = flash_testkit::Scratch::new("flash-agents", "worktree-diff");
    let repo = scratch.path().join("repo");
    let data_dir = scratch.path().join("data");
    init_temp_repo(&repo);

    let stop = RunStop::new();
    let expected_dir = worktree_dir(&data_dir, "proj_1", "thread_1").unwrap();
    assert!(expected_dir.ends_with("agent-worktrees/proj_1/thread_1"));

    // Create isolated worktree
    let info = create_worktree(&repo, &data_dir, "proj_1", "thread_1", None, &stop).unwrap();
    assert_eq!(info.worktree_path, expected_dir);
    assert_eq!(info.branch_name, "flash-agent/thread_1");
    assert_ne!(info.base_commit, "");
    assert!(!is_dirty(&info.worktree_path, &stop).unwrap());

    // Edit tracked file + add untracked text + add untracked binary
    std::fs::write(
        info.worktree_path.join("README.md"),
        "# Demo\nline 2 updated\nline 3\nline 4 added\n",
    )
    .unwrap();
    std::fs::write(info.worktree_path.join("notes.txt"), "hello\nworld\n").unwrap();
    std::fs::write(
        info.worktree_path.join("blob.bin"),
        [0x89, 0x50, 0x4E, 0x47, 0x00, 0x01, 0x02],
    )
    .unwrap();

    assert!(is_dirty(&info.worktree_path, &stop).unwrap());

    // Inspect diff summary
    let summary = diff_summary(&info.worktree_path, Some(&info.base_commit), &stop).unwrap();
    assert_eq!(summary.files.len(), 3);

    let readme = summary
        .files
        .iter()
        .find(|f| f.path == "README.md")
        .unwrap();
    assert_eq!(readme.status, DiffFileStatus::Modified);
    assert_eq!(readme.insertions, 2);
    assert_eq!(readme.deletions, 1);
    assert!(!readme.is_binary);

    let notes = summary
        .files
        .iter()
        .find(|f| f.path == "notes.txt")
        .unwrap();
    assert_eq!(notes.status, DiffFileStatus::Untracked);
    assert_eq!(notes.insertions, 2);
    assert!(!notes.is_binary);

    let bin = summary.files.iter().find(|f| f.path == "blob.bin").unwrap();
    assert_eq!(bin.status, DiffFileStatus::Untracked);
    assert!(bin.is_binary);
    assert_eq!(bin.insertions, 0);

    // Inspect per-file diffs
    let readme_patch = diff_file(
        &info.worktree_path,
        "README.md",
        Some(&info.base_commit),
        &stop,
    )
    .unwrap();
    assert!(!readme_patch.is_binary);
    assert!(!readme_patch.truncated);
    assert!(readme_patch.patch.contains("+line 2 updated"));
    assert!(readme_patch.patch.contains("+line 4 added"));

    // Verify patch applies cleanly to the original untouched repo, and fails on bad patch
    assert!(check_apply_patch(&repo, &readme_patch.patch, &stop).unwrap());
    assert!(
        !check_apply_patch(
            &repo,
            "--- a/README.md\n+++ b/README.md\n@@ -1,1 +1,1 @@\n-nonexistent\n+changed\n",
            &stop
        )
        .unwrap()
    );

    let notes_patch = diff_file(
        &info.worktree_path,
        "notes.txt",
        Some(&info.base_commit),
        &stop,
    )
    .unwrap();
    assert_eq!(notes_patch.status, DiffFileStatus::Untracked);
    assert!(!notes_patch.is_binary);
    assert!(notes_patch.patch.contains("--- /dev/null"));
    assert!(notes_patch.patch.contains("+++ b/notes.txt"));
    assert!(notes_patch.patch.contains("+hello\n+world\n"));

    let bin_patch = diff_file(
        &info.worktree_path,
        "blob.bin",
        Some(&info.base_commit),
        &stop,
    )
    .unwrap();
    assert!(bin_patch.is_binary);
    assert_eq!(bin_patch.patch, "");

    // Dirty removal refused unless force == true
    let err = remove_worktree(&repo, &info.worktree_path, false, &stop).unwrap_err();
    assert!(matches!(err, AgentError::WorktreeDirty));
    assert!(info.worktree_path.exists());

    // Forced removal cleans up completely
    remove_worktree(&repo, &info.worktree_path, true, &stop).unwrap();
    assert!(!info.worktree_path.exists());
}

#[test]
fn diff_edge_cases_base_status_binary_text_rename_and_untracked_symlink() {
    let scratch = flash_testkit::Scratch::new("flash-agents", "diff-edges");
    let repo = scratch.path().join("repo");
    let outside = scratch.path().join("outside");
    let data_dir = scratch.path().join("data");
    init_temp_repo(&repo);
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "top-secret-outside\n").unwrap();

    // Commit a file in a subdirectory so we can test moving it to repo root (`{sub => }/moved.txt`)
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    std::fs::write(repo.join("sub/moved.txt"), "alpha\nbeta\n").unwrap();
    git_cmd(&repo, &["add", "sub/moved.txt"]);
    git_cmd(&repo, &["commit", "-m", "add sub/moved.txt"]);

    let stop = RunStop::new();
    let info = create_worktree(&repo, &data_dir, "proj_2", "thread_2", None, &stop).unwrap();

    // 1. Add a file mentioning literal `GIT binary patch`, commit it, then edit it in working tree:
    //    - Must remain `Added` relative to `base_commit` (not overwritten as `Modified`)
    //    - Must NOT trigger binary false positive because `GIT binary patch` is not a standalone line
    std::fs::write(
        info.worktree_path.join("literal.rs"),
        "const TAG: &str = \"GIT binary patch\";\n",
    )
    .unwrap();
    git_cmd(&info.worktree_path, &["add", "literal.rs"]);
    git_cmd(&info.worktree_path, &["commit", "-m", "add literal.rs"]);
    std::fs::write(
        info.worktree_path.join("literal.rs"),
        "const TAG: &str = \"GIT binary patch\";\nconst N: usize = 2;\n",
    )
    .unwrap();

    // 2. Commit a change to README.md then revert it in working tree back to `base_commit`:
    //    - Net diff vs `base_commit` must NOT keep README.md as `+0 / -0`
    std::fs::write(info.worktree_path.join("README.md"), "# Changed\n").unwrap();
    git_cmd(&info.worktree_path, &["add", "README.md"]);
    git_cmd(&info.worktree_path, &["commit", "-m", "temp change"]);
    std::fs::write(
        info.worktree_path.join("README.md"),
        "# Demo\nline 2\nline 3\n",
    )
    .unwrap();

    // 3. Move `sub/moved.txt` -> `moved.txt` (`{sub => }/moved.txt` in numstat)
    std::fs::rename(
        info.worktree_path.join("sub/moved.txt"),
        info.worktree_path.join("moved.txt"),
    )
    .unwrap();
    std::fs::write(info.worktree_path.join("moved.txt"), "alpha\nbeta\ngamma\n").unwrap();
    git_cmd(&info.worktree_path, &["add", "-A"]);

    // 4. Untracked symlink pointing outside worktree must not leak target file contents
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            outside.join("secret.txt"),
            info.worktree_path.join("escape_link"),
        )
        .unwrap();
    }

    let summary = diff_summary(&info.worktree_path, Some(&info.base_commit), &stop).unwrap();
    assert!(
        summary.files.iter().all(|f| f.path != "README.md"),
        "reverted file should not appear in base_commit diff summary: {:?}",
        summary.files
    );

    let literal = summary
        .files
        .iter()
        .find(|f| f.path == "literal.rs")
        .unwrap();
    assert_eq!(literal.status, DiffFileStatus::Added);
    assert!(!literal.is_binary);
    assert_eq!(literal.insertions, 2);

    let literal_patch = diff_file(
        &info.worktree_path,
        "literal.rs",
        Some(&info.base_commit),
        &stop,
    )
    .unwrap();
    assert!(!literal_patch.is_binary);
    assert!(literal_patch.patch.contains("GIT binary patch"));

    let moved = summary
        .files
        .iter()
        .find(|f| f.path == "moved.txt")
        .unwrap();
    assert_eq!(moved.insertions, 1);

    #[cfg(unix)]
    {
        let link_patch = diff_file(
            &info.worktree_path,
            "escape_link",
            Some(&info.base_commit),
            &stop,
        )
        .unwrap();
        assert!(!link_patch.patch.contains("top-secret-outside"));
    }

    remove_worktree(&repo, &info.worktree_path, true, &stop).unwrap();
}

#[test]
fn memory_composition_precedence_caps_and_handoff() {
    let scratch = flash_testkit::Scratch::new("flash-agents", "memory");
    let data_dir = scratch.path().join("data");
    let repo_root = scratch.path().join("repo");
    std::fs::create_dir_all(data_dir.join("agents")).unwrap();
    std::fs::create_dir_all(repo_root.join(".flash")).unwrap();

    std::fs::write(
        data_dir.join("agents/MEMORY.md"),
        "Agents global memory line",
    )
    .unwrap();
    std::fs::write(repo_root.join("AGENTS.md"), "Repo AGENTS rule").unwrap();
    std::fs::write(repo_root.join("CLAUDE.md"), "Repo CLAUDE rule").unwrap();
    std::fs::write(repo_root.join(".flash/instructions.md"), "Repo Flash rule").unwrap();

    let written =
        append_project_memory(&data_dir, "proj_1", "Remember cargo xtask guards").unwrap();
    assert!(written > 0 && written <= MAX_PROJECT_MEMORY_BYTES);

    let composed = compose_instructions(
        &data_dir,
        "proj_1",
        &repo_root,
        &["User prefers Rust".to_owned()],
    )
    .unwrap();
    assert!(!composed.truncated);
    assert_eq!(
        composed.layers_included,
        vec![
            InstructionLayer::GlobalMemories,
            InstructionLayer::AgentsGlobalMemory,
            InstructionLayer::RepoInstructions,
            InstructionLayer::ProjectMemory,
        ]
    );

    // Check exact ordering in composed output
    let pos_global = composed.text.find("User prefers Rust").unwrap();
    let pos_agents = composed.text.find("Agents global memory line").unwrap();
    let pos_repo_a = composed.text.find("Repo AGENTS rule").unwrap();
    let pos_repo_c = composed.text.find("Repo CLAUDE rule").unwrap();
    let pos_repo_f = composed.text.find("Repo Flash rule").unwrap();
    let pos_proj = composed.text.find("Remember cargo xtask guards").unwrap();
    assert!(pos_global < pos_agents);
    assert!(pos_agents < pos_repo_a);
    assert!(pos_repo_a < pos_repo_c);
    assert!(pos_repo_c < pos_repo_f);
    assert!(pos_repo_f < pos_proj);

    // Enforce 48 KiB total instruction cap
    let huge = "x".repeat(MAX_TOTAL_INSTRUCTIONS_BYTES + 4096);
    std::fs::write(repo_root.join("AGENTS.md"), huge).unwrap();
    let capped = compose_instructions(&data_dir, "proj_1", &repo_root, &[]).unwrap();
    assert!(capped.truncated);
    assert!(capped.total_bytes <= MAX_TOTAL_INSTRUCTIONS_BYTES);
    assert_eq!(capped.total_bytes, capped.text.len());

    // Repo instruction symlink escaping repo_root must be ignored (no secret exfiltration)
    #[cfg(unix)]
    {
        let secret_outside = scratch.path().join("host_secret.txt");
        std::fs::write(&secret_outside, "SUPER_SECRET_HOST_KEY").unwrap();
        std::fs::remove_file(repo_root.join("AGENTS.md")).unwrap();
        std::os::unix::fs::symlink(&secret_outside, repo_root.join("AGENTS.md")).unwrap();
        let safe = compose_instructions(&data_dir, "proj_1", &repo_root, &[]).unwrap();
        assert!(!safe.text.contains("SUPER_SECRET_HOST_KEY"));
    }

    // Enforce 16 KiB rolling cap on project memory
    let chunk = "a".repeat(2000);
    for _ in 0..12 {
        let len = append_project_memory(&data_dir, "proj_cap", &chunk).unwrap();
        assert!(len <= MAX_PROJECT_MEMORY_BYTES);
    }
    let too_big = "z".repeat(MAX_PROJECT_MEMORY_BYTES + 10);
    assert!(matches!(
        append_project_memory(&data_dir, "proj_cap", &too_big),
        Err(AgentError::SizeLimitExceeded { .. })
    ));

    // Deterministic handoff context
    let turns = vec![
        HandoffTurn {
            role: "user".to_owned(),
            content: "Implement policy engine".to_owned(),
        },
        HandoffTurn {
            role: "assistant".to_owned(),
            content: "Added policy.rs and unit tests".to_owned(),
        },
    ];
    let handoff = build_driver_handoff_context(&HandoffContextInput {
        thread_title: "Agents PR1",
        from_driver: DriverKind::ClaudeCli,
        to_driver: DriverKind::CodexCli,
        to_model: "gpt-5.4",
        branch_name: Some("feat/flash-agents-foundation"),
        diff_summary: None,
        recent_turns: &turns,
        pending_note: Some("Finish remaining tests"),
    });
    assert!(handoff.len() <= MAX_HANDOFF_CONTEXT_BYTES);
    assert!(handoff.contains("`claude_cli` -> `codex_cli`"));
    assert!(handoff.contains("feat/flash-agents-foundation"));
    assert!(handoff.contains("Finish remaining tests"));
    assert!(handoff.contains("Implement policy engine"));
}
