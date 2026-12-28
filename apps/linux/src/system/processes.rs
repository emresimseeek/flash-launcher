//! Running process enumeration (`/proc`), listening TCP port lookup, and verified signaling.
//! Matches `ProcessTable.swift` and `ProcessEnder.swift` with zero `unsafe`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use flash_core::plugins::processes::{
    MAX_PID, MAX_PROCESS_PORTS, MAX_PROCESSES, MIN_PID, ProcessRecord,
};

/// `ProcessEnder.endWaitTimeout` = 2 s, `endPollInterval` = 100 ms.
const END_WAIT_TIMEOUT: Duration = Duration::from_secs(2);
const END_POLL_INTERVAL: Duration = Duration::from_millis(100);
/// Linux user-space HZ for `/proc/<pid>/stat` starttime conversion (standard on x86_64/aarch64).
const US_PER_TICK: u64 = 10_000;

/// Parsed `"<pid>.<start_us>"` process identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub start_us: u64,
}

impl ProcessIdentity {
    pub fn parse(raw: &str) -> Option<Self> {
        let (pid_s, start_s) = raw.split_once('.')?;
        let pid = pid_s.parse::<u32>().ok()?;
        if !(MIN_PID..=MAX_PID).contains(&pid) {
            return None;
        }
        let start_us = start_s.parse::<u64>().ok()?;
        Some(Self { pid, start_us })
    }
}

/// Outcome of ending a process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndOutcome {
    Ok,
    Gone,
    Refused(String),
    Failed(String),
}

/// Reads all processes owned by the current user with their listening TCP ports.
pub fn read_processes_snapshot() -> Vec<ProcessRecord> {
    let Some(my_uid) = read_uid(Path::new("/proc/self/status")) else {
        return Vec::new();
    };
    let my_pid = std::process::id();
    let btime_s = read_btime(Path::new("/proc/stat")).unwrap_or(0);
    let tcp_listeners = read_listening_tcp_inodes();

    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for entry in entries.flatten() {
        if out.len() >= MAX_PROCESSES {
            break;
        }
        let fname = entry.file_name();
        let Some(pid) = fname.to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        if !(MIN_PID..=MAX_PID).contains(&pid) || pid == my_pid {
            continue;
        }
        let p = entry.path();
        let status = match fs::read_to_string(p.join("status")) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let (Some(uid), rss_bytes) = parse_status_uid_and_rss(&status) else {
            continue;
        };
        if uid != my_uid {
            continue;
        }
        let stat = match fs::read_to_string(p.join("stat")) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let Some((comm, start_ticks)) = parse_stat_comm_and_starttime(&stat) else {
            continue;
        };
        let start_us = btime_s
            .saturating_mul(1_000_000)
            .saturating_add(start_ticks.saturating_mul(US_PER_TICK));
        let name = read_display_name(&p, &comm);
        if name.is_empty() {
            continue;
        }
        let ports = read_process_ports(&p, &tcp_listeners);
        out.push(ProcessRecord {
            pid,
            start_us,
            footprint_bytes: rss_bytes,
            name,
            icon_key: String::new(),
            ports,
        });
    }
    out
}

/// Signal delivery with strict UID, self-PID, init-PID, and start-time re-check right before kill.
pub struct ProcessSignals;

impl ProcessSignals {
    pub fn current_start_us(pid: u32) -> Option<u64> {
        let btime_s = read_btime(Path::new("/proc/stat")).unwrap_or(0);
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let (_, start_ticks) = parse_stat_comm_and_starttime(&stat)?;
        Some(
            btime_s
                .saturating_mul(1_000_000)
                .saturating_add(start_ticks.saturating_mul(US_PER_TICK)),
        )
    }

    pub fn is_owned_by_current_user(pid: u32) -> bool {
        if !(MIN_PID..=MAX_PID).contains(&pid) || pid == std::process::id() {
            return false;
        }
        let Some(my_uid) = read_uid(Path::new("/proc/self/status")) else {
            return false;
        };
        read_uid(Path::new(&format!("/proc/{pid}/status"))) == Some(my_uid)
    }

