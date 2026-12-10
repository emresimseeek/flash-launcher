//! A write to a dead plugin's stdin fails instead of killing Flash. Rust ignores SIGPIPE in every
//! binary it starts, so on macOS this binary puts it back to the default first, as in an app that
//! links the core; that changes the whole process, hence a test binary of its own with one test.
//! Linux has no guard and keeps the ignored disposition (no app links the core there); Windows
//! raises no SIGPIPE. Both expect the broken-pipe error alone.

use std::io::Write;
use std::time::Duration;

use flash_plugin_host::{Spawn, SpawnSpec};

#[test]
fn a_write_to_a_dead_plugin_fails_and_the_writer_lives() {
    #[cfg(target_os = "macos")]
    flash_plugin_host::os::test_support::reset_sigpipe_default();
    let scratch = flash_testkit::Scratch::new("plugin-host-sigpipe", "dead");
    let folder = scratch.path().join("bin");
    std::fs::create_dir_all(&folder).unwrap();
    let exe = folder.join(if cfg!(windows) { "p.exe" } else { "p" });
    std::fs::copy(env!("CARGO_BIN_EXE_flash-plugin-fixture"), &exe).unwrap();
    std::fs::write(folder.join("mode"), "exit").unwrap();
    let spawned = flash_plugin_host::spawn::OsSpawn
        .spawn(&SpawnSpec {
            program: exe,
            args: Vec::new(),
            cwd: scratch.path().to_owned(),
        })
        .unwrap();
    let (mut stdin, mut reap) = (spawned.stdin, spawned.reap);
    reap.wait().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    let mut failed = None;
    for _ in 0..64 {
        if let Err(e) = stdin.write_all(&[b'\n'; 4096]).and_then(|()| stdin.flush()) {
            failed = Some(e);
            break;
        }
    }
    let error = failed.expect("a write to a dead child's pipe must fail");
    assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
}
