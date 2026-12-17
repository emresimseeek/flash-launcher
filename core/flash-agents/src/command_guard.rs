//! Static shell command risk classification (`SafeReadOnly`, `StandardShell`, `Destructive`).

use serde::{Deserialize, Serialize};

use crate::model::ApprovalRisk;

/// Maximum recursion depth when unwrapping nested subshells, `$(...)`, or `sh -c` payloads.
const MAX_CLASSIFY_DEPTH: u8 = 8;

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
        classify_inner(command, 0)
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

fn classify_inner(command: &str, depth: u8) -> CommandClass {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return CommandClass::StandardShell;
    }

    if contains_pipe_to_shell(trimmed) {
        return CommandClass::Destructive;
    }

    // Recursively inspect any embedded command substitutions (`$(...)`, `` `...` ``, `<(...)`,
    // `>(...)`, `=(...)`) so destructive commands hidden inside arguments are never downgraded.
    if depth < MAX_CLASSIFY_DEPTH {
        for sub in extract_embedded_substitutions(trimmed) {
            if classify_inner(&sub, depth + 1) == CommandClass::Destructive {
                return CommandClass::Destructive;
            }
        }
    }

    // Windows `cmd.exe` does NOT treat single quotes as delimiters, so `'x & rd /s /q ...'`
    // splits at `&` / `|`. Inspect cmd.exe-style segments when single quotes contain operators.
    if depth < MAX_CLASSIFY_DEPTH
        && trimmed.contains('\'')
        && (trimmed.contains('&') || trimmed.contains('|'))
    {
        for segment in split_shell_segments_inner(trimmed, false) {
            let tokens = tokenize_segment_inner(&segment, false);
            if !tokens.is_empty()
                && classify_tokens(&tokens, depth + 1) == CommandClass::Destructive
            {
                return CommandClass::Destructive;
            }
        }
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
        let seg_class = classify_tokens(&tokens, depth);
        if seg_class == CommandClass::Destructive {
            return CommandClass::Destructive;
        }
        if seg_class != CommandClass::SafeReadOnly {
            all_safe_read = false;
        }
    }

    if all_safe_read {
        CommandClass::SafeReadOnly
    } else {
        CommandClass::StandardShell
    }
}

enum WrapperOutcome<'a> {
    Continue(&'a [String]),
    Final(CommandClass),
    NotWrapper,
}

fn unwrap_command_wrapper<'a>(prog: &str, args: &'a [String], depth: u8) -> WrapperOutcome<'a> {
    match prog {
        "command" => unwrap_or_standard(skip_flags(args, &["-p", "-v", "-V"])),
        "exec" => unwrap_or_standard(skip_flags_with_value(args, &["-c", "-l"], &["-a"])),
        "builtin" | "nohup" => unwrap_or_standard(args),
        "time" => unwrap_or_standard(skip_flags(args, &["-p"])),
        "nice" => unwrap_or_standard(skip_nice_flags(args)),
        "env" => {
            if args.is_empty() {
                return WrapperOutcome::Final(CommandClass::SafeReadOnly);
            }
            let rest = skip_env_flags(args);
            if !rest.is_empty() && classify_tokens(rest, depth) == CommandClass::Destructive {
                WrapperOutcome::Final(CommandClass::Destructive)
            } else {
                WrapperOutcome::Final(CommandClass::StandardShell)
            }
        }
        "xargs" => {
            let rest = skip_xargs_flags(args);
            if !rest.is_empty() && classify_tokens(rest, depth) == CommandClass::Destructive {
                WrapperOutcome::Final(CommandClass::Destructive)
            } else {
                WrapperOutcome::Final(CommandClass::StandardShell)
            }
        }
        "eval" => {
            if depth < MAX_CLASSIFY_DEPTH
                && !args.is_empty()
                && classify_inner(&args.join(" "), depth + 1) == CommandClass::Destructive
            {
                WrapperOutcome::Final(CommandClass::Destructive)
            } else {
                WrapperOutcome::Final(CommandClass::StandardShell)
            }
        }
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "ash" | "cmd" | "cmd.exe"
        | "powershell" | "powershell.exe" | "pwsh" => {
            if depth < MAX_CLASSIFY_DEPTH
                && let Some(payload) = extract_shell_inline_command(prog, args)
                && classify_inner(&payload, depth + 1) == CommandClass::Destructive
            {
                WrapperOutcome::Final(CommandClass::Destructive)
            } else {
                WrapperOutcome::Final(CommandClass::StandardShell)
            }
        }
        _ => WrapperOutcome::NotWrapper,
    }
}