    pub fn end(identity: &str, name: &str, force: bool) -> EndOutcome {
        let Some(id) = ProcessIdentity::parse(identity) else {
            return EndOutcome::Refused(format!("Could not end {name}."));
        };
        if id.pid == std::process::id() || id.pid < MIN_PID {
            return EndOutcome::Refused(format!("Refused to end {name}."));
        }
        if !Self::is_owned_by_current_user(id.pid) {
            return EndOutcome::Refused(format!("You can't end {name}."));
        }
        // Re-check start time immediately before signaling to prevent PID reuse accidents.
        match Self::current_start_us(id.pid) {
            Some(actual) if actual == id.start_us => {}
            _ => return EndOutcome::Gone,
        }

        let sig = if force { "-KILL" } else { "-TERM" };
        let status = Command::new("kill")
            .args([sig, &id.pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        match status {
            Ok(s) if s.success() => {
                let deadline = Instant::now() + END_WAIT_TIMEOUT;
                while Instant::now() < deadline {
                    if Self::current_start_us(id.pid) != Some(id.start_us) {
                        break;
                    }
                    std::thread::sleep(END_POLL_INTERVAL);
                }
                EndOutcome::Ok
            }
            Ok(_) => {
                if Self::current_start_us(id.pid) != Some(id.start_us) {
                    EndOutcome::Gone
                } else {
                    EndOutcome::Failed(format!("Could not end {name}."))
                }
            }
            Err(e) => EndOutcome::Failed(format!("Could not end {name}: {e}")),
        }
    }
}

fn read_uid(path: &Path) -> Option<u32> {
    let text = fs::read_to_string(path).ok()?;
    parse_status_uid_and_rss(&text).0
}

pub fn parse_status_uid_and_rss(text: &str) -> (Option<u32>, u64) {
    let mut uid = None;
    let mut rss_bytes = 0u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            uid = rest.split_whitespace().next().and_then(|s| s.parse().ok());
        } else if let Some(rest) = line.strip_prefix("VmRSS:")
            && let Some(kib) = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u64>().ok())
        {
            rss_bytes = kib.saturating_mul(1024);
        }
    }
    (uid, rss_bytes)
}

fn read_btime(path: &Path) -> Option<u64> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("btime ") {
            return rest.trim().parse::<u64>().ok();
        }
    }
    None
}

/// Parses `comm` and `starttime` (field 22 overall, index 19 after `) `) from `/proc/<pid>/stat`.
pub fn parse_stat_comm_and_starttime(stat: &str) -> Option<(String, u64)> {
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    if close <= open {
        return None;
    }
    let comm = stat[open + 1..close].to_owned();
    let after = stat.get(close + 1..)?.trim_start();
    // Fields after ')': 3=state(0), 4=ppid(1), ..., 22=starttime(19).
    let start_ticks = after.split_whitespace().nth(19)?.parse::<u64>().ok()?;
    Some((comm, start_ticks))
}

fn read_display_name(proc_dir: &Path, comm: &str) -> String {
    if let Ok(raw) = fs::read(proc_dir.join("cmdline"))
        && let Some(first) = raw.split(|&b| b == 0).next()
        && !first.is_empty()
    {
        let argv0 = String::from_utf8_lossy(first);
        let base = Path::new(argv0.as_ref())
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(comm);
        let trimmed = base.trim();
        if !trimmed.is_empty() && trimmed.len() <= 128 {
            return trimmed.to_owned();
        }
    }
    comm.trim().to_owned()
}

fn read_listening_tcp_inodes() -> HashMap<u64, u16> {
    let mut map = HashMap::new();
    for path in ["/proc/net/tcp", "/proc/net/tcp6"] {
        if let Ok(text) = fs::read_to_string(path) {
            parse_proc_net_tcp(&text, &mut map);
        }
    }
    map
}

