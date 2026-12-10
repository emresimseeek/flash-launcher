//! The dangling-shortcut push event: arming,
//! every trigger, coalescing, the "no event when unchanged" rule and the delivery rules.

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use crate::core::Core;
use crate::dangling::DanglingShortcuts;
use crate::notice::{NOTICE_CAP, Notice};
use crate::plugins::files::{FileChange, FileChangeKind, IndexState};
use crate::test_support::events::Got;
use crate::test_support::events::{danglings, hold_search_thread, release};
use crate::test_support::records::app;
use crate::test_support::records::{apps, pair};
use crate::test_support::start::core_at;
use crate::test_support::start::temp_dir;
use crate::test_support::wait::barrier;

const NONE: [DanglingShortcuts; 0] = [];

type Step<'a> = (&'a dyn Fn(&Core), DanglingShortcuts);

fn next_dangling(rx: &Receiver<Got>) -> (DanglingShortcuts, Vec<Got>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut before = Vec::new();
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Got::Dangling(p)) => return (p, before),
            Ok(g) => before.push(g),
            Err(e) => panic!("no dangling event: {e}; saw {before:?}"),
        }
    }
}

#[test]
fn silent_until_the_first_sync_then_always_once() {
    let dir = temp_dir("dangling-arm");
    let (core, rx, _gate) = core_at(&dir);
    core.alias_add("apps:com.missing", "mm").unwrap();
    core.hotkey_set("apps:com.missing", "cmd+shift+KeyM")
        .unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), NONE, "not armed yet");
    assert_eq!(core.dangling_shortcuts().unwrap(), pair(1, 1));
    // A failed sync does not arm.
    let bad = vec![app("", "Nameless")];
    assert_eq!(
        core.apps_sync(&bad).map_err(|e| e.kind()),
        Err(crate::error::ErrorKind::InvalidArgument)
    );
    assert_eq!(danglings(&barrier(&core, &rx)), NONE);
    core.apps_sync(&[]).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(1, 1)]);
    // Unchanged after the next sync: nothing.
    core.apps_sync(&[]).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), NONE);
}

#[test]
fn the_first_sync_sends_zeros_too() {
    let dir = temp_dir("dangling-zeros");
    let (core, rx, _gate) = core_at(&dir);
    core.apps_sync(&apps()).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
}

#[test]
fn apps_changed_recounts_and_unrelated_changes_send_nothing() {
    let dir = temp_dir("dangling-apps");
    let (core, rx, _gate) = core_at(&dir);
    core.alias_add("apps:com.apple.Safari", "sf").unwrap();
    core.apps_sync(&apps()).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
    core.apps_changed(&[], &["com.apple.Safari"]).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(1, 0)]);
    core.apps_changed(&[app("com.apple.Safari", "Safari")], &[])
        .unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
    core.apps_changed(&[app("com.figma.Desktop", "Figma")], &[])
        .unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), NONE);
}