fn unwrap_or_standard(rest: &[String]) -> WrapperOutcome<'_> {
    if rest.is_empty() {
        WrapperOutcome::Final(CommandClass::StandardShell)
    } else {
        WrapperOutcome::Continue(rest)
    }
}

fn classify_tokens(tokens: &[String], depth: u8) -> CommandClass {
    let mut slice = tokens;
    for _ in 0..8 {
        let (program, args) = strip_env_assignments(slice);
        let Some(program) = program else {
            return CommandClass::StandardShell;
        };
        if program == "!" {
            if args.is_empty() {
                return CommandClass::StandardShell;
            }
            slice = args;
            continue;
        }

        let prog = basename_lower(program);
        match unwrap_command_wrapper(&prog, args, depth) {
            WrapperOutcome::Continue(next) => {
                slice = next;
                continue;
            }
            WrapperOutcome::Final(class) => return class,
            WrapperOutcome::NotWrapper => {}
        }

        if is_destructive_command(program, args) {
            return CommandClass::Destructive;
        }
        if is_safe_read_only_command(program, args) {
            return CommandClass::SafeReadOnly;
        }
        return CommandClass::StandardShell;
    }

    CommandClass::StandardShell
}

fn contains_unsafe_shell_syntax(cmd: &str) -> bool {
    // Any redirection, command/process substitution, subshell, brace group, or newline
    // disqualifies SafeReadOnly.
    cmd.contains('>')
        || cmd.contains("$(")
        || cmd.contains('`')
        || cmd.contains("<<")
        || cmd.contains("<(")
        || cmd.contains(">(")
        || cmd.contains("=(")
        || cmd.contains('\n')
        || cmd.contains('\r')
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
                "sh" | "bash"
                    | "zsh"
                    | "dash"
                    | "ksh"
                    | "fish"
                    | "pwsh"
                    | "powershell"
                    | "sudo"
                    | "env"
            )
        })
    })
}

/// Extracts nested command strings inside `$(...)`, `<(...)`, `>(...)`, `=(...)`, and `` `...` ``
/// (outside single quotes) for recursive destructive inspection.
fn extract_embedded_substitutions(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = cmd.as_bytes();
    let mut i = 0;
    let mut in_single = false;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && !in_single {
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == b'\'' {
            in_single = !in_single;
            i += 1;
            continue;
        }
        if in_single {
            i += 1;
            continue;
        }

        if b == b'`' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() {
                if bytes[j] == b'\\' {
                    j = (j + 2).min(bytes.len());
                    continue;
                }
                if bytes[j] == b'`' {
                    break;
                }
                j += 1;
            }
            if j > start {
                out.push(cmd[start..j].to_owned());
            }
            i = (j + 1).min(bytes.len());
            continue;
        }

        if (b == b'$' || b == b'<' || b == b'>' || b == b'=') && bytes.get(i + 1) == Some(&b'(') {
            let start = i + 2;
            let mut j = start;
            let mut paren_depth = 1usize;
            let mut sub_single = false;
            let mut sub_double = false;
            while j < bytes.len() && paren_depth > 0 {
                let c = bytes[j];
                if c == b'\\' && !sub_single {
                    j = (j + 2).min(bytes.len());
                    continue;
                }
                if c == b'\'' && !sub_double {
                    sub_single = !sub_single;
                } else if c == b'"' && !sub_single {
                    sub_double = !sub_double;
                } else if !sub_single && !sub_double {
                    if c == b'(' {
                        paren_depth += 1;
                    } else if c == b')' {
                        paren_depth -= 1;
                        if paren_depth == 0 {
                            break;
                        }
                    }
                }
                j += 1;
            }
            if j > start {
                out.push(cmd[start..j].to_owned());
            }
            i = (j + 1).min(bytes.len());
            continue;
        }

        i += 1;
    }

    out
}

