//! End-to-end Core tests for Pack-16A power tools:
//! Folder Drill-Down, Large & Old File Hunter, Local Git Repos, SSH Launcher, and Dev Tester.

use std::fs::{self, OpenOptions};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime};

use crate::abi::{Pick, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::ErrorKind;
use crate::plugins::calculator::{HourCycle, Locale};
use crate::plugins::files::{FileChange, FileChangeKind};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::events::channel_sink;
use crate::test_support::records::app;
use crate::test_support::start::{T0, config, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn pack16_core(name: &str, roots: &[&Path], home: &Path, now_ms: i64) -> (Core, Receiver<Event>) {
    let dir = temp_dir_in("flash-core-pack16a", name);
    fs::create_dir_all(&dir).unwrap();
    let root_list: Vec<String> = roots
        .iter()
        .map(|r| format!("{:?}", r.to_str().unwrap()))
        .collect();
    fs::write(
        dir.join("config.toml"),
        format!("[files]\nroots = [{}]\n", root_list.join(", ")),
    )
    .unwrap();
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().unwrap().send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(now_ms))),
        home_dir: Some(home.to_path_buf()),
        pack16_a: true,
        terminals: true,
        integrations: true,
        ..CoreConfig::default()
    })
    .unwrap();
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    scope: Scope,
    text: &str,
) -> (u64, u64, Vec<Row>) {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        if let Event::Results(raw) = ev {
            let block = read_block(&raw);
            if block.query_no == q {
                return (block.query_no, block.block_no, block.rows);
            }
        }
    }
    panic!("timed out waiting for block of {scope:?} query {text:?}");
}

fn write_sized(path: &Path, bytes: usize, mtime_secs: u64) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .unwrap();
    f.set_len(u64::try_from(bytes).unwrap()).unwrap();
    let st = SystemTime::UNIX_EPOCH + Duration::from_secs(mtime_secs);
    f.set_modified(st).unwrap();
}

#[test]
fn folder_browse_navigates_hierarchy_sorts_dirs_first_and_chains_from_files() {
    let home = std::fs::canonicalize(temp_dir_in("flash-core-pack16a", "browse-home")).unwrap();
    let desktop = home.join("Desktop");
    let projects = desktop.join("projects");
    fs::create_dir_all(projects.join("alpha")).unwrap();
    fs::create_dir_all(projects.join("beta")).unwrap();
    fs::write(projects.join("notes.txt"), "hello").unwrap();
    fs::write(desktop.join("zebra.md"), "top").unwrap();
    fs::write(home.join("readme.md"), "home").unwrap();

    let (core, rx) = pack16_core("folder-browse", &[&home], &home, T0);
    core.index_scan().unwrap();
    core.flush(Duration::from_secs(30)).unwrap();

    // Empty query inside FolderBrowse lists home children: Desktop (dir) before readme.md (file).
    let (_, _, root_rows) = search_rows(&core, &rx, Scope::FolderBrowse, "");
    let titles: Vec<&str> = root_rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["Desktop", "readme.md"]);
    assert_eq!(root_rows[0].kind, RecordKind::Dir as u16);

    // Drilling via trailing slash path shows `..` followed by dirs A-Z then files A-Z.
    let sep = std::path::MAIN_SEPARATOR;
    let proj_prefix = format!("{}{sep}", projects.display());
    let (q, b, proj_rows) = search_rows(&core, &rx, Scope::FolderBrowse, &proj_prefix);
    let proj_titles: Vec<&str> = proj_rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(proj_titles, ["..", "alpha", "beta", "notes.txt"]);

    // Enter on subdirectory updates query via SetQuery; Enter on `..` steps back up.
    assert_eq!(
        core.activate(q, b, 1, Pick::Primary).unwrap(),
        Action::SetQuery(format!("{}{sep}", projects.join("alpha").display()))
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::SetQuery(format!("{}{sep}", desktop.display()))
    );

    // `~/` expansion + filter matches after the last slash.
    let (_, _, tilde_rows) = search_rows(&core, &rx, Scope::FolderBrowse, "~/Desktop/ze");
    assert_eq!(tilde_rows[0].title, "zebra.md");

    // In regular Files scope, Pick::Action3 on a Dir row triggers Browse Inside (`SearchList`).
    let (fq, fb, files_rows) = search_rows(&core, &rx, Scope::Files, "projects");
    let proj_idx = files_rows
        .iter()
        .position(|r| r.title == "projects" && r.kind == RecordKind::Dir as u16)
        .unwrap();
    let act3 = core
        .activate(fq, fb, u32::try_from(proj_idx).unwrap(), Pick::Action3)
        .unwrap();
    assert_eq!(
        act3,
        Action::SearchList(format!("folder_browse\n{}{sep}", projects.display()))
    );
}

