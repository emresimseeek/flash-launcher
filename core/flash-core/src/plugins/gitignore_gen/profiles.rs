//! 15 built-in offline `.gitignore` profiles, multi-profile composer, and pure-Rust rule matcher.

use std::collections::HashSet;
use std::fmt::Write as _;

/// One built-in offline `.gitignore` profile.
#[derive(Clone, Copy, Debug)]
pub struct IgnoreProfile {
    /// Canonical lowercase profile slug.
    pub id: &'static str,
    /// Human-readable display title.
    pub title: &'static str,
    /// Short description.
    pub summary: &'static str,
    /// Aliases accepted in composition queries.
    pub aliases: &'static [&'static str],
    /// Ordered ignore rules for this profile.
    pub rules: &'static [&'static str],
}

/// All 15 built-in offline `.gitignore` profiles.
pub const PROFILES: &[IgnoreProfile] = &[
    IgnoreProfile {
        id: "rust",
        title: "Rust",
        summary: "Cargo target artifacts and PDB debug symbols",
        aliases: &["cargo", "rs"],
        rules: &["target/", "**/*.rs.bk", "*.pdb"],
    },
    IgnoreProfile {
        id: "node",
        title: "Node.js",
        summary: "node_modules, package manager logs, dist, and .env",
        aliases: &["nodejs", "npm", "js", "ts", "typescript"],
        rules: &[
            "node_modules/",
            "dist/",
            "build/",
            ".npm/",
            "npm-debug.log*",
            "yarn-error.log*",
            ".env",
            ".env.local",
        ],
    },
    IgnoreProfile {
        id: "python",
        title: "Python",
        summary: "Bytecode caches, virtualenvs, pytest, and wheel builds",
        aliases: &["py", "pip", "venv"],
        rules: &[
            "__pycache__/",
            "*.py[cod]",
            ".venv/",
            "venv/",
            ".pytest_cache/",
            ".mypy_cache/",
            "dist/",
            "*.egg-info/",
        ],
    },
    IgnoreProfile {
        id: "swift",
        title: "Swift / Xcode",
        summary: "SwiftPM .build, DerivedData, and xcuserdata",
        aliases: &["xcode", "spm"],
        rules: &[
            ".build/",
            ".swiftpm/",
            "DerivedData/",
            "*.xcuserdata/",
            "*.xcworkspace/xcuserdata/",
            "Packages/",
        ],
    },
    IgnoreProfile {
        id: "dotnet",
        title: ".NET / C#",
        summary: "bin, obj, Visual Studio .vs, and user settings",
        aliases: &["csharp", "cs", "msbuild"],
        rules: &["bin/", "obj/", ".vs/", "*.user", "*.suo", "TestResults/"],
    },
    IgnoreProfile {
        id: "go",
        title: "Go",
        summary: "Compiled binaries, test outputs, and coverage profiles",
        aliases: &["golang"],
        rules: &["*.exe", "*.test", "*.out", "coverage.out", "vendor/"],
    },
    IgnoreProfile {
        id: "java",
        title: "Java / Gradle / Maven",
        summary: "Class files, jar packages, .gradle, and target",
        aliases: &["gradle", "maven", "jvm"],
        rules: &["*.class", "*.jar", "*.war", ".gradle/", "build/", "target/"],
    },
    IgnoreProfile {
        id: "cpp",
        title: "C / C++",
        summary: "Object files, static/shared libs, and CMake build dirs",
        aliases: &["c", "c++", "cmake"],
        rules: &[
            "*.o",
            "*.obj",
            "*.a",
            "*.so",
            "*.dylib",
            "*.dll",
            "cmake-build-*/",
            "build/",
        ],
    },
    IgnoreProfile {
        id: "docker",
        title: "Docker",
        summary: "Compose override files and local container volumes",
        aliases: &["compose", "container"],
        rules: &["docker-compose.override.yml", ".docker/", "*.pid", ".env"],
    },
    IgnoreProfile {
        id: "macos",
        title: "macOS",
        summary: ".DS_Store, AppleDouble resource forks, and Spotlight",
        aliases: &["mac", "osx", "darwin"],
        rules: &[
            ".DS_Store",
            ".AppleDouble",
            ".LSOverride",
            "._*",
            ".Spotlight-V100",
        ],
    },
    IgnoreProfile {
        id: "windows",
        title: "Windows",
        summary: "Thumbs.db, desktop.ini, and shortcut files",
        aliases: &["win", "win32"],
        rules: &[
            "Thumbs.db",
            "ehthumbs.db",
            "Desktop.ini",
            "$RECYCLE.BIN/",
            "*.lnk",
        ],
    },
    IgnoreProfile {
        id: "linux",
        title: "Linux",
        summary: "Backup tilde files, .directory, and NFS artifacts",
        aliases: &["unix"],
        rules: &["*~", ".fuse_hidden*", ".directory", ".Trash-*", ".nfs*"],
    },
    IgnoreProfile {
        id: "vscode",
        title: "VS Code",
        summary: "Local workspace settings while keeping shared tasks/extensions",
        aliases: &["code"],
        rules: &[
            ".vscode/*",
            "!.vscode/settings.json",
            "!.vscode/tasks.json",
            "!.vscode/extensions.json",
            "*.code-workspace",
        ],
    },
    IgnoreProfile {
        id: "jetbrains",
        title: "JetBrains IDEs",
        summary: ".idea workspace, shelf, and .iml module files",
        aliases: &["idea", "intellij", "rider", "clion"],
        rules: &[".idea/", "*.iml", "*.iws", "out/"],
    },
    IgnoreProfile {
        id: "terraform",
        title: "Terraform",
        summary: ".terraform cache, tfstate files, and override files",
        aliases: &["tf", "iac"],
        rules: &[
            ".terraform/",
            "*.tfstate",
            "*.tfstate.*",
            "crash.log",
            "override.tf",
            "*.tfvars",
        ],
    },
];

