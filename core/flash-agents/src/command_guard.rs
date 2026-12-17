//! Static shell command risk classification (`SafeReadOnly`, `StandardShell`, `Destructive`).

use serde::{Deserialize, Serialize};

use crate::model::ApprovalRisk;

/// Risk classification of a shell command string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandClass {
    /// Strictly read-only inspection command with no redirections or subshells.
    SafeReadOnly,
    /// Normal shell command (build, test, lint, git commit, package manager, etc.).
    StandardShell,
    /// High-risk destructive command requiring explicit per-call `AllowOnce` approval.
    Destructive,
}

/// Heuristic static analyzer classifying shell commands by risk.
pub struct CommandGuard;

impl CommandGuard {
    /// Classifies `command` into [`CommandClass::SafeReadOnly`], [`CommandClass::StandardShell`],
    /// or [`CommandClass::Destructive`].
    #[must_use]
    pub fn classify(command: &str) -> CommandClass {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return CommandClass::StandardShell;
        }

        if contains_pipe_to_shell(trimmed) {
            return CommandClass::Destructive;
        }

        let segments = split_shell_segments(trimmed);
        if segments.is_empty() {
            return CommandClass::StandardShell;
        }

        let mut all_safe_read = !contains_unsafe_shell_syntax(trimmed);

        for segment in &segments {
            let tokens = tokenize_segment(segment);
            if tokens.is_empty() {
                continue;
            }
            let (program, args) = strip_env_assignments(&tokens);
            let Some(program) = program else {
                all_safe_read = false;
                continue;
            };
            if is_destructive_command(program, args) {
                return CommandClass::Destructive;
            }
            if all_safe_read && !is_safe_read_only_command(program, args) {
                all_safe_read = false;
            }
        }

        if all_safe_read {
            CommandClass::SafeReadOnly
        } else {
            CommandClass::StandardShell
        }
    }

    /// Maps a shell command directly to its [`ApprovalRisk`].
    #[must_use]
    pub fn risk_for_command(command: &str) -> ApprovalRisk {
        match Self::classify(command) {
            CommandClass::SafeReadOnly => ApprovalRisk::Read,
            CommandClass::StandardShell => ApprovalRisk::ShellExec,
            CommandClass::Destructive => ApprovalRisk::Destructive,
        }
    }
}

fn contains_unsafe_shell_syntax(cmd: &str) -> bool {
    // Any output redirection, subshell, backtick, or newline disqualifies SafeReadOnly.
    cmd.contains('>')
        || cmd.contains("$(")
        || cmd.contains('`')
        || cmd.contains("<<")
        || cmd.contains('\n')
}

fn contains_pipe_to_shell(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    let pipe_parts: Vec<&str> = lower.split('|').collect();
    if pipe_parts.len() < 2 {
        return false;
    }
    let has_downloader = pipe_parts
        .iter()
        .any(|p| p.contains("curl") || p.contains("wget") || p.contains("invoke-webrequest"));
    if !has_downloader {
        return false;
    }
    pipe_parts.iter().skip(1).any(|part| {
        let tokens = tokenize_segment(part);
        let (prog, _) = strip_env_assignments(&tokens);
        prog.is_some_and(|p| {
            let base = basename_lower(p);
            matches!(
                base.as_str(),
                "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "pwsh" | "powershell" | "sudo"
            )
        })
    })
}

