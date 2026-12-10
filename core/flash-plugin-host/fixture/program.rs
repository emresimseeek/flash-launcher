//! Zero-dependency fixture binary for testing the one-shot program runner and password CLI runs.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;

fn main() -> ExitCode {
    if let Some(code) = maybe_run_password_fixture() {
        return code;
    }
    let mut args = std::env::args().skip(1);
    let Some(mode) = args.next() else {
        return ExitCode::from(2);
    };
    match mode.as_str() {
        "exit" => {
            let code = args.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            ExitCode::from(code)
        }
        "park" => park_forever(),
        "tree" => {
            let Some(pid_file) = args.next() else {
                return ExitCode::from(2);
            };
            run_tree(&pid_file)
        }
        "flood" => {
            let bytes = args
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(2 * 1024 * 1024);
            let chunk = [b'x'; 8192];
            let mut stdout = std::io::stdout().lock();
            let mut remaining = bytes;
            while remaining > 0 {
                let n = remaining.min(chunk.len());
                if stdout.write_all(&chunk[..n]).is_err() {
                    break;
                }
                remaining -= n;
            }
            let _ = stdout.flush();
            park_forever()
        }
        "stdout_stderr" => {
            let _ = std::io::stdout().write_all(b"out-line\n");
            let _ = std::io::stdout().flush();
            let _ = std::io::stderr().write_all(b"err-line\n");
            let _ = std::io::stderr().flush();
            ExitCode::SUCCESS
        }
        "interleave" => {
            if let Some(out_bytes) = args.next().and_then(|s| s.parse::<usize>().ok()) {
                let err_bytes = args
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1024 * 1024);
                run_interleave(out_bytes, err_bytes)
            } else {
                run_extra_mode("interleave", &mut args)
            }
        }
        "check_env" => {
            let key = args.next().unwrap_or_default();
            let expected = args.next().unwrap_or_default();
            let result = match std::env::var(&key) {
                Ok(val) if val == expected => "match",
                Ok(_) => "mismatch",
                Err(_) => "missing",
            };
            let _ = std::io::stdout().write_all(result.as_bytes());
            let _ = std::io::stdout().flush();
            ExitCode::SUCCESS
        }
        "cwd" => {
            if let Ok(dir) = std::env::current_dir() {
                let _ = writeln!(std::io::stdout(), "{}", dir.display());
            }
            ExitCode::SUCCESS
        }
        "print" => {
            let text = args.next().unwrap_or_default();
            let _ = std::io::stdout().write_all(text.as_bytes());
            let _ = std::io::stdout().flush();
            ExitCode::SUCCESS
        }
        "stream" | "env" | "tail_flood" | "park_pid" => run_extra_mode(mode.as_str(), &mut args),
        #[cfg(unix)]
        "escaped_parent" => {
            let Some(sock) = args.next() else {
                return ExitCode::from(2);
            };
            let Some(pid_file) = args.next() else {
                return ExitCode::from(2);
            };
            run_escaped_parent(&sock, &pid_file)
        }
        #[cfg(unix)]
        "escaped_child" => {
            let Some(sock) = args.next() else {
                return ExitCode::from(2);
            };
            run_escaped_child(&sock)
        }
        _ => ExitCode::from(2),
    }
}

fn run_extra_mode(mode: &str, args: &mut impl Iterator<Item = String>) -> ExitCode {
    match mode {
        "stream" => {
            let Some(marker) = args.next() else {
                return ExitCode::from(2);
            };
            let _ = std::io::stdout().write_all(b"first-line\n");
            let _ = std::io::stdout().flush();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !std::path::Path::new(&marker).exists() {
                if std::time::Instant::now() >= end {
                    return ExitCode::from(3);
                }
                thread::sleep(std::time::Duration::from_millis(5));
            }
            let _ = std::io::stdout().write_all(b"second-line\n");
            let _ = std::io::stdout().flush();
            ExitCode::SUCCESS
        }
        "interleave" => {
            let mut out = std::io::stdout().lock();
            let mut err = std::io::stderr().lock();
            for i in 1..=3 {
                let _ = writeln!(out, "out-{i}");
                let _ = out.flush();
                let _ = writeln!(err, "err-{i}");
                let _ = err.flush();
            }
            ExitCode::SUCCESS
        }
        "env" => {
            let key = args.next().unwrap_or_default();
            let val = std::env::var(key).unwrap_or_default();
            let _ = std::io::stdout().write_all(val.as_bytes());
            let _ = std::io::stdout().flush();
            ExitCode::SUCCESS
        }
        "tail_flood" => {
            let bytes = args
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(10 * 1024);
            let mut out = std::io::stdout().lock();
            let mut written = 0usize;
            let mut n = 0usize;
            while written < bytes {
                let line = format!("line-{n:06}\n");
                if out.write_all(line.as_bytes()).is_err() {
                    break;
                }
                written += line.len();
                n += 1;
            }
            let _ = out.write_all(b"END-MARKER\n");
            let _ = out.flush();
            ExitCode::SUCCESS
        }
        "park_pid" => {
            let Some(pid_file) = args.next() else {
                return ExitCode::from(2);
            };
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&pid_file)
            {
                let _ = writeln!(f, "{}", std::process::id());
            }
            park_forever()
        }
        _ => ExitCode::from(2),
    }
}