#[test]
fn large_files_sorts_by_size_and_supports_old_and_threshold_filters() {
    let home = std::fs::canonicalize(temp_dir_in("flash-core-pack16a", "large-home")).unwrap();
    let docs = home.join("Docs");
    let now_secs = u64::try_from(T0 / 1_000).unwrap();
    write_sized(&docs.join("empty.txt"), 0, now_secs - 86_400);
    write_sized(&docs.join("tiny.txt"), 1024, now_secs - 86_400);
    write_sized(
        &docs.join("archive.zip"),
        12_000_000,
        now_secs - 86_400 * 120,
    );
    write_sized(
        &docs.join("dataset.bin"),
        120_000_000,
        now_secs - 86_400 * 5,
    );

    let (core, rx) = pack16_core("large-files", &[&home], &home, T0);
    core.index_scan().unwrap();
    core.flush(Duration::from_secs(30)).unwrap();

    let (_, _, rows) = search_rows(&core, &rx, Scope::LargeFiles, "");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["dataset.bin", "archive.zip", "tiny.txt"]);
    assert_eq!(rows[0].accessory, "120 MB");

    let (_, _, gt_zero) = search_rows(&core, &rx, Scope::LargeFiles, ">0");
    assert_eq!(
        gt_zero.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["dataset.bin", "archive.zip", "tiny.txt"]
    );

    let (_, _, over_100) = search_rows(&core, &rx, Scope::LargeFiles, ">100mb");
    assert_eq!(
        over_100
            .iter()
            .map(|r| r.title.as_str())
            .collect::<Vec<_>>(),
        ["dataset.bin"]
    );

    // `old` requires >= 10 MB and orders oldest mtime first.
    let (_, _, old_rows) = search_rows(&core, &rx, Scope::LargeFiles, "old");
    assert_eq!(
        old_rows
            .iter()
            .map(|r| r.title.as_str())
            .collect::<Vec<_>>(),
        ["archive.zip", "dataset.bin"]
    );
    assert!(
        old_rows[0].subtitle.contains("120 days ago"),
        "{:?}",
        old_rows[0]
    );
}

