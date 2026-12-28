//! Shared program-execution helpers: shell selection and argv construction, PowerShell UTF-16LE
//! Base64 encoding, POSIX single-quoting, terminal command building, Homebrew environment tables,
//! and ANSI/control-character sanitization for output lines and status messages.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Maximum characters kept in a one-line status message.
pub const MESSAGE_CHARS: usize = 200;

/// Fallback login shell on macOS when `$SHELL` is missing, relative, or not in `/etc/shells`.
pub const DEFAULT_MACOS_SHELL: &str = "/bin/zsh";

/// Fallback shells on Linux when `$SHELL` is missing, relative, or not in `/etc/shells`.
#[cfg(target_os = "linux")]
pub const LINUX_FALLBACK_SHELLS: [&str; 2] = ["/bin/bash", "/bin/sh"];

/// Standard `/etc/shells` path on Unix.
pub const ETC_SHELLS_PATH: &str = "/etc/shells";

/// Documented Homebrew prefixes on macOS (Apple Silicon, then Intel).
pub const BREW_CANDIDATES: [&str; 2] = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"];

/// Shell family derived from the executable's case-folded file stem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellFamily {
    /// `zsh`, `bash`, `sh`, `dash`: interactive login shell (`-i -l -c`).
    InteractiveLogin,
    /// `ksh`, `fish`: login shell without `-i` so job control stays off (`-l -c`).
    LoginOnly,
    /// `csh`, `tcsh`: interactive without `-l` because `-l` is only valid as a sole flag (`-i -c`).
    Csh,
    /// `pwsh`, `powershell`: PowerShell with UTF-16LE Base64 `-EncodedCommand`.
    PowerShell,
    /// Any other shell listed in `/etc/shells`: standard `-c`.
    Other,
}

impl ShellFamily {
    /// Classifies a shell executable path by its file stem.
    #[must_use]
    pub fn from_path(program: &Path) -> Self {
        let name = program
            .to_str()
            .and_then(|s| s.rsplit(['/', '\\']).next())
            .unwrap_or("");
        let stem = name
            .strip_suffix(".exe")
            .or_else(|| name.strip_suffix(".EXE"))
            .unwrap_or(name)
            .to_ascii_lowercase();
        match stem.as_str() {
            "zsh" | "bash" | "sh" | "dash" => Self::InteractiveLogin,
            "ksh" | "fish" => Self::LoginOnly,
            "csh" | "tcsh" => Self::Csh,
            "pwsh" | "powershell" => Self::PowerShell,
            _ => Self::Other,
        }
    }

    /// Display name for a shell executable path (for the Run row subtitle).
    #[must_use]
    pub fn display_name(program: &Path) -> String {
        let stem = program
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("shell");
        if stem.eq_ignore_ascii_case("pwsh") || stem.eq_ignore_ascii_case("powershell") {
            "PowerShell".to_owned()
        } else {
            stem.to_owned()
        }
    }
}

/// Builds the argument vector after `program` for running `command`.
#[must_use]
pub fn shell_argv(program: &Path, command: &str) -> Vec<OsString> {
    match ShellFamily::from_path(program) {
        ShellFamily::InteractiveLogin => vec![
            OsString::from("-i"),
            OsString::from("-l"),
            OsString::from("-c"),
            OsString::from(command),
        ],
        ShellFamily::LoginOnly => vec![
            OsString::from("-l"),
            OsString::from("-c"),
            OsString::from(command),
        ],
        ShellFamily::Csh => vec![
            OsString::from("-i"),
            OsString::from("-c"),
            OsString::from(command),
        ],
        ShellFamily::PowerShell => vec![
            OsString::from("-NoLogo"),
            OsString::from("-NoProfile"),
            OsString::from("-NonInteractive"),
            OsString::from("-EncodedCommand"),
            OsString::from(encode_powershell_command(command)),
        ],
        ShellFamily::Other => vec![OsString::from("-c"), OsString::from(command)],
    }
}

/// Resolves the macOS login shell: `env_shell` when it is an absolute path listed in `etc_shells`
/// (ignoring `#` comments and blank lines), otherwise [`DEFAULT_MACOS_SHELL`].
#[must_use]
pub fn resolve_login_shell(env_shell: Option<&str>, etc_shells: &Path) -> PathBuf {
    let Some(candidate) = env_shell.map(str::trim).filter(|s| !s.is_empty()) else {
        return PathBuf::from(DEFAULT_MACOS_SHELL);
    };
    let path = Path::new(candidate);
    if !path.is_absolute() {
        return PathBuf::from(DEFAULT_MACOS_SHELL);
    }
    let Ok(contents) = std::fs::read_to_string(etc_shells) else {
        return PathBuf::from(DEFAULT_MACOS_SHELL);
    };
    let listed = contents.lines().any(|line| {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        !trimmed.is_empty() && trimmed == candidate
    });
    if listed {
        path.to_path_buf()
    } else {
        PathBuf::from(DEFAULT_MACOS_SHELL)
    }
}