fn maybe_run_password_fixture() -> Option<ExitCode> {
    match exe_stem().as_deref() {
        Some("op") => Some(run_op_fixture()),
        Some("bw") => Some(run_bw_fixture()),
        _ => None,
    }
}

fn exe_stem() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.file_stem()?.to_string_lossy().into_owned())
}

fn fixture_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

fn read_script(stem: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(dir) = fixture_dir() else {
        return map;
    };
    let path = dir.join(format!("{stem}.fixture"));
    let Ok(text) = fs::read_to_string(path) else {
        return map;
    };
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_owned(), v.to_owned());
        }
    }
    map
}

fn record_call(stem: &str, command: &str) {
    let Some(dir) = fixture_dir() else {
        return;
    };
    let path = dir.join(format!("{stem}.calls"));
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{command}");
    }
}

fn write_out(text: &str) {
    let _ = std::io::stdout().write_all(text.as_bytes());
    let _ = std::io::stdout().flush();
}

fn write_err(text: &str) {
    let _ = std::io::stderr().write_all(text.as_bytes());
    let _ = std::io::stderr().flush();
}

fn run_op_fixture() -> ExitCode {
    let script = read_script("op");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map_or("", String::as_str);
    let sub = args.get(1).map_or("", String::as_str);
    match (cmd, sub) {
        ("account", "list") => {
            record_call("op", "account_list");
            if let Some(err) = script.get("fail_accounts") {
                write_err(err);
                return ExitCode::from(1);
            }
            let out = script.get("accounts").map_or("[]", String::as_str);
            write_out(out);
            ExitCode::SUCCESS
        }
        ("item", "list") => {
            record_call("op", "item_list");
            if let Some(err) = script.get("fail_list") {
                write_err(err);
                return ExitCode::from(1);
            }
            let out = script.get("items").map_or("[]", String::as_str);
            write_out(out);
            ExitCode::SUCCESS
        }
        ("read", _) => {
            record_call("op", "read");
            if let Some(err) = script.get("fail_password") {
                write_err(err);
                return ExitCode::from(1);
            }
            let out = script.get("password").map_or("", String::as_str);
            write_out(out);
            ExitCode::SUCCESS
        }
        ("item", "get") => {
            record_call("op", "item_get_otp");
            if let Some(err) = script.get("fail_otp") {
                write_err(err);
                return ExitCode::from(1);
            }
            let out = script.get("otp").map_or("", String::as_str);
            write_out(out);
            ExitCode::SUCCESS
        }
        _ => {
            write_err("unknown op command\n");
            ExitCode::from(2)
        }
    }
}

