//! Pure-Rust `~/.ssh/config` parser with bounded reads, bounded `Include` recursion, and strict
//! symlink/cycle and alias-character guards. Private key files are never opened or read.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// Maximum bytes read from a single SSH config file (256 KiB).
pub const MAX_SSH_CONFIG_BYTES: usize = 256 * 1024;
/// Maximum nested `Include` depth below `~/.ssh/config`.
pub const MAX_INCLUDE_DEPTH: usize = 3;
/// Maximum host entries parsed from SSH configuration files.
pub const MAX_SSH_HOSTS: usize = 1024;
/// Maximum total configuration files opened per parse (root + `Include`s).
pub const MAX_INCLUDE_FILES: usize = 64;
/// Maximum cumulative bytes read across root and all `Include`d files (1 MiB).
pub const MAX_TOTAL_CONFIG_BYTES: usize = 1024 * 1024;

/// A concrete `Host` alias parsed from SSH configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshHostEntry {
    /// Primary alias matched by `ssh <alias>`.
    pub alias: String,
    /// Resolved `HostName` directive (or empty if omitted).
    pub hostname: String,
    /// Resolved `User` directive (or empty if omitted).
    pub user: String,
    /// Resolved `Port` directive (or empty if omitted).
    pub port: String,
    /// Resolved `ProxyJump` directive (or empty if omitted).
    pub proxy_jump: String,
}

impl SshHostEntry {
    /// Target summary formatted as `user@hostname:port` (omitting missing user or default port).
    #[must_use]
    pub fn subtitle(&self) -> String {
        let host = if self.hostname.is_empty() {
            self.alias.as_str()
        } else {
            self.hostname.as_str()
        };
        let mut out = String::new();
        if !self.user.is_empty() {
            out.push_str(&self.user);
            out.push('@');
        }
        out.push_str(host);
        if !self.port.is_empty() {
            out.push(':');
            out.push_str(&self.port);
        }
        out
    }

    /// Best copyable hostname (falls back to `alias` when `HostName` was omitted).
    #[must_use]
    pub fn copy_hostname(&self) -> &str {
        if self.hostname.is_empty() {
            &self.alias
        } else {
            &self.hostname
        }
    }

    /// Accessory tag (`ProxyJump` value when present, else `"SSH"`).
    #[must_use]
    pub fn accessory(&self) -> &str {
        if self.proxy_jump.is_empty() {
            "SSH"
        } else {
            &self.proxy_jump
        }
    }
}