fn split_shell_segments(cmd: &str) -> Vec<String> {
    split_shell_segments_inner(cmd, true)
}

fn split_shell_segments_inner(cmd: &str, respect_single_quotes: bool) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = cmd.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\'' if respect_single_quotes && !in_double => {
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
            ';' | '\n' | '\r' | '(' | ')' | '{' | '}' if !in_single && !in_double => {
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
    tokenize_segment_inner(segment, true)
}

fn tokenize_segment_inner(segment: &str, respect_single_quotes: bool) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = segment.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\'' if respect_single_quotes && !in_double => in_single = !in_single,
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

fn skip_flags<'a>(args: &'a [String], flags: &[&str]) -> &'a [String] {
    let mut idx = 0;
    while idx < args.len() {
        let a = args[idx].as_str();
        if a == "--" {
            idx += 1;
            break;
        }
        if flags.contains(&a) {
            idx += 1;
        } else {
            break;
        }
    }
    &args[idx..]
}

fn skip_flags_with_value<'a>(
    args: &'a [String],
    unary: &[&str],
    with_val: &[&str],
) -> &'a [String] {
    let mut idx = 0;
    while idx < args.len() {
        let a = args[idx].as_str();
        if a == "--" {
            idx += 1;
            break;
        }
        if unary.contains(&a) {
            idx += 1;
        } else if with_val.contains(&a) {
            idx = (idx + 2).min(args.len());
        } else {
            break;
        }
    }
    &args[idx..]
}

fn skip_nice_flags(args: &[String]) -> &[String] {
    let mut idx = 0;
    while idx < args.len() {
        let a = args[idx].as_str();
        if a == "--" {
            idx += 1;
            break;
        }
        if a == "-n" || a == "--adjustment" {
            idx = (idx + 2).min(args.len());
        } else if a.starts_with("--adjustment=")
            || (a.starts_with('-')
                && a.len() > 1
                && a[1..].chars().all(|c| c.is_ascii_digit() || c == '-'))
        {
            idx += 1;
        } else {
            break;
        }
    }
    &args[idx..]
}

fn skip_env_flags(args: &[String]) -> &[String] {
    let mut idx = 0;
    while idx < args.len() {
        let a = args[idx].as_str();
        if a == "--" {
            idx += 1;
            break;
        }
        if matches!(a, "-u" | "-C" | "-S" | "--unset" | "--chdir") {
            idx = (idx + 2).min(args.len());
        } else if a.starts_with('-') {
            idx += 1;
        } else {
            break;
        }
    }
    &args[idx..]
}

fn skip_xargs_flags(args: &[String]) -> &[String] {
    let mut idx = 0;
    while idx < args.len() {
        let a = args[idx].as_str();
        if a == "--" {
            idx += 1;
            break;
        }
        if matches!(
            a,
            "-n" | "-L" | "-l" | "-P" | "-I" | "-i" | "-d" | "-E" | "-e" | "-s" | "-a" | "-J"
        ) {
            idx = (idx + 2).min(args.len());
        } else if a.starts_with('-') {
            idx += 1;
        } else {
            break;
        }
    }
    &args[idx..]
}