/// Result of composing one or more `.gitignore` profiles.
#[derive(Clone, Debug)]
pub struct ComposedGitignore {
    /// Selected profile IDs in query order.
    pub profile_ids: Vec<&'static str>,
    /// Full generated `.gitignore` content with section headers and deduplicated rules.
    pub content: String,
    /// Total unique active rule lines emitted.
    pub rule_count: usize,
    /// Duplicate rule lines skipped across selected profiles.
    pub duplicates_removed: usize,
}

/// Outcome of testing a relative path against composed `.gitignore` rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchOutcome {
    /// Normalized path tested.
    pub path: String,
    /// True when the final matching rule ignores the path.
    pub ignored: bool,
    /// Winning rule line that determined the outcome, if any.
    pub matched_rule: Option<String>,
}

/// Finds a built-in profile by canonical ID or alias (case-insensitive).
#[must_use]
pub fn find_profile(token: &str) -> Option<&'static IgnoreProfile> {
    let lower = token.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    PROFILES
        .iter()
        .find(|p| p.id == lower || p.aliases.contains(&lower.as_str()))
}

/// Parses a query into selected profiles and an optional `check <path>` target.
#[must_use]
pub fn parse_query(raw: &str) -> (Vec<&'static IgnoreProfile>, Option<String>) {
    let tokens: Vec<&str> = raw
        .split(|c: char| c.is_whitespace() || c == ',' || c == '+')
        .filter(|t| !t.is_empty())
        .collect();

    let mut selected = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut check_path = None;
    let mut idx = 0;

    while idx < tokens.len() {
        let tok = tokens[idx];
        if tok.eq_ignore_ascii_case("check") || tok.eq_ignore_ascii_case("test") {
            if idx + 1 < tokens.len() {
                check_path = Some(tokens[idx + 1..].join(" "));
            }
            break;
        }
        if let Some(profile) = find_profile(tok)
            && seen_ids.insert(profile.id)
        {
            selected.push(profile);
        }
        idx += 1;
    }

    (selected, check_path)
}