#[test]
fn git_repos_discovers_repos_reads_branches_and_handles_all_picks() {
    let home = std::fs::canonicalize(temp_dir_in("flash-core-pack16a", "git-home")).unwrap();
    let repo_a = home.join("code/alpha");
    let repo_b = home.join("code/detached");
    fs::create_dir_all(repo_a.join(".git")).unwrap();
    fs::write(repo_a.join(".git/HEAD"), "ref: refs/heads/feat/auth\n").unwrap();
    fs::create_dir_all(repo_b.join(".git")).unwrap();
    fs::write(
        repo_b.join(".git/HEAD"),
        "deadbeef1234567890abcdef1234567890abcdef\n",
    )
    .unwrap();

    let (core, rx) = pack16_core("git-repos", &[&home], &home, T0);
    core.apps_sync(&[app("dev.zed.Zed", "Zed")]).unwrap();
    core.index_scan().unwrap();
    core.flush(Duration::from_secs(30)).unwrap();

    let (q, b, rows) = search_rows(&core, &rx, Scope::GitRepos, "");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "alpha");
    assert_eq!(rows[0].kind, RecordKind::GitRepo as u16);
    assert_eq!(rows[0].accessory, "feat/auth");
    assert_eq!(rows[1].title, "detached");
    assert_eq!(rows[1].accessory, "deadbee");

    assert_eq!(
        core.activate(q, b, 0, Pick::Action3).unwrap(),
        Action::RevealFile(repo_a.to_string_lossy().into_owned())
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Action4).unwrap(),
        Action::CopyText("feat/auth".to_owned())
    );
    let primary = core.activate(q, b, 0, Pick::Primary).unwrap();
    #[cfg(target_os = "macos")]
    assert!(matches!(primary, Action::OpenInApp(_)), "{primary:?}");
    #[cfg(not(target_os = "macos"))]
    assert!(
        matches!(primary, Action::OpenTerminal(_) | Action::OpenFile(_)),
        "{primary:?}"
    );

    // Pick::Alternate opens terminal at folder without any dangling `&&` command payload.
    let alt = core.activate(q, b, 0, Pick::Alternate).unwrap();
    match &alt {
        Action::OpenTerminal(payload) => {
            assert!(!payload.contains("&&"), "{payload}");
        }
        Action::OpenFile(_) => {}
        other => panic!("unexpected alternate action: {other:?}"),
    }

    // Cache hits while in scope, then scope_left evicts so branch/disk edits appear on next open.
    fs::write(repo_a.join(".git/HEAD"), "ref: refs/heads/release\n").unwrap();
    let (_, _, cached_rows) = search_rows(&core, &rx, Scope::GitRepos, "");
    assert_eq!(cached_rows[0].accessory, "feat/auth");
    core.scope_left(Scope::GitRepos).unwrap();
    let (_, _, refreshed_rows) = search_rows(&core, &rx, Scope::GitRepos, "");
    assert_eq!(refreshed_rows[0].accessory, "release");

    // Removing `.git` clears GIT_REPO on the parent directory (and rescans sync both ways).
    fs::remove_dir_all(repo_b.join(".git")).unwrap();
    let dot_git_b = repo_b.join(".git");
    core.files_changed(
        &[FileChange {
            kind: FileChangeKind::Removed,
            is_dir: true,
            path: dot_git_b.to_str().unwrap(),
            old_path: "",
        }],
        1,
    )
    .unwrap();
    core.flush(Duration::from_secs(30)).unwrap();
    core.scope_left(Scope::GitRepos).unwrap();
    let (_, _, after_remove) = search_rows(&core, &rx, Scope::GitRepos, "");
    assert_eq!(after_remove.len(), 1);
    assert_eq!(after_remove[0].title, "alpha");

    // Rescanning repo_a after `.git` is gone also clears GIT_REPO.
    fs::remove_dir_all(repo_a.join(".git")).unwrap();
    core.files_changed(
        &[FileChange {
            kind: FileChangeKind::RescanDir,
            is_dir: true,
            path: repo_a.to_str().unwrap(),
            old_path: "",
        }],
        2,
    )
    .unwrap();
    core.flush(Duration::from_secs(30)).unwrap();
    core.scope_left(Scope::GitRepos).unwrap();
    let (_, _, after_rescan) = search_rows(&core, &rx, Scope::GitRepos, "");
    assert!(after_rescan.is_empty(), "{after_rescan:?}");
}

#[test]
fn ssh_hosts_parses_config_with_includes_and_guards_injection() {
    let home = std::fs::canonicalize(temp_dir_in("flash-core-pack16a", "ssh-home")).unwrap();
    let ssh_dir = home.join(".ssh");
    let conf_d = ssh_dir.join("conf.d");
    fs::create_dir_all(&conf_d).unwrap();
    fs::write(
        conf_d.join("work.conf"),
        "Host jumpbox\n  HostName 10.0.1.5\n  User alice\n\nHost prod-api\n  HostName api.internal\n  User deploy\n  Port 2222\n  ProxyJump jumpbox\n",
    )
    .unwrap();
    fs::write(
        ssh_dir.join("config"),
        "Include conf.d/*.conf\n\nHost * *.internal\n  ServerAliveInterval 60\n\nHost bad;rm\n  HostName 127.0.0.1\n\nHost devbox\n  HostName 192.168.1.40\n  User bob\n",
    )
    .unwrap();

    let (core, rx) = pack16_core("ssh-hosts", &[&home], &home, T0);
    core.set_integration_home(&home.to_string_lossy()).unwrap();

    let (q, b, rows) = search_rows(&core, &rx, Scope::SshHosts, "");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["devbox", "jumpbox", "prod-api"]);
    assert_eq!(rows[2].kind, RecordKind::SshHost as u16);
    assert_eq!(rows[2].subtitle, "deploy@api.internal:2222");
    assert_eq!(rows[2].accessory, "jumpbox");

    assert_eq!(
        core.activate(q, b, 0, Pick::Alternate).unwrap(),
        Action::CopyText("ssh -- devbox".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 2, Pick::Action3).unwrap(),
        Action::CopyText("api.internal".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Action4).unwrap(),
        Action::RevealFile(ssh_dir.join("config").to_string_lossy().into_owned())
    );

    // Cache hits while in scope, and Core::scope_left evicts so config edits appear on reopen.
    fs::write(
        ssh_dir.join("config"),
        "Host edge-gw\n  HostName 10.9.0.1\n",
    )
    .unwrap();
    let (_, _, cached_ssh) = search_rows(&core, &rx, Scope::SshHosts, "");
    assert_eq!(cached_ssh.len(), 3);
    core.scope_left(Scope::SshHosts).unwrap();
    let (_, _, refreshed_ssh) = search_rows(&core, &rx, Scope::SshHosts, "");
    assert_eq!(refreshed_ssh.len(), 1);
    assert_eq!(refreshed_ssh[0].title, "edge-gw");
}