/// Parses `/proc/net/tcp{,6}` adding `(inode -> port)` for sockets in state `0A` (`TCP_LISTEN`).
pub fn parse_proc_net_tcp(text: &str, out: &mut HashMap<u64, u16>) {
    for line in text.lines().skip(1) {
        let mut cols = line.split_whitespace();
        let _sl = cols.next();
        let Some(local_addr) = cols.next() else {
            continue;
        };
        let _rem_addr = cols.next();
        let Some(state) = cols.next() else {
            continue;
        };
        if state != "0A" {
            continue;
        }
        // Columns after state(3): tx:rx(4), tr:tm(5), retrnsmt(6), uid(7), timeout(8), inode(9).
        let Some(inode) = cols.nth(5).and_then(|s| s.parse::<u64>().ok()) else {
            continue;
        };
        if inode == 0 {
            continue;
        }
        let Some((_, port_hex)) = local_addr.rsplit_once(':') else {
            continue;
        };
        if let Ok(port) = u16::from_str_radix(port_hex, 16)
            && port > 0
        {
            out.insert(inode, port);
        }
    }
}

fn read_process_ports(proc_dir: &Path, tcp_listeners: &HashMap<u64, u16>) -> Vec<u16> {
    if tcp_listeners.is_empty() {
        return Vec::new();
    }
    let Ok(fds) = fs::read_dir(proc_dir.join("fd")) else {
        return Vec::new();
    };
    let mut ports = HashSet::new();
    for entry in fds.flatten() {
        let Ok(target) = fs::read_link(entry.path()) else {
            continue;
        };
        let s = target.to_string_lossy();
        if let Some(inner) = s.strip_prefix("socket:[").and_then(|r| r.strip_suffix(']'))
            && let Ok(inode) = inner.parse::<u64>()
            && let Some(&port) = tcp_listeners.get(&inode)
        {
            ports.insert(port);
        }
    }
    let mut sorted: Vec<u16> = ports.into_iter().collect();
    sorted.sort_unstable();
    sorted.truncate(MAX_PROCESS_PORTS);
    sorted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_identity_and_rejects_pid_zero_one_and_overflow() {
        assert_eq!(
            ProcessIdentity::parse("42.123456"),
            Some(ProcessIdentity {
                pid: 42,
                start_us: 123456
            })
        );
        assert!(ProcessIdentity::parse("0.1").is_none());
        assert!(ProcessIdentity::parse("1.1").is_none());
        assert!(ProcessIdentity::parse("3000000000.1").is_none());
        assert!(ProcessIdentity::parse("42").is_none());
    }

    #[test]
    fn parses_stat_with_spaces_and_parens_and_tcp_listeners() {
        let stat = "1234 (my app (v2)) S 1 1234 1234 0 -1 4194304 100 0 0 0 10 20 0 0 20 0 1 0 987654 1024 50 18446744073709551615";
        assert_eq!(
            parse_stat_comm_and_starttime(stat),
            Some(("my app (v2)".to_owned(), 987654))
        );

        let tcp = concat!(
            "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n",
            "   0: 0100007F:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 55512 1\n",
            "   1: 0100007F:1435 0100007F:9999 01 00000000:00000000 00:00000000 00:00000000  1000        0 55513 1\n",
        );
        let mut map = HashMap::new();
        parse_proc_net_tcp(tcp, &mut map);
        assert_eq!(map.get(&55512), Some(&3000));
        assert!(!map.contains_key(&55513));
    }

    #[test]
    fn signals_refuse_self_and_pid_one() {
        let me = std::process::id();
        assert!(!ProcessSignals::is_owned_by_current_user(1));
        assert!(!ProcessSignals::is_owned_by_current_user(me));
        assert!(matches!(
            ProcessSignals::end(&format!("{me}.1"), "flash-linux", false),
            EndOutcome::Refused(_)
        ));
        assert!(matches!(
            ProcessSignals::end("1.1", "init", true),
            EndOutcome::Refused(_)
        ));
    }
}