/// Composes the selected profiles into a single `.gitignore` with section headers and deduplication.
#[must_use]
pub fn compose_profiles(profiles: &[&'static IgnoreProfile]) -> ComposedGitignore {
    let mut out = String::new();
    let mut seen_rules = HashSet::new();
    let mut rule_count = 0usize;
    let mut duplicates_removed = 0usize;
    let mut profile_ids = Vec::with_capacity(profiles.len());

    let _ = writeln!(out, "# Generated by Flash Offline .gitignore Generator");

    for profile in profiles {
        profile_ids.push(profile.id);
        let mut section_rules = Vec::new();
        for &rule in profile.rules {
            if seen_rules.insert(rule) {
                section_rules.push(rule);
                rule_count += 1;
            } else {
                duplicates_removed += 1;
            }
        }
        if !section_rules.is_empty() {
            let _ = writeln!(out);
            let _ = writeln!(out, "# === {} ===", profile.title);
            for rule in section_rules {
                let _ = writeln!(out, "{rule}");
            }
        }
    }

    ComposedGitignore {
        profile_ids,
        content: out,
        rule_count,
        duplicates_removed,
    }
}

/// Evaluates whether `rel_path` is ignored by `gitignore_content` using `.gitignore` semantics
/// (`*`, `**`, `?`, `[abc]`, trailing `/` directory rules, and `!` negation).
#[must_use]
pub fn match_path(gitignore_content: &str, rel_path: &str) -> MatchOutcome {
    let normalized = rel_path
        .trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string();
    let is_dir_hint = normalized.ends_with('/');
    let clean_path = normalized.trim_end_matches('/');

    let mut ignored = false;
    let mut matched_rule = None;

    for raw_line in gitignore_content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (negated, pattern) = if let Some(rest) = line.strip_prefix('!') {
            (true, rest)
        } else {
            (false, line)
        };
        if pattern.is_empty() {
            continue;
        }
        if pattern_matches_path(pattern, clean_path, is_dir_hint) {
            ignored = !negated;
            matched_rule = Some(line.to_string());
        }
    }

    MatchOutcome {
        path: normalized,
        ignored,
        matched_rule,
    }
}

fn pattern_matches_path(pattern: &str, path: &str, is_dir_hint: bool) -> bool {
    let dir_only = pattern.ends_with('/');
    let pat = pattern.trim_end_matches('/').trim_start_matches('/');
    if pat.is_empty() {
        return false;
    }

    if dir_only {
        // Matches either a directory itself or any file nested inside a matching directory prefix.
        if is_dir_hint && match_segment_or_path(pat, path) {
            return true;
        }
        return matches_any_parent_dir(pat, path);
    }

    match_segment_or_path(pat, path)
}

fn matches_any_parent_dir(pat: &str, path: &str) -> bool {
    let mut prefix = String::new();
    let segments: Vec<&str> = path.split('/').collect();
    for (idx, seg) in segments.iter().enumerate() {
        if idx > 0 {
            prefix.push('/');
        }
        prefix.push_str(seg);
        let is_last = idx + 1 == segments.len();
        if !is_last && match_segment_or_path(pat, &prefix) {
            return true;
        }
    }
    false
}

fn match_segment_or_path(pat: &str, path: &str) -> bool {
    if pat.contains('/') {
        return glob_match(pat, path);
    }
    // Single-segment pattern matches the basename or any path segment for directory checks.
    let basename = path.rsplit('/').next().unwrap_or(path);
    glob_match(pat, basename) || glob_match(pat, path)
}

/// Pure-Rust glob matcher supporting `*` (single segment), `**` (cross-segment), `?`, and `[...]`.
fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    glob_rec(&p, &t)
}

fn glob_rec(p: &[char], t: &[char]) -> bool {
    if p.is_empty() {
        return t.is_empty();
    }
    if p.len() >= 2 && p[0] == '*' && p[1] == '*' {
        let mut rest = &p[2..];
        if rest.first() == Some(&'/') {
            rest = &rest[1..];
        }
        for i in 0..=t.len() {
            if glob_rec(rest, &t[i..]) {
                return true;
            }
        }
        return false;
    }
    match p[0] {
        '*' => {
            for i in 0..=t.len() {
                if i > 0 && t[i - 1] == '/' {
                    break;
                }
                if glob_rec(&p[1..], &t[i..]) {
                    return true;
                }
            }
            false
        }
        '?' => !t.is_empty() && t[0] != '/' && glob_rec(&p[1..], &t[1..]),
        '[' => match_char_class(p, t),
        ch => !t.is_empty() && t[0] == ch && glob_rec(&p[1..], &t[1..]),
    }
}

fn match_char_class(p: &[char], t: &[char]) -> bool {
    if t.is_empty() || t[0] == '/' {
        return false;
    }
    let Some(close_idx) = p.iter().skip(1).position(|&c| c == ']').map(|i| i + 1) else {
        return t[0] == '[' && glob_rec(&p[1..], &t[1..]);
    };
    let class = &p[1..close_idx];
    let matched = class.contains(&t[0]);
    matched && glob_rec(&p[close_idx + 1..], &t[1..])
}