#[test]
fn dev_tester_runs_cron_and_linear_regex_offline() {
    let home = temp_dir_in("flash-core-pack16a", "tester-home");
    // 2026-12-07 08:50:00 UTC (Monday)
    let fixed_ms = 1_796_633_400_000_i64;
    let (core, rx) = pack16_core("dev-tester", &[], &home, fixed_ms);
    core.set_locale(&Locale {
        time_zone: Some("UTC".to_owned()),
        hour_cycle: HourCycle::TwentyFour,
        currency: None,
    })
    .unwrap();

    let (cq, cb, cron_rows) = search_rows(&core, &rx, Scope::DevTester, "*/15 9-17 * * 1-5");
    assert_eq!(cron_rows.len(), 6);
    assert_eq!(cron_rows[0].kind, RecordKind::DevTester as u16);
    assert!(
        cron_rows[0].title.starts_with("Every 15 minutes"),
        "{:?}",
        cron_rows[0]
    );
    assert_eq!(cron_rows[1].accessory, "#1");
    assert_eq!(
        core.activate(cq, cb, 0, Pick::Alternate).unwrap(),
        Action::CopyText("*/15 9-17 * * 1-5".to_owned())
    );

    let (_, _, feb30) = search_rows(&core, &rx, Scope::DevTester, "0 0 30 2 *");
    assert_eq!(feb30[1].title, "No upcoming run in the next 4 years");

    let (rq, rb, re_rows) = search_rows(
        &core,
        &rx,
        Scope::DevTester,
        r"/([a-z]+)-(\d+)/gi item-42 foo-99",
    );
    assert_eq!(re_rows[0].title, "2 matches found");
    assert_eq!(re_rows[1].title, "item-42");
    assert!(re_rows[1].subtitle.contains("$1=item") && re_rows[1].subtitle.contains("$2=42"));
    assert_eq!(
        core.activate(rq, rb, 1, Pick::Primary).unwrap(),
        Action::CopyText("item-42".to_owned())
    );
    let json = core.activate(rq, rb, 0, Pick::Alternate).unwrap();
    assert!(
        matches!(json, Action::CopyText(ref s) if s.contains("\"match\":\"item-42\"")),
        "{json:?}"
    );

    let (_, _, bad_re) = search_rows(&core, &rx, Scope::DevTester, "/abc([0-9/ hello");
    assert!(
        bad_re[0].title.starts_with("Regex error at col "),
        "{:?}",
        bad_re[0]
    );
}

#[test]
fn pack16_a_scopes_refuse_when_feature_flag_is_off() {
    let dir = temp_dir_in("flash-core-pack16a", "flag-off");
    let (sink, _rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let core = Core::new(config(&dir, Some(sink), &clock)).unwrap();
    for scope in [
        Scope::FolderBrowse,
        Scope::LargeFiles,
        Scope::GitRepos,
        Scope::SshHosts,
        Scope::DevTester,
    ] {
        let err = core
            .search(&SearchRequest {
                text: "",
                scope,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidArgument, "{scope:?}");
    }
}
