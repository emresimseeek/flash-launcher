use crate::skills::{
    MAX_SKILL_BODY_BYTES, MAX_SKILLS_IN_INDEX, MAX_SKILLS_INDEX_BYTES, SkillScope, discover_skills,
    format_skills_index, load_skill_body,
};

#[test]
fn discover_skills_precedence_frontmatter_and_heading_fallback() {
    let scratch = flash_testkit::Scratch::new("flash-agents", "skills");
    let project_root = scratch.path().join("repo");
    let data_dir = scratch.path().join("data");

    // Duplicate skill `deploy` in both `.flash/skills` (wins) and user global (loses)
    let flash_deploy = project_root.join(".flash/skills/deploy");
    std::fs::create_dir_all(&flash_deploy).unwrap();
    std::fs::write(
        flash_deploy.join("SKILL.md"),
        "---\nname: Deploy Release\ndescription: \"Project release checklist\"\ntriggers: [deploy, release]\nallowed_tools:\n  - git\n  - cargo\n---\n\n# Deploy Release\n\nFollow these steps.\n",
    )
    .unwrap();

    let global_deploy = data_dir.join("agents/skills/deploy");
    std::fs::create_dir_all(&global_deploy).unwrap();
    std::fs::write(
        global_deploy.join("SKILL.md"),
        "---\nname: Global Deploy\ndescription: Overridden by project\n---\nOld body.\n",
    )
    .unwrap();

    // Skill in `.agents/skills` without frontmatter: falls back to pulldown-cmark heading + first paragraph
    let agents_review = project_root.join(".agents/skills/code-review");
    std::fs::create_dir_all(&agents_review).unwrap();
    std::fs::write(
        agents_review.join("SKILL.md"),
        "# Code Review Guide\n\nInspect `diff` hunks for regressions and security issues.\n\n## Details\nMore content.\n",
    )
    .unwrap();

    // User global skill with `allowed-tools` hyphen alias
    let global_lint = data_dir.join("agents/skills/lint-fix");
    std::fs::create_dir_all(&global_lint).unwrap();
    std::fs::write(
        global_lint.join("SKILL.md"),
        "---\nname: Lint Fix\nallowed-tools: [shell_exec]\n---\nRun clippy and fix warnings.\n",
    )
    .unwrap();

    let skills = discover_skills(&project_root, &data_dir).unwrap();
    assert_eq!(skills.len(), 3);

    let deploy = skills.iter().find(|s| s.id == "deploy").unwrap();
    assert_eq!(deploy.scope, SkillScope::ProjectFlash);
    assert_eq!(deploy.name, "Deploy Release");
    assert_eq!(deploy.description, "Project release checklist");
    assert_eq!(deploy.triggers, vec!["deploy", "release"]);
    assert_eq!(deploy.allowed_tools, vec!["git", "cargo"]);

    let review = skills.iter().find(|s| s.id == "code-review").unwrap();
    assert_eq!(review.scope, SkillScope::ProjectAgents);
    assert_eq!(review.name, "Code Review Guide");
    assert_eq!(
        review.description,
        "Inspect diff hunks for regressions and security issues."
    );

    let lint = skills.iter().find(|s| s.id == "lint-fix").unwrap();
    assert_eq!(lint.scope, SkillScope::UserGlobal);
    assert_eq!(lint.allowed_tools, vec!["shell_exec"]);

    // Lazy load strips frontmatter cleanly
    let doc = load_skill_body(deploy).unwrap();
    assert!(!doc.truncated);
    assert!(!doc.body.contains("allowed_tools"));
    assert!(doc.body.starts_with("# Deploy Release"));
}

#[test]
fn skills_index_and_body_enforce_byte_and_count_caps() {
    let scratch = flash_testkit::Scratch::new("flash-agents", "skills-caps");
    let project_root = scratch.path().join("repo");
    let data_dir = scratch.path().join("data");

    for i in 0..70 {
        let dir = project_root.join(format!(".flash/skills/skill-{i:03}"));
        std::fs::create_dir_all(&dir).unwrap();
        let body = if i == 0 {
            "A".repeat(MAX_SKILL_BODY_BYTES + 2048)
        } else {
            format!("Body for skill {i}")
        };
        std::fs::write(
            dir.join("SKILL.md"),
            format!(
                "---\nname: Skill {i:03}\ndescription: Detailed description for skill number {i:03} covering workflows\n---\n{body}\n"
            ),
        )
        .unwrap();
    }

    let skills = discover_skills(&project_root, &data_dir).unwrap();
    assert_eq!(skills.len(), 70);

    let index = format_skills_index(&skills);
    assert!(index.len() <= MAX_SKILLS_INDEX_BYTES);
    let listed_count = index.lines().filter(|l| l.starts_with("- **")).count();
    assert!(listed_count > 0 && listed_count <= MAX_SKILLS_IN_INDEX);

    let big = skills.iter().find(|s| s.id == "skill-000").unwrap();
    let doc = load_skill_body(big).unwrap();
    assert!(doc.truncated);
    assert!(doc.body.len() <= MAX_SKILL_BODY_BYTES);

    // Symlink escaping project_root in `.flash/skills` must be skipped cleanly
    #[cfg(unix)]
    {
        let outside = scratch.path().join("outside_secret.md");
        std::fs::write(&outside, "# Secret\nSUPER_SECRET_SKILL_LEAK\n").unwrap();
        let evil_dir = project_root.join(".flash/skills/evil-link");
        std::fs::create_dir_all(&evil_dir).unwrap();
        std::os::unix::fs::symlink(&outside, evil_dir.join("SKILL.md")).unwrap();

        let filtered = discover_skills(&project_root, &data_dir).unwrap();
        assert!(filtered.iter().all(|s| s.id != "evil-link"));
    }
}