/// Resolves the Windows PowerShell executable: PowerShell 7 under `program_files` when present,
/// otherwise Windows PowerShell 5.1 under `system_root`.
#[must_use]
pub fn resolve_windows_shell(program_files: Option<&Path>, system_root: Option<&Path>) -> PathBuf {
    if let Some(pf) = program_files {
        let pwsh7 = pf.join("PowerShell").join("7").join("pwsh.exe");
        if pwsh7.is_file() {
            return pwsh7;
        }
    }
    let root = system_root.unwrap_or_else(|| Path::new(r"C:\Windows"));
    root.join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

/// Resolves this OS's default shell executable.
#[must_use]
pub fn default_shell_program() -> PathBuf {
    #[cfg(windows)]
    {
        let pf = std::env::var_os("ProgramFiles").map(PathBuf::from);
        let sr = std::env::var_os("SystemRoot").map(PathBuf::from);
        resolve_windows_shell(pf.as_deref(), sr.as_deref())
    }
    #[cfg(target_os = "linux")]
    {
        let env_shell = std::env::var("SHELL").ok();
        let etc_shells = Path::new(ETC_SHELLS_PATH);
        let resolved = resolve_login_shell(env_shell.as_deref(), etc_shells);
        if resolved.is_file() {
            return resolved;
        }
        for fallback in LINUX_FALLBACK_SHELLS {
            let p = PathBuf::from(fallback);
            if p.is_file() {
                return p;
            }
        }
        PathBuf::from("/bin/sh")
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let env_shell = std::env::var("SHELL").ok();
        resolve_login_shell(env_shell.as_deref(), Path::new(ETC_SHELLS_PATH))
    }
}

/// Encodes `command` as UTF-16LE Base64 for PowerShell's `-EncodedCommand`.
#[must_use]
pub fn encode_powershell_command(command: &str) -> String {
    let mut bytes = Vec::with_capacity(command.len() * 2);
    for unit in command.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    base64_encode(&bytes)
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Wraps `text` in POSIX single quotes, escaping embedded single quotes as `'\''`.
#[must_use]
pub fn posix_single_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for ch in text.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Formats the command payload for `Action::OpenTerminal`:
/// - `wt` (Windows): UTF-16LE Base64 for `-EncodedCommand`.
/// - `iterm` (macOS): `cd -- '<folder>' && <command>`.
/// - `terminal` / `ghostty` (macOS): a complete `#!/bin/sh` script invoking `login_shell` with its
///   family flags so aliases and login PATH match Enter.
#[must_use]
pub fn build_terminal_command(
    terminal_id: &str,
    folder: &str,
    command: &str,
    login_shell: &Path,
) -> String {
    if terminal_id == "wt" {
        return encode_powershell_command(command);
    }
    let line = if folder.is_empty() {
        command.to_owned()
    } else {
        format!("cd -- {} && {command}", posix_single_quote(folder))
    };
    if terminal_id == "iterm" {
        return line;
    }
    let shell_str = login_shell.to_string_lossy();
    let flags = match ShellFamily::from_path(login_shell) {
        ShellFamily::InteractiveLogin => "-i -l -c",
        ShellFamily::LoginOnly => "-l -c",
        ShellFamily::Csh => "-i -c",
        ShellFamily::PowerShell | ShellFamily::Other => "-c",
    };
    format!(
        "#!/bin/sh\nexec {} {flags} {}\n",
        posix_single_quote(&shell_str),
        posix_single_quote(&line)
    )
}

/// Returns the first existing `brew` executable among `candidates`.
#[must_use]
pub fn find_brew(candidates: &[&Path]) -> Option<PathBuf> {
    candidates
        .iter()
        .find(|p| p.is_file())
        .map(|p| (*p).to_path_buf())
}

/// Finds `brew` at Homebrew's two documented macOS prefixes.
#[must_use]
pub fn find_system_brew() -> Option<PathBuf> {
    let paths: [&Path; 2] = [Path::new(BREW_CANDIDATES[0]), Path::new(BREW_CANDIDATES[1])];
    find_brew(&paths)
}

/// Environment additions for read-only Homebrew catalog loads: offline, plain text, no hints.
#[must_use]
pub fn brew_load_env() -> Vec<(OsString, OsString)> {
    vec![
        (
            OsString::from("HOMEBREW_NO_AUTO_UPDATE"),
            OsString::from("1"),
        ),
        (OsString::from("HOMEBREW_NO_ENV_HINTS"), OsString::from("1")),
        (OsString::from("HOMEBREW_NO_COLOR"), OsString::from("1")),
        (OsString::from("HOMEBREW_NO_EMOJI"), OsString::from("1")),
    ]
}

/// Environment additions for Homebrew install and upgrade operations: keeps auto-update on,
/// disables interactive prompts and cask-app quitting.
#[must_use]
pub fn brew_op_env() -> Vec<(OsString, OsString)> {
    vec![
        (OsString::from("HOMEBREW_NO_ENV_HINTS"), OsString::from("1")),
        (OsString::from("HOMEBREW_NO_COLOR"), OsString::from("1")),
        (OsString::from("HOMEBREW_NO_EMOJI"), OsString::from("1")),
        (OsString::from("HOMEBREW_NO_ASK"), OsString::from("1")),
        (
            OsString::from("HOMEBREW_NO_UPGRADE_QUIT_CASKS"),
            OsString::from("1"),
        ),
    ]
}

/// Strips ANSI CSI/OSC escape sequences and control characters, keeping printable text.
#[must_use]
pub fn strip_ansi_and_controls(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            skip_ansi_escape(&mut chars);
            continue;
        }
        if ch.is_control() {
            continue;
        }
        out.push(ch);
    }
    out
}