/// Validates an SSH alias against `/^[A-Za-z0-9._-]+$/` (and refuses leading `-` option flags).
#[must_use]
pub fn is_valid_ssh_alias(alias: &str) -> bool {
    !alias.is_empty()
        && !alias.starts_with('-')
        && alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[derive(Default, Clone)]
struct PartialHost {
    hostname: String,
    user: String,
    port: String,
    proxy_jump: String,
}

impl PartialHost {
    fn apply_directive(&mut self, key: &str, val: &str) {
        if val.is_empty() {
            return;
        }
        if key.eq_ignore_ascii_case("hostname") && self.hostname.is_empty() {
            val.clone_into(&mut self.hostname);
        } else if key.eq_ignore_ascii_case("user") && self.user.is_empty() {
            val.clone_into(&mut self.user);
        } else if key.eq_ignore_ascii_case("port") && self.port.is_empty() {
            val.clone_into(&mut self.port);
        } else if key.eq_ignore_ascii_case("proxyjump") && self.proxy_jump.is_empty() {
            val.clone_into(&mut self.proxy_jump);
        }
    }
}

/// Reads and parses `<home>/.ssh/config` safely with dataless protection and include guards.
#[must_use]
pub fn load_ssh_hosts(home: Option<&Path>) -> (Option<PathBuf>, Vec<SshHostEntry>) {
    let Some(home) = home else {
        return (None, Vec::new());
    };
    let ssh_dir = home.join(".ssh");
    let config_path = ssh_dir.join("config");
    let hosts = flash_index::qos::with_materialization_off(|| {
        let mut visited = HashSet::new();
        let mut budget = ParseBudget::default();
        let mut raw_hosts: Vec<(String, PartialHost)> = Vec::new();
        let mut wildcards: Vec<(Vec<String>, PartialHost)> = Vec::new();
        let mut global = PartialHost::default();
        parse_file(
            &config_path,
            &ssh_dir,
            home,
            0,
            &mut visited,
            &mut budget,
            &mut raw_hosts,
            &mut wildcards,
            &mut global,
        );
        finalize_hosts(raw_hosts, &wildcards, &global)
    });
    (Some(config_path), hosts)
}

#[derive(Default)]
struct ParseBudget {
    files: usize,
    total_bytes: usize,
}

enum ActiveBlock {
    Global,
    Hosts {
        aliases: Vec<String>,
        patterns: Option<Vec<String>>,
        partial: PartialHost,
    },
    Wildcard(Vec<String>, PartialHost),
    Ignore,
}

fn flush_block(
    block: ActiveBlock,
    hosts: &mut Vec<(String, PartialHost)>,
    wildcards: &mut Vec<(Vec<String>, PartialHost)>,
) {
    match block {
        ActiveBlock::Hosts {
            aliases,
            patterns,
            partial,
        } => {
            for alias in aliases {
                if hosts.len() >= MAX_SSH_HOSTS {
                    break;
                }
                hosts.push((alias, partial.clone()));
            }
            if let Some(pats) = patterns {
                wildcards.push((pats, partial));
            }
        }
        ActiveBlock::Wildcard(patterns, partial) => {
            wildcards.push((patterns, partial));
        }
        ActiveBlock::Global | ActiveBlock::Ignore => {}
    }
}

fn classify_host_block(value: &str) -> ActiveBlock {
    let tokens = split_ssh_tokens(value);
    let concrete: Vec<String> = tokens
        .iter()
        .filter(|t| !t.starts_with('!') && !t.contains('*') && !t.contains('?'))
        .filter(|t| is_valid_ssh_alias(t))
        .cloned()
        .collect();
    let has_wildcard = tokens.iter().any(|t| t.contains('*') || t.contains('?'));
    if !concrete.is_empty() {
        ActiveBlock::Hosts {
            aliases: concrete,
            patterns: has_wildcard.then_some(tokens),
            partial: PartialHost::default(),
        }
    } else if has_wildcard {
        ActiveBlock::Wildcard(tokens, PartialHost::default())
    } else {
        ActiveBlock::Ignore
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive SSH config parser passes include-cycle visited set, budget, and accumulated host tables"
)]
fn parse_file(
    path: &Path,
    ssh_dir: &Path,
    home: &Path,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    budget: &mut ParseBudget,
    hosts: &mut Vec<(String, PartialHost)>,
    wildcards: &mut Vec<(Vec<String>, PartialHost)>,
    global: &mut PartialHost,
) {
    if depth > MAX_INCLUDE_DEPTH
        || hosts.len() >= MAX_SSH_HOSTS
        || budget.files >= MAX_INCLUDE_FILES
        || budget.total_bytes >= MAX_TOTAL_CONFIG_BYTES
    {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if !(meta.is_file() || meta.file_type().is_symlink() && depth == 0) {
        // Refuse included symlinks to avoid cycles / arbitrary escapes; allow top-level `~/.ssh/config`.
        return;
    }
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return;
    };
    if !std::fs::metadata(&canonical).is_ok_and(|m| m.is_file()) {
        return;
    }
    if !visited.insert(canonical.clone()) {
        return;
    }
    budget.files += 1;
    let remaining = MAX_TOTAL_CONFIG_BYTES.saturating_sub(budget.total_bytes);
    let Some((text, read_bytes)) = read_bounded_config(&canonical, remaining) else {
        return;
    };
    budget.total_bytes += read_bytes;

    let mut current = ActiveBlock::Global;
    for raw_line in text.lines() {
        let line = strip_comment(raw_line).trim();
        let Some((key, value)) = (!line.is_empty()).then(|| split_directive(line)).flatten() else {
            continue;
        };
        if key.eq_ignore_ascii_case("include") {
            if !matches!(current, ActiveBlock::Ignore) && depth < MAX_INCLUDE_DEPTH {
                for pattern in split_ssh_tokens(value) {
                    for inc_path in expand_include(&pattern, ssh_dir, home) {
                        parse_file(
                            &inc_path,
                            ssh_dir,
                            home,
                            depth + 1,
                            visited,
                            budget,
                            hosts,
                            wildcards,
                            global,
                        );
                    }
                }
            }
            continue;
        }
        if key.eq_ignore_ascii_case("host") {
            let old = std::mem::replace(&mut current, classify_host_block(value));
            flush_block(old, hosts, wildcards);
            continue;
        }
        if key.eq_ignore_ascii_case("match") {
            let old = std::mem::replace(&mut current, ActiveBlock::Ignore);
            flush_block(old, hosts, wildcards);
            continue;
        }
        let first_val = split_ssh_tokens(value)
            .into_iter()
            .next()
            .unwrap_or_default();
        match &mut current {
            ActiveBlock::Global => global.apply_directive(key, &first_val),
            ActiveBlock::Hosts { partial, .. } | ActiveBlock::Wildcard(_, partial) => {
                partial.apply_directive(key, &first_val);
            }
            ActiveBlock::Ignore => {}
        }
    }
    flush_block(current, hosts, wildcards);
}

fn finalize_hosts(
    raw_hosts: Vec<(String, PartialHost)>,
    wildcards: &[(Vec<String>, PartialHost)],
    global: &PartialHost,
) -> Vec<SshHostEntry> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut merged: Vec<(String, PartialHost)> = Vec::new();
    for (alias, partial) in raw_hosts {
        if let Some(&idx) = seen.get(&alias) {
            fill_missing(&mut merged[idx].1, &partial);
        } else {
            seen.insert(alias.clone(), merged.len());
            merged.push((alias, partial));
        }
    }
    merged
        .into_iter()
        .map(|(alias, mut partial)| {
            for (patterns, wp) in wildcards {
                if wildcard_matches_list(&alias, patterns) {
                    fill_missing(&mut partial, wp);
                }
            }
            fill_missing(&mut partial, global);
            SshHostEntry {
                alias,
                hostname: partial.hostname,
                user: partial.user,
                port: partial.port,
                proxy_jump: partial.proxy_jump,
            }
        })
        .collect()
}