#[test]
fn every_commands_api_call_recounts_after_its_settings_event() {
    let dir = temp_dir("dangling-api");
    let (core, rx, _gate) = core_at(&dir);
    core.apps_sync(&apps()).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
    let steps: [Step<'_>; 5] = [
        (
            &|c| c.hotkey_set("apps:com.missing", "cmd+shift+KeyM").unwrap(),
            pair(0, 1),
        ),
        (
            &|c| c.alias_add("apps:com.missing", "mm").unwrap(),
            pair(1, 1),
        ),
        (&|c| c.alias_remove("mm").unwrap(), pair(0, 1)),
        (
            &|c| c.hotkey_remove("apps:com.missing").unwrap(),
            pair(0, 0),
        ),
        (
            &|c| {
                c.setting_set("commands.aliases", r#"{ "apps:com.gone" = ["gn"] }"#)
                    .unwrap();
            },
            pair(1, 0),
        ),
    ];
    for (step, want) in steps {
        step(&core);
        let (got, before) = next_dangling(&rx);
        assert_eq!(got, want);
        assert!(
            before
                .iter()
                .any(|g| matches!(g, Got::Settings("commands"))),
            "SETTINGS_CHANGED(commands) comes first: {before:?}"
        );
        assert_eq!(core.dangling_shortcuts().unwrap(), want, "pull = push");
    }
}

#[test]
fn a_hand_edit_of_commands_recounts_after_its_settings_event() {
    let dir = temp_dir("dangling-hand");
    let (core, rx, _gate) = core_at(&dir);
    core.apps_sync(&apps()).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
    let tmp = dir.join("config.toml.new");
    std::fs::write(
        &tmp,
        "[commands]\nhotkeys = { \"apps:com.missing\" = \"cmd+shift+KeyM\" }\n",
    )
    .unwrap();
    std::fs::rename(&tmp, dir.join("config.toml")).unwrap();
    let (got, before) = next_dangling(&rx);
    assert_eq!(got, pair(0, 1));
    assert!(
        before
            .iter()
            .any(|g| matches!(g, Got::Settings("commands"))),
        "{before:?}"
    );
}

#[test]
fn quicklinks_and_snippets_are_targets() {
    let dir = temp_dir("dangling-content");
    let (core, rx, _gate) = core_at(&dir);
    core.apps_sync(&apps()).unwrap();
    core.alias_add("snippets:1", "s1").unwrap();
    core.alias_add("quicklinks:1", "q1").unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)).last(), Some(&pair(2, 0)));
    // An add never takes an id a shortcut already names, so it cannot heal one: the
    // recount runs and finds the same pair.
    assert_eq!(core.snippet_add("Mail", "@@mail", "x").unwrap(), 2);
    assert_eq!(
        core.quicklink_add("GitHub", "https://github.com/search?q={query}")
            .unwrap(),
        2
    );
    assert_eq!(danglings(&barrier(&core, &rx)), NONE);
    // A removal also removes the item's alias: the count never changes.
    core.alias_add("snippets:2", "s2").unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), NONE);
    core.snippet_remove(2).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), NONE);
    // When the clean-up cannot edit a broken config.toml, the removal's own recount reports it.
    core.alias_add("quicklinks:2", "q2").unwrap();
    let tmp = dir.join("config.toml.new");
    std::fs::write(&tmp, "[commands\n").unwrap();
    std::fs::rename(&tmp, dir.join("config.toml")).unwrap();
    crate::test_support::wait::wait_for(&rx, |g| matches!(g, Got::Error { .. }));
    core.quicklink_remove(2).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(3, 0)]);
    assert_eq!(core.dangling_shortcuts().unwrap(), pair(3, 0));
}

fn file_change(kind: FileChangeKind, path: &str) -> FileChange<'_> {
    FileChange {
        kind,
        is_dir: false,
        path,
        old_path: "",
    }
}

fn wait_ready(core: &Core) {
    crate::test_support::wait::wait_until("scan to finish", || {
        core.index_status().unwrap().state == IndexState::Ready
    });
}

#[test]
fn the_start_up_index_load_recounts_a_files_shortcut_armed_before_it() {
    use crate::plugins::files::{index_dir, load_hold};
    let dir = temp_dir("dangling-load");
    let root = std::fs::canonicalize(&dir).unwrap().join("tree");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.txt"), b"").unwrap();
    std::fs::write(
        dir.join("config.toml"),
        format!("[files]\nroots = [{:?}]\n", root.to_str().unwrap()),
    )
    .unwrap();
    let a = root.join("a.txt");
    {
        let (core, _rx, _gate) = core_at(&dir);
        core.index_scan().unwrap();
        wait_ready(&core);
        core.alias_add(&format!("files:{}", a.to_str().unwrap()), "aa")
            .unwrap();
        core.flush(Duration::from_secs(5)).unwrap();
    }
    // The first sync arms while the index is still unloaded, so it counts the alias as dangling.
    let index = index_dir(&dir);
    load_hold::hold(&index);
    let (core, rx, _gate) = core_at(&dir);
    core.apps_sync(&apps()).unwrap();
    load_hold::release(&index);
    wait_ready(&core);
    let pushed = danglings(&barrier(&core, &rx));
    assert_eq!(core.dangling_shortcuts().unwrap(), pair(0, 0));
    assert_eq!(
        pushed.last(),
        Some(&pair(0, 0)),
        "the badge ends on the pull's pair: {pushed:?}"
    );
}