/// Strips ANSI CSI/OSC escape sequences and control characters, trims, and cuts to [`MESSAGE_CHARS`].
#[must_use]
pub fn sanitize_line(raw: &str) -> String {
    let clean = strip_ansi_and_controls(raw);
    cut_chars(clean.trim(), MESSAGE_CHARS)
}

/// Cuts `text` to at most `max_chars` Unicode scalar values.
#[must_use]
pub fn cut_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Returns the last non-empty sanitized line from raw program output bytes.
#[must_use]
pub fn last_non_empty_clean_line(output: &[u8]) -> String {
    let text = String::from_utf8_lossy(output);
    for line in text.lines().rev() {
        let clean = sanitize_line(line);
        if !clean.is_empty() {
            return clean;
        }
    }
    String::new()
}

/// Formats an elapsed duration in milliseconds for status subtitles (`0.3 s` under 10 s, `12 s` at/above).
#[must_use]
pub fn format_duration_words(duration_ms: u64) -> String {
    if duration_ms < 10_000 {
        let tenths = duration_ms / 100;
        format!("{}.{} s", tenths / 10, tenths % 10)
    } else {
        format!("{} s", duration_ms / 1_000)
    }
}

fn skip_ansi_escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.peek().copied() {
        Some('[') => {
            chars.next();
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
        Some(']') => {
            chars.next();
            while let Some(c) = chars.next() {
                if c == '\x07' || (c == '\x1b' && chars.peek() == Some(&'\\')) {
                    if c == '\x1b' {
                        chars.next();
                    }
                    break;
                }
            }
        }
        Some(_) => {
            chars.next();
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_testkit::Scratch;

    #[test]
    fn shell_families_build_their_argv() {
        let cmd = "echo hi";
        for path in ["/x/bin/zsh", "/x/bin/bash", "/x/bin/sh", "/x/bin/dash"] {
            assert_eq!(
                shell_argv(Path::new(path), cmd),
                vec!["-i", "-l", "-c", cmd]
                    .into_iter()
                    .map(OsString::from)
                    .collect::<Vec<_>>()
            );
        }
        for path in ["/x/bin/ksh", "/x/bin/fish"] {
            assert_eq!(
                shell_argv(Path::new(path), cmd),
                vec!["-l", "-c", cmd]
                    .into_iter()
                    .map(OsString::from)
                    .collect::<Vec<_>>()
            );
        }
        for path in ["/x/bin/csh", "/x/bin/tcsh"] {
            assert_eq!(
                shell_argv(Path::new(path), cmd),
                vec!["-i", "-c", cmd]
                    .into_iter()
                    .map(OsString::from)
                    .collect::<Vec<_>>()
            );
        }
        assert_eq!(
            shell_argv(Path::new("/x/bin/customsh"), cmd),
            vec![OsString::from("-c"), OsString::from(cmd)]
        );
        let pwsh = shell_argv(Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe"), cmd);
        assert_eq!(pwsh.len(), 5);
        assert_eq!(pwsh[0], "-NoLogo");
        assert_eq!(pwsh[1], "-NoProfile");
        assert_eq!(pwsh[2], "-NonInteractive");
        assert_eq!(pwsh[3], "-EncodedCommand");
        assert_eq!(pwsh[4], OsString::from(encode_powershell_command(cmd)));
    }

    #[test]
    fn powershell_gets_utf16le_base64() {
        // Exact UTF-16LE Base64 for `Write-Host 'a$ğ😀'`.
        let cmd = "Write-Host 'a$ğ😀'";
        let encoded = encode_powershell_command(cmd);
        assert_eq!(encoded, "VwByAGkAdABlAC0ASABvAHMAdAAgACcAYQAkAB8BPdgA3icA");
    }

    #[cfg(unix)]
    #[test]
    fn the_login_shell_must_be_listed() {
        let dir = Scratch::new("programs", "etc_shells");
        let shells = dir.path().join("shells");
        std::fs::write(
            &shells,
            "# comment\n\n/bin/zsh\n/opt/homebrew/bin/fish # inline\n",
        )
        .unwrap();

        assert_eq!(
            resolve_login_shell(Some("/opt/homebrew/bin/fish"), &shells),
            PathBuf::from("/opt/homebrew/bin/fish")
        );
        assert_eq!(
            resolve_login_shell(None, &shells),
            PathBuf::from(DEFAULT_MACOS_SHELL)
        );
        assert_eq!(
            resolve_login_shell(Some("bin/zsh"), &shells),
            PathBuf::from(DEFAULT_MACOS_SHELL)
        );
        assert_eq!(
            resolve_login_shell(Some("/tmp/evil"), &shells),
            PathBuf::from(DEFAULT_MACOS_SHELL)
        );
    }

    #[test]
    fn the_windows_shell_prefers_powershell_7() {
        let dir = Scratch::new("programs", "win_shell");
        let pf = dir.path().join("pf");
        let sr = dir.path().join("win");
        assert_eq!(
            resolve_windows_shell(Some(&pf), Some(&sr)),
            sr.join("System32")
                .join("WindowsPowerShell")
                .join("v1.0")
                .join("powershell.exe")
        );
        let pwsh7 = pf.join("PowerShell").join("7").join("pwsh.exe");
        std::fs::create_dir_all(pwsh7.parent().unwrap()).unwrap();
        std::fs::write(&pwsh7, b"").unwrap();
        assert_eq!(resolve_windows_shell(Some(&pf), Some(&sr)), pwsh7);
    }

    #[test]
    fn the_script_field_runs_the_login_shell_with_enters_flags() {
        let shell = Path::new("/x/bin/zsh");
        let cmd = "echo 'hi' $HOME\nwc -l";
        let folder = "/Users/a b";
        let script = build_terminal_command("terminal", folder, cmd, shell);
        assert_eq!(
            script,
            "#!/bin/sh\nexec '/x/bin/zsh' -i -l -c 'cd -- '\\''/Users/a b'\\'' && echo '\\''hi'\\'' $HOME\nwc -l'\n"
        );
        let ghostty = build_terminal_command("ghostty", folder, cmd, shell);
        assert_eq!(ghostty, script);
        let iterm = build_terminal_command("iterm", folder, cmd, shell);
        assert_eq!(iterm, "cd -- '/Users/a b' && echo 'hi' $HOME\nwc -l");
    }

    #[test]
    fn brew_envs_match_their_contracts() {
        let load = brew_load_env();
        assert!(
            load.iter()
                .any(|(k, v)| k == "HOMEBREW_NO_AUTO_UPDATE" && v == "1")
        );
        assert!(
            load.iter()
                .any(|(k, v)| k == "HOMEBREW_NO_ENV_HINTS" && v == "1")
        );
        assert!(
            load.iter()
                .any(|(k, v)| k == "HOMEBREW_NO_COLOR" && v == "1")
        );
        assert!(
            load.iter()
                .any(|(k, v)| k == "HOMEBREW_NO_EMOJI" && v == "1")
        );

        let op = brew_op_env();
        assert!(!op.iter().any(|(k, _)| k == "HOMEBREW_NO_AUTO_UPDATE"));
        assert!(op.iter().any(|(k, v)| k == "HOMEBREW_NO_ASK" && v == "1"));
        assert!(
            op.iter()
                .any(|(k, v)| k == "HOMEBREW_NO_UPGRADE_QUIT_CASKS" && v == "1")
        );
    }
}