fn extract_shell_inline_command(prog: &str, args: &[String]) -> Option<String> {
    let mut idx = 0;
    while idx < args.len() {
        let lower = args[idx].to_ascii_lowercase();
        let is_exec_flag = match prog {
            "cmd" | "cmd.exe" => matches!(lower.as_str(), "/c" | "/k"),
            "powershell" | "powershell.exe" | "pwsh" => {
                matches!(
                    lower.as_str(),
                    "-c" | "-command" | "-encodedcommand" | "-enc"
                )
            }
            _ => {
                lower == "-c"
                    || (lower.starts_with('-')
                        && !lower.starts_with("--")
                        && lower[1..].contains('c'))
            }
        };
        if is_exec_flag {
            let rest = &args[idx + 1..];
            if !rest.is_empty() {
                return Some(rest.join(" "));
            }
        }
        idx += 1;
    }
    None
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
        "rd" | "rmdir" => lower_args.iter().any(|a| a == "/s"),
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
        "ls" | "pwd" | "cat" | "head" | "tail" | "wc" | "grep" | "which" | "where" | "whoami"
        | "uname" | "date" | "echo" | "printf" | "stat" | "file" | "tree" | "du" | "df"
        | "printenv" | "true" | "false" | "test" | "diff" | "uniq" | "cut" | "tr" => true,
        "rg" => !args.iter().any(|a| {
            a == "--pre"
                || a.starts_with("--pre=")
                || a == "--pre-glob"
                || a.starts_with("--pre-glob=")
        }),
        "sort" => !args.iter().any(|a| {
            a == "-o"
                || a == "--output"
                || a.starts_with("--output=")
                || a == "--compress-program"
                || a.starts_with("--compress-program=")
                || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('o'))
        }),
        "find" => !args.iter().any(|a| {
            matches!(
                a.as_str(),
                "-exec"
                    | "-execdir"
                    | "-ok"
                    | "-okdir"
                    | "-delete"
                    | "-fprint"
                    | "-fprint0"
                    | "-fprintf"
                    | "-fls"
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
        if arg == "-C" {
            idx += 2;
        } else if arg.starts_with("-c")
            || arg == "--config-env"
            || arg.starts_with("--config-env=")
            || arg == "--exec-path"
            || arg.starts_with("--exec-path=")
            || arg == "--git-dir"
            || arg.starts_with("--git-dir=")
            || arg == "--work-tree"
            || arg.starts_with("--work-tree=")
            || arg == "--ext-diff"
        {
            return false;
        } else if matches!(arg, "--no-pager" | "-P" | "--literal-pathspecs") {
            idx += 1;
        } else if arg.starts_with('-') {
            return false;
        } else {
            break;
        }
    }
    let Some(sub) = args.get(idx).map(String::as_str) else {
        return false;
    };
    let rest = &args[idx + 1..];
    match sub {
        "status" | "rev-parse" | "ls-files" | "blame" | "shortlog" => true,
        "diff" | "log" | "show" => !rest.iter().any(|a| {
            a == "--output" || a.starts_with("--output=") || a == "--ext-diff" || a == "--textconv"
        }),
        "branch" => is_safe_read_only_git_branch(rest),
        _ => false,
    }
}

fn is_safe_read_only_git_branch(rest: &[String]) -> bool {
    let mut explicit_list = false;
    let mut idx = 0;
    while idx < rest.len() {
        let a = rest[idx].as_str();
        if matches!(a, "--list" | "-l") {
            explicit_list = true;
            idx += 1;
        } else if matches!(
            a,
            "-a" | "--all"
                | "-r"
                | "--remotes"
                | "-v"
                | "-vv"
                | "--verbose"
                | "--show-current"
                | "--merged"
                | "--no-merged"
                | "--no-color"
                | "--color"
                | "--column"
                | "--no-column"
                | "--no-abbrev"
                | "-i"
                | "--ignore-case"
        ) || a.starts_with("--format=")
            || a.starts_with("--sort=")
            || a.starts_with("--color=")
            || a.starts_with("--contains=")
            || a.starts_with("--no-contains=")
            || a.starts_with("--merged=")
            || a.starts_with("--no-merged=")
            || a.starts_with("--points-at=")
            || a.starts_with("--abbrev=")
        {
            idx += 1;
        } else if matches!(
            a,
            "--contains" | "--no-contains" | "--format" | "--sort" | "--points-at"
        ) {
            idx += 2;
        } else if a.starts_with('-') {
            // Reject any mutating or unknown flag (`-f`, `-d`, `-D`, `-m`, `-M`, `-c`, `-C`, `-u`, etc.).
            return false;
        } else {
            // Positional args on `git branch` create a branch unless `--list` was requested.
            if !explicit_list {
                return false;
            }
            idx += 1;
        }
    }
    true
}