#[test]
fn file_batches_recount_only_when_a_shortcut_targets_files() {
    let dir = temp_dir("dangling-files");
    let root = std::fs::canonicalize(&dir).unwrap().join("tree");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.txt"), b"").unwrap();
    std::fs::write(
        dir.join("config.toml"),
        format!("[files]\nroots = [{:?}]\n", root.to_str().unwrap()),
    )
    .unwrap();
    let (core, rx, _gate) = core_at(&dir);
    core.apps_sync(&apps()).unwrap();
    core.index_scan().unwrap();
    wait_ready(&core);
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
    let b = root.join("b.txt");
    let b = b.to_str().unwrap();
    // No shortcut on a files: key: batches and scans never recount (the flag check). An unchanged
    // pair sends no event either way, so only the recount counter can see the check.
    let before = core.test_dangling_recounts();
    std::fs::write(b, b"").unwrap();
    core.files_changed(&[file_change(FileChangeKind::Created, b)], 0)
        .unwrap();
    core.index_scan().unwrap();
    wait_ready(&core);
    assert_eq!(danglings(&barrier(&core, &rx)), NONE);
    assert_eq!(core.test_dangling_recounts(), before, "no recount ran");
    let a = root.join("a.txt");
    let a = a.to_str().unwrap();
    core.alias_add(&format!("files:{a}"), "aa").unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), NONE, "unchanged");
    std::fs::remove_file(a).unwrap();
    core.files_changed(&[file_change(FileChangeKind::Removed, a)], 0)
        .unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(1, 0)]);
    std::fs::write(a, b"").unwrap();
    core.files_changed(&[file_change(FileChangeKind::Created, a)], 0)
        .unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
    // A finished scan is a trigger too.
    std::fs::remove_file(a).unwrap();
    core.index_scan().unwrap();
    wait_ready(&core);
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(1, 0)]);
}

#[test]
fn a_change_and_its_undo_before_the_thread_wakes_send_nothing() {
    let dir = temp_dir("dangling-undo");
    let (core, rx, gate) = core_at(&dir);
    core.apps_sync(&apps()).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
    hold_search_thread(&core, &gate);
    core.alias_add("apps:com.missing", "mm").unwrap();
    core.alias_remove("mm").unwrap();
    release(&gate);
    assert_eq!(danglings(&barrier(&core, &rx)), NONE);
    // Coalescing: two changes while held deliver only the newest pair.
    hold_search_thread(&core, &gate);
    core.alias_add("apps:com.missing", "mm").unwrap();
    core.hotkey_set("apps:com.missing", "cmd+shift+KeyM")
        .unwrap();
    release(&gate);
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(1, 1)]);
}

#[test]
fn the_pair_outlives_a_full_notice_queue_and_fires_after_it() {
    let dir = temp_dir("dangling-flood");
    let (core, rx, gate) = core_at(&dir);
    core.apps_sync(&apps()).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
    hold_search_thread(&core, &gate);
    core.alias_add("apps:com.missing", "mm").unwrap();
    for _ in 0..NOTICE_CAP + 10 {
        core.test_post(Notice::SettingsChanged("core"));
    }
    release(&gate);
    let events = barrier(&core, &rx);
    assert_eq!(danglings(&events), vec![pair(1, 0)]);
    let at = events
        .iter()
        .position(|g| matches!(g, Got::Dangling(_)))
        .unwrap();
    assert!(
        events[at..].iter().all(|g| !matches!(g, Got::Settings(_))),
        "the pair fires after every queued notice: {events:?}"
    );
    assert_eq!(core.dangling_shortcuts().unwrap(), pair(1, 0));
}

#[test]
fn the_pair_survives_a_caught_search_thread_panic() {
    let dir = temp_dir("dangling-panic");
    let (core, rx, gate) = core_at(&dir);
    core.apps_sync(&apps()).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
    *gate.panic_on.lock().unwrap() = Some("calculator");
    hold_search_thread(&core, &gate);
    core.test_post(Notice::SettingsChanged("calculator"));
    core.alias_add("apps:com.missing", "mm").unwrap();
    release(&gate);
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(1, 0)]);
}

#[test]
fn nothing_is_stored_or_fired_after_shutdown() {
    let dir = temp_dir("dangling-closed");
    let (core, rx, _gate, sink) = crate::test_support::start::core_at_with_sink(&dir);
    core.apps_sync(&apps()).unwrap();
    let _ = barrier(&core, &rx);
    core.shutdown();
    assert_eq!(
        core.alias_add("apps:com.missing", "mm")
            .map_err(|e| e.kind()),
        Err(crate::error::ErrorKind::Cancelled)
    );
    // An apps sync after shutdown is still accepted (it only swaps RAM), but stores nothing.
    let _ = core.apps_sync(&apps());
    // Only this test's clone and Core.events remain: the search thread is joined.
    assert_eq!(std::sync::Arc::strong_count(&sink), 2);
    assert!(rx.try_iter().all(|g| !matches!(g, Got::Dangling(_))));
}
