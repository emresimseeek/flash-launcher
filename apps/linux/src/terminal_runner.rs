//! Executes `Action::OpenTerminal` and `Action::OpenInApp` on Linux across supported emulators.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::desktop;

/// Parses and executes `Action::OpenTerminal("<id>\n<kind>\n<folder>\n<profile>\n<command>")`.
pub fn open_terminal(payload: &str, data_dir: &Path) -> Result<(), String> {
    let mut parts = payload.splitn(5, '\n');
    let term_id = parts.next().unwrap_or("");
    let _kind = parts.next().unwrap_or("window");
    let folder = parts.next().unwrap_or("");
    let _profile = parts.next().unwrap_or("");
    let command = parts.next().unwrap_or("");

    let program = resolve_linux_terminal(term_id)?;
    let mut cmd = Command::new(&program);
    if !folder.is_empty() && Path::new(folder).is_dir() {
        cmd.current_dir(folder);
        add_working_dir_arg(&mut cmd, &program, folder);
    }

    if !command.is_empty() {
        let script_path = write_temp_script(data_dir, command)?;
        add_exec_args(&mut cmd, &program, &script_path);
    }

    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not launch {program}: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Parses and executes `Action::OpenInApp("<mode>\n<app>\n<path1>\n...")`.
pub fn open_in_app(payload: &str) -> Result<(), String> {
    let mut lines = payload.split('\n');
    let _mode = lines.next().unwrap_or("documents");
    let app = lines.next().unwrap_or("");
    let paths: Vec<&str> = lines.filter(|p| !p.is_empty()).collect();
    if app.is_empty() || paths.is_empty() {
        return Err("Invalid OpenInApp payload.".to_owned());
    }

    let mut cmd = if Path::new(app).extension().is_some_and(|e| e == "desktop") {
        let id = Path::new(app)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut c = Command::new("gtk-launch");
        c.arg(id);
        c
    } else {
        Command::new(app)
    };
    for p in paths {
        cmd.arg(p);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not open app: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn resolve_linux_terminal(term_id: &str) -> Result<String, String> {
    let preferred = match term_id {
        "kitty" | "ghostty" | "foot" | "alacritty" | "wezterm" | "konsole" | "gnome-terminal"
        | "xterm" => Some(term_id),
        _ => None,
    };
    if let Some((prog, _)) = desktop::find_terminal_program(preferred) {
        return Ok(prog);
    }
    let env_term = std::env::var("TERMINAL").ok();
    desktop::find_terminal_program(env_term.as_deref())
        .map(|(p, _)| p)
        .ok_or_else(|| "No supported terminal emulator found.".to_owned())
}

fn add_working_dir_arg(cmd: &mut Command, program: &str, folder: &str) {
    match program_stem(program) {
        "kitty" => {
            cmd.args(["--directory", folder]);
        }
        "ghostty" => {
            cmd.arg(format!("--working-directory={folder}"));
        }
        "foot" => {
            cmd.args(["--working-directory", folder]);
        }
        "alacritty" => {
            cmd.args(["--working-directory", folder]);
        }
        "wezterm" => {
            cmd.args(["start", "--cwd", folder]);
        }
        "konsole" => {
            cmd.args(["--workdir", folder]);
        }
        "gnome-terminal" => {
            cmd.arg(format!("--working-directory={folder}"));
        }
        _ => {}
    }
}

fn add_exec_args(cmd: &mut Command, program: &str, script_path: &Path) {
    let path_str = script_path.to_string_lossy().into_owned();
    match program_stem(program) {
        "gnome-terminal" => {
            cmd.args(["--", "/bin/sh", &path_str]);
        }
        "wezterm" => {
            cmd.args(["--", "/bin/sh", &path_str]);
        }
        "xdg-terminal-exec" => {
            cmd.args(["/bin/sh", &path_str]);
        }
        _ => {
            cmd.args(["-e", "/bin/sh", &path_str]);
        }
    }
}

fn program_stem(program: &str) -> &str {
    Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program)
}

fn write_temp_script(data_dir: &Path, command: &str) -> Result<PathBuf, String> {
    let dir = data_dir.join("terminal-scripts");
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create script dir: {e}"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = dir.join(format!("run-{}-{stamp}.sh", std::process::id()));
    let body = if command.starts_with("#!") {
        command.to_owned()
    } else {
        format!("#!/bin/sh\n{command}\n")
    };
    fs::write(&path, body).map_err(|e| format!("Could not write terminal script: {e}"))?;
    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o700));
    Ok(path)
}