fn fill_missing(target: &mut PartialHost, defaults: &PartialHost) {
    if target.hostname.is_empty() {
        target.hostname.clone_from(&defaults.hostname);
    }
    if target.user.is_empty() {
        target.user.clone_from(&defaults.user);
    }
    if target.port.is_empty() {
        target.port.clone_from(&defaults.port);
    }
    if target.proxy_jump.is_empty() {
        target.proxy_jump.clone_from(&defaults.proxy_jump);
    }
}

fn wildcard_matches_list(alias: &str, patterns: &[String]) -> bool {
    let mut matched = false;
    for pat in patterns {
        if let Some(neg) = pat.strip_prefix('!') {
            if glob_match(neg, alias) {
                return false;
            }
        } else if glob_match(pat, alias) {
            matched = true;
        }
    }
    matched
}

fn glob_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star, mut match_ti) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            match_ti = ti;
        } else if let Some(s) = star {
            pi = s + 1;
            match_ti += 1;
            ti = match_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn read_bounded_config(path: &Path, remaining_bytes: usize) -> Option<(String, usize)> {
    let file = File::open(path).ok()?;
    let cap = MAX_SSH_CONFIG_BYTES.min(remaining_bytes);
    let limit = u64::try_from(cap).unwrap_or(u64::MAX);
    let mut buf = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() > cap {
        return None;
    }
    let len = buf.len();
    let text = String::from_utf8(buf).ok()?;
    Some((text, len))
}

fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn split_directive(line: &str) -> Option<(&str, &str)> {
    let key_end = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let key = &line[..key_end];
    let mut rest = line[key_end..].trim_start();
    if let Some(after_eq) = rest.strip_prefix('=') {
        rest = after_eq.trim_start();
    }
    Some((key, rest))
}

fn split_ssh_tokens(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in input.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn expand_include(pattern: &str, ssh_dir: &Path, home: &Path) -> Vec<PathBuf> {
    let expanded = if let Some(rest) = pattern.strip_prefix("~/") {
        home.join(rest)
    } else if pattern == "~" {
        return Vec::new();
    } else if Path::new(pattern).is_absolute() {
        PathBuf::from(pattern)
    } else {
        ssh_dir.join(pattern)
    };
    let pat_str = expanded.to_string_lossy();
    if !pat_str.contains('*') && !pat_str.contains('?') {
        return vec![expanded];
    }
    let Some(parent) = expanded.parent() else {
        return Vec::new();
    };
    let Some(file_pat) = expanded.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut matched: Vec<PathBuf> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name_str = name.to_str()?;
            glob_match(file_pat, name_str).then(|| entry.path())
        })
        .collect();
    matched.sort();
    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hosts_wildcards_includes_and_guards_injection() {
        let dir = flash_testkit::Scratch::new("ssh-parser", "parse");
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(ssh.join("conf.d")).unwrap();
        std::fs::write(
            ssh.join("config"),
            "Include conf.d/*.conf\n\nHost prod-web\n  HostName 10.0.1.5\n  User deploy\n  Port 2222\n  ProxyJump bastion\n\nHost bad;rm -rf\n  HostName 1.2.3.4\n\nHost *.internal\n  User ops\n\nHost *\n  Port 22\n",
        )
        .unwrap();
        std::fs::write(
            ssh.join("conf.d/work.conf"),
            "Host api.internal\n  HostName 192.168.1.9\n",
        )
        .unwrap();

        let (cfg, hosts) = load_ssh_hosts(Some(dir.path()));
        assert_eq!(cfg.unwrap(), ssh.join("config"));
        assert_eq!(hosts.len(), 2, "{hosts:?}");
        assert_eq!(hosts[0].alias, "api.internal");
        assert_eq!(hosts[0].subtitle(), "ops@192.168.1.9:22");
        assert_eq!(hosts[1].alias, "prod-web");
        assert_eq!(hosts[1].subtitle(), "deploy@10.0.1.5:2222");
        assert_eq!(hosts[1].accessory(), "bastion");
        assert!(!hosts.iter().any(|h| h.alias.contains(';')));
    }

    #[test]
    fn duplicate_concrete_hosts_mixed_wildcards_and_include_in_match() {
        let dir = flash_testkit::Scratch::new("ssh-parser", "precedence");
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(ssh.join("conf.d")).unwrap();
        std::fs::write(
            ssh.join("conf.d/ignored.conf"),
            "Host secret-from-match\n  HostName 10.9.9.9\n",
        )
        .unwrap();
        std::fs::write(
            ssh.join("config"),
            "\
Host prod
  HostName 10.0.0.1

Host prod
  User deploy

Host bastion *.prod
  User ops
  ProxyJump jump

Host api.prod
  HostName 10.0.2.2

Match host foo
  Include conf.d/ignored.conf

Host *
  User root
",
        )
        .unwrap();

        let (_, hosts) = load_ssh_hosts(Some(dir.path()));
        let by_alias: HashMap<&str, &SshHostEntry> =
            hosts.iter().map(|h| (h.alias.as_str(), h)).collect();
        assert!(!by_alias.contains_key("secret-from-match"));
        assert_eq!(by_alias["prod"].hostname, "10.0.0.1");
        assert_eq!(by_alias["prod"].user, "deploy");
        assert_eq!(by_alias["bastion"].user, "ops");
        assert_eq!(by_alias["api.prod"].user, "ops");
        assert_eq!(by_alias["api.prod"].proxy_jump, "jump");
    }

    #[test]
    fn enforces_include_file_and_total_byte_caps_and_non_regular_guard() {
        let dir = flash_testkit::Scratch::new("ssh-parser", "caps");
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(ssh.join("many")).unwrap();
        for i in 0..70 {
            std::fs::write(
                ssh.join(format!("many/{i:02}.conf")),
                format!("Host h{i:02}\n  HostName 10.0.0.{i}\n"),
            )
            .unwrap();
        }
        std::fs::write(ssh.join("config"), "Include many/*.conf\n").unwrap();
        let (_, hosts) = load_ssh_hosts(Some(dir.path()));
        // Root config consumes 1 file slot, leaving 63 included files.
        assert_eq!(hosts.len(), MAX_INCLUDE_FILES - 1);

        let dir2 = flash_testkit::Scratch::new("ssh-parser", "byte-cap");
        let ssh2 = dir2.path().join(".ssh");
        std::fs::create_dir_all(ssh2.join("big")).unwrap();
        let pad = "#".repeat(220 * 1024);
        for i in 0..6 {
            std::fs::write(
                ssh2.join(format!("big/{i}.conf")),
                format!("{pad}\nHost big{i}\n  HostName 10.1.0.{i}\n"),
            )
            .unwrap();
        }
        std::fs::write(ssh2.join("config"), "Include big/*.conf\n").unwrap();
        let (_, big_hosts) = load_ssh_hosts(Some(dir2.path()));
        // 4 * ~220 KiB < 1 MiB, 5th + 6th exceed MAX_TOTAL_CONFIG_BYTES.
        assert_eq!(big_hosts.len(), 4, "{big_hosts:?}");

        #[cfg(unix)]
        {
            let dir3 = flash_testkit::Scratch::new("ssh-parser", "symlink-dir");
            let ssh3 = dir3.path().join(".ssh");
            std::fs::create_dir_all(&ssh3).unwrap();
            let target_dir = dir3.path().join("not-a-file");
            std::fs::create_dir_all(&target_dir).unwrap();
            std::os::unix::fs::symlink(&target_dir, ssh3.join("config")).unwrap();
            let (_, symlink_hosts) = load_ssh_hosts(Some(dir3.path()));
            assert_eq!(symlink_hosts, []);
        }
    }
}