fn run_bw_fixture() -> ExitCode {
    let script = read_script("bw");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map_or("", String::as_str);
    let sub = args.get(1).map_or("", String::as_str);
    match cmd {
        "status" => {
            record_call("bw", "status");
            if let Some(err) = script.get("fail_status") {
                write_err(err);
                return ExitCode::from(1);
            }
            let status = script.get("status").map_or("locked", String::as_str);
            write_out(&format!("{{\"status\":\"{status}\"}}"));
            ExitCode::SUCCESS
        }
        "unlock" => {
            record_call("bw", "unlock");
            let expected = script
                .get("master_password")
                .map_or("correct-master", String::as_str);
            let got = std::env::var("BW_PASSWORD").unwrap_or_default();
            if got != expected {
                write_err("Invalid master password.\n");
                return ExitCode::from(1);
            }
            let session = script
                .get("session")
                .map_or("fixture-session-key", String::as_str);
            write_out(session);
            ExitCode::SUCCESS
        }
        "sync" => {
            record_call("bw", "sync");
            if let Some(err) = script.get("fail_sync") {
                write_err(err);
                return ExitCode::from(1);
            }
            write_out("Syncing complete.\n");
            ExitCode::SUCCESS
        }
        "list" if sub == "items" => {
            record_call("bw", "list_items");
            if !check_bw_session(&script) {
                write_err("Vault is locked.\n");
                return ExitCode::from(1);
            }
            if let Some(err) = script.get("fail_list") {
                write_err(err);
                return ExitCode::from(1);
            }
            let out = script.get("items").map_or("[]", String::as_str);
            write_out(out);
            ExitCode::SUCCESS
        }
        "get" if sub == "password" => {
            record_call("bw", "get_password");
            if !check_bw_session(&script) {
                write_err("Vault is locked.\n");
                return ExitCode::from(1);
            }
            if let Some(err) = script.get("fail_password") {
                write_err(err);
                return ExitCode::from(1);
            }
            let out = script.get("password").map_or("", String::as_str);
            write_out(out);
            ExitCode::SUCCESS
        }
        "get" if sub == "totp" => {
            record_call("bw", "get_totp");
            if !check_bw_session(&script) {
                write_err("Vault is locked.\n");
                return ExitCode::from(1);
            }
            if let Some(err) = script.get("fail_otp") {
                write_err(err);
                return ExitCode::from(1);
            }
            let out = script.get("otp").map_or("", String::as_str);
            write_out(out);
            ExitCode::SUCCESS
        }
        "lock" => {
            record_call("bw", "lock");
            write_out("Your vault is locked.\n");
            ExitCode::SUCCESS
        }
        _ => {
            write_err("unknown bw command\n");
            ExitCode::from(2)
        }
    }
}

fn check_bw_session(script: &HashMap<String, String>) -> bool {
    let expected = script
        .get("session")
        .map_or("fixture-session-key", String::as_str);
    std::env::var("BW_SESSION").ok().as_deref() == Some(expected)
}

fn run_interleave(out_bytes: usize, err_bytes: usize) -> ExitCode {
    let out_chunk = [b'o'; 16_384];
    let err_chunk = [b'e'; 4096];
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    let mut rem_out = out_bytes;
    let mut rem_err = err_bytes;
    while rem_out > 0 || rem_err > 0 {
        if rem_out > 0 {
            let n = rem_out.min(out_chunk.len());
            if stdout.write_all(&out_chunk[..n]).is_err() {
                return ExitCode::from(1);
            }
            rem_out -= n;
        }
        if rem_err > 0 {
            let n = rem_err.min(err_chunk.len());
            if stderr.write_all(&err_chunk[..n]).is_err() {
                return ExitCode::from(1);
            }
            rem_err -= n;
        }
    }
    let _ = stdout.flush();
    let _ = stderr.flush();
    ExitCode::SUCCESS
}

fn park_forever() -> ExitCode {
    loop {
        thread::park();
    }
}

fn run_tree(pid_file: &str) -> ExitCode {
    let Ok(exe) = std::env::current_exe() else {
        return ExitCode::from(2);
    };
    let Ok(child) = Command::new(exe)
        .arg("park")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return ExitCode::from(2);
    };
    let content = format!("{}\n{}\n", std::process::id(), child.id());
    let tmp = format!("{pid_file}.tmp");
    if Path::new(&tmp).parent().is_some() && fs::write(&tmp, content).is_ok() {
        let _ = fs::rename(&tmp, pid_file);
    }
    park_forever()
}

#[cfg(unix)]
fn run_escaped_parent(sock: &str, pid_file: &str) -> ExitCode {
    use std::os::unix::process::CommandExt;

    let Ok(exe) = std::env::current_exe() else {
        return ExitCode::from(2);
    };
    let _ = std::io::stdout().write_all(b"before-escape\n");
    let _ = std::io::stdout().flush();

    let mut cmd = Command::new(exe);
    cmd.args(["escaped_child", sock])
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::null());
    cmd.process_group(0);
    let Ok(child) = cmd.spawn() else {
        return ExitCode::from(2);
    };
    let tmp = format!("{pid_file}.tmp");
    if fs::write(&tmp, format!("{}\n", child.id())).is_ok() {
        let _ = fs::rename(&tmp, pid_file);
    }
    ExitCode::SUCCESS
}

#[cfg(unix)]
fn run_escaped_child(sock: &str) -> ExitCode {
    use std::io::Read;
    use std::os::unix::net::UnixStream;

    if let Ok(mut stream) = UnixStream::connect(sock) {
        let mut buf = [0u8; 16];
        // Exits as soon as the test drops its accepted stream (or the test process ends).
        while matches!(stream.read(&mut buf), Ok(n) if n > 0) {}
    }
    ExitCode::SUCCESS
}