fn split_shell_segments(cmd: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = cmd.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\'' if !in_double => {
                in_single = !in_single;
                current.push(c);
            }
            '"' if !in_single => {
                in_double = !in_double;
                current.push(c);
            }
            '\\' if !in_single => {
                current.push(c);
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            ';' | '\n' if !in_single && !in_double => {
                if !current.trim().is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
            }
            '|' | '&' if !in_single && !in_double => {
                if chars.peek() == Some(&c) {
                    let _ = chars.next();
                }
                if !current.trim().is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.trim().is_empty() {
        segments.push(current);
    }
    segments
}

fn tokenize_segment(segment: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = segment.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '\\' if !in_single => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn strip_env_assignments(tokens: &[String]) -> (Option<&str>, &[String]) {
    let mut idx = 0;
    while idx < tokens.len() {
        let tok = &tokens[idx];
        let is_env = tok.contains('=')
            && !tok.starts_with('=')
            && !tok.starts_with('-')
            && tok
                .split('=')
                .next()
                .is_some_and(|k| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
        if is_env {
            idx += 1;
        } else {
            break;
        }
    }
    if idx >= tokens.len() {
        (None, &[])
    } else {
        (Some(tokens[idx].as_str()), &tokens[idx + 1..])
    }
}

fn basename_lower(prog: &str) -> String {
    prog.rsplit(['/', '\\'])
        .next()
        .unwrap_or(prog)
        .to_ascii_lowercase()
}

fn is_destructive_command(program: &str, args: &[String]) -> bool {
    let prog = basename_lower(program);
    let lower_args: Vec<String> = args.iter().map(|a| a.to_ascii_lowercase()).collect();

    match prog.as_str() {
        "sudo" | "su" | "doas" | "pkexec" | "mkfs" | "dd" | "fdisk" | "parted" | "wipefs"
        | "shred" | "shutdown" | "reboot" | "halt" | "poweroff" | "format" | "format.com" => true,
        p if p.starts_with("mkfs.") => true,
        "rm" => is_destructive_rm(&lower_args),
        "rmdir" => lower_args.iter().any(|a| a == "/s"),
        "del" | "erase" => {
            lower_args.iter().any(|a| a == "/f") && lower_args.iter().any(|a| a == "/s")
        }
        "remove-item" => {
            lower_args.iter().any(|a| a == "-recurse") && lower_args.iter().any(|a| a == "-force")
        }
        "git" => is_destructive_git(&lower_args),
        "chmod" => lower_args
            .iter()
            .any(|a| a == "777" || a == "0777" || a == "a+rwx" || a == "ugo+rwx"),
        "diskutil" => lower_args.first().is_some_and(|sub| {
            matches!(
                sub.as_str(),
                "erase" | "erasedisk" | "erasevolume" | "zerodisk" | "randomdisk" | "partitiondisk"
            )
        }),
        "killall" => lower_args.iter().any(|a| a == "-9" || a == "-kill"),
        "kill" => lower_args.iter().any(|a| a == "-1"),
        _ => false,
    }
}

fn is_destructive_rm(args: &[String]) -> bool {
    let mut recursive = false;
    let mut force = false;
    let mut targets_root_or_home = false;

    for arg in args {
        if arg == "--recursive" {
            recursive = true;
        } else if arg == "--force" {
            force = true;
        } else if arg.starts_with('-') && !arg.starts_with("--") {
            let flags = &arg[1..];
            if flags.contains('r') || flags.contains('R') {
                recursive = true;
            }
            if flags.contains('f') {
                force = true;
            }
        } else if arg == "/" || arg == "/*" || arg == "~" || arg == "~/" || arg == ".." {
            targets_root_or_home = true;
        }
    }

    recursive && (force || targets_root_or_home)
}

fn is_destructive_git(args: &[String]) -> bool {
    // Skip global git flags such as `-C <dir>` or `-c key=val` to find the subcommand.
    let mut idx = 0;
    while idx < args.len() {
        let arg = args[idx].as_str();
        if matches!(arg, "-c" | "-C" | "--git-dir" | "--work-tree") {
            idx += 2;
        } else if arg.starts_with('-') {
            idx += 1;
        } else {
            break;
        }
    }
    let Some(sub) = args.get(idx).map(String::as_str) else {
        return false;
    };
    let rest = &args[idx + 1..];
    match sub {
        "push" => rest.iter().any(|a| {
            a == "--force"
                || a == "-f"
                || a == "--force-with-lease"
                || a.starts_with("--force-with-lease=")
                || (a.starts_with('+') && a.len() > 1)
        }),
        "reset" => rest.iter().any(|a| a == "--hard"),
        "clean" => rest.iter().any(|a| {
            a == "--force" || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('f'))
        }),
        _ => false,
    }
}

fn is_safe_read_only_command(program: &str, args: &[String]) -> bool {
    let prog = basename_lower(program);
    match prog.as_str() {
        "ls" | "pwd" | "cat" | "head" | "tail" | "wc" | "grep" | "rg" | "which" | "where"
        | "whoami" | "uname" | "date" | "echo" | "printf" | "stat" | "file" | "tree" | "du"
        | "df" | "env" | "printenv" | "true" | "false" | "test" | "diff" | "sort" | "uniq"
        | "cut" | "tr" => true,
        "find" => !args.iter().any(|a| {
            matches!(
                a.as_str(),
                "-exec" | "-execdir" | "-ok" | "-okdir" | "-delete"
            )
        }),
        "git" => is_safe_read_only_git(args),
        _ => false,
    }
}

fn is_safe_read_only_git(args: &[String]) -> bool {
    let mut idx = 0;
    while idx < args.len() {
        let arg = args[idx].as_str();
        if matches!(arg, "-C" | "--git-dir" | "--work-tree") {
            idx += 2;
        } else if arg.starts_with('-') {
            idx += 1;
        } else {
            break;
        }
    }
    let Some(sub) = args.get(idx).map(String::as_str) else {
        return false;
    };
    let rest = &args[idx + 1..];
    match sub {
        "status" | "diff" | "log" | "show" | "rev-parse" | "ls-files" | "blame" | "shortlog" => {
            true
        }
        "branch" => !rest.iter().any(|a| {
            matches!(
                a.as_str(),
                "-d" | "-D" | "--delete" | "-m" | "-M" | "--move" | "-c" | "-C" | "--copy"
            )
        }),
        _ => false,
    }
}
