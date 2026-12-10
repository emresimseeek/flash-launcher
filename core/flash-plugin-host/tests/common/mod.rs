//! The real-process harness: OS spawns, the real clock, the scaled limits, a plugin folder per
//! test. Node comes only from the absolute `FLASH_NODE`; a missing or old Node fails the test.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "the helpers fail the test loudly when the OS or the host does not do what it should"
)]
#![expect(dead_code, reason = "each test binary uses part of the shared helpers")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flash_plugin_host::fake::{FixedFolders, RealClock, Recorder, ScriptedNode};
use flash_plugin_host::manifest_io::{FsManifests, read_manifest};
use flash_plugin_host::spawn::OsSpawn;
use flash_plugin_host::{
    Deps, FolderVerdict, HostConfig, Installed, ProcessHost, ThreadHost, UtcNow,
};
use flash_plugin_protocol::Limits;
use flash_testkit::Scratch;

/// The absolute Node.js the gate resolved; panics when it is missing, relative or older than 24.12.
pub fn node() -> PathBuf {
    let node = std::env::var_os("FLASH_NODE")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .expect("FLASH_NODE must name Node.js 24.12 or newer (the justfile resolves it)");
    assert!(
        node.is_absolute(),
        "FLASH_NODE must be absolute, never a name to search for"
    );
    let out = std::process::Command::new(&node)
        .arg("--version")
        .output()
        .unwrap();
    let version = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let found = flash_plugin_host::discovery::parse_version(&version).unwrap();
    assert!(
        (found.0, found.1) >= flash_plugin_host::discovery::MIN_NODE,
        "FLASH_NODE is {version}, older than 24.12"
    );
    node
}

pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

pub struct Real {
    pub host: ThreadHost,
    pub events: Arc<Recorder>,
    pub scratch: Scratch,
    pub limits: Limits,
}

pub fn real(name: &str, limits: Limits, node: PathBuf) -> Real {
    let scratch = Scratch::new("plugin-host-real", name);
    let events = Arc::new(Recorder::default());
    let host = ThreadHost::new(
        HostConfig {
            data_root: scratch.path().to_owned(),
            flash_version: "test".to_owned(),
            limits: limits.clone(),
            box_helper: None,
            secrets_enabled: false,
            views_enabled: false,
            menu_bar_enabled: false,
            commands_enabled: false,
            rich_ui_enabled: false,
        },
        Deps {
            spawn: Arc::new(OsSpawn),
            clock: Arc::new(RealClock::new(UtcNow {
                year: 2026,
                month: 11,
                day: 29,
                millis: 0,
            })),
            folders: Arc::new(FixedFolders::new(FolderVerdict::Matches)),
            manifests: Arc::new(FsManifests),
            node: Arc::new(ScriptedNode::at(node)),
        },
        Arc::clone(&events) as _,
    );
    Real {
        host,
        events,
        scratch,
        limits,
    }
}

impl Real {
    pub fn install(&self, folders: &[PathBuf]) -> Vec<String> {
        let installed: Vec<Installed> = folders
            .iter()
            .map(|folder| {
                let manifest = read_manifest(folder).unwrap();
                let settings = Arc::new(manifest.default_settings());
                Installed {
                    id: manifest.id.clone(),
                    folder: folder.clone(),
                    pin: "blake3:test".to_owned(),
                    manifest: Arc::new(manifest),
                    enabled: true,
                    kind: flash_plugin_host::InstalledKind::Local,
                    settings,
                    is_dev: false,
                    menu_bar_on: false,
                }
            })
            .collect();
        let ids = installed.iter().map(|i| i.id.clone()).collect();
        self.host.set_installed(installed);
        ids
    }

    pub fn data_dir(&self, id: &str) -> PathBuf {
        self.scratch
            .path()
            .join("plugins")
            .join("data")
            .join(id.replace('/', "_"))
    }

    pub fn crashes(&self) -> u64 {
        self.host
            .counts()
            .crashes
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Stops the host inside the production quit cap.
    pub fn stop(&self) -> Duration {
        let started = Instant::now();
        self.host.begin_stop();
        self.host.finish_stop(Duration::from_secs(2));
        started.elapsed()
    }
}

/// Polls up to `within` for a fact without an event of its own.
pub fn eventually(what: &str, within: Duration, mut fact: impl FnMut() -> bool) {
    let end = Instant::now() + within;
    while !fact() {
        assert!(Instant::now() < end, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The pids a plugin wrote into its data folder, once the file appears.
pub fn pids(dir: &Path) -> Vec<u32> {
    let file = dir.join("pids");
    eventually("the pid file", Duration::from_secs(10), || {
        std::fs::read_to_string(&file).is_ok_and(|t| t.lines().count() >= 1)
    });
    std::fs::read_to_string(&file)
        .unwrap()
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect()
}

/// The processes a plugin reported, watched from the moment their pids are read: on Windows each
/// is opened while alive, so a later wait never reaches a process that reused the pid.
pub struct Watch {
    #[cfg(unix)]
    pids: Vec<u32>,
    #[cfg(windows)]
    processes: Vec<Option<flash_plugin_host::os::test_support::ProcessWatch>>,
}

/// Reads the pid file and starts watching every pid in it.
pub fn watch(dir: &Path) -> Watch {
    let pids = pids(dir);
    #[cfg(unix)]
    {
        Watch { pids }
    }
    #[cfg(windows)]
    {
        Watch {
            processes: pids
                .iter()
                .map(|pid| flash_plugin_host::os::test_support::ProcessWatch::open(*pid))
                .collect(),
        }
    }
}

impl Watch {
    /// How many processes it watches.
    pub fn len(&self) -> usize {
        #[cfg(unix)]
        {
            self.pids.len()
        }
        #[cfg(windows)]
        {
            self.processes.len()
        }
    }

    /// True once every process is gone: ESRCH on unix (a zombie still counts as there), a wait
    /// on the handle on Windows.
    pub fn all_gone(&self, within: Duration) -> bool {
        #[cfg(unix)]
        {
            self.pids.iter().all(|pid| {
                flash_plugin_host::os::test_support::pid_gone(i32::try_from(*pid).unwrap(), within)
            })
        }
        #[cfg(windows)]
        {
            self.processes
                .iter()
                .all(|p| p.as_ref().is_none_or(|p| p.wait(within)))
        }
    }
}

/// Copies the exec fixture into a fresh plugin folder with its mode file and plugin.json.
pub fn exec_plugin(scratch: &Path, name: &str, mode: &str) -> PathBuf {
    let folder = scratch.join("folders").join(name);
    std::fs::create_dir_all(folder.join("bin")).unwrap();
    let exe = if cfg!(windows) { "p.exe" } else { "p" };
    std::fs::copy(
        env!("CARGO_BIN_EXE_flash-plugin-fixture"),
        folder.join("bin").join(exe),
    )
    .unwrap();
    std::fs::write(folder.join("bin").join("mode"), mode).unwrap();
    std::fs::write(
        folder.join("plugin.json"),
        format!(
            r#"{{"id":"fixture/{name}","name":"{name}","version":"1","api":"1.0","exec":{{"macos":"bin/p","windows":"bin/p.exe"}}}}"#
        ),
    )
    .unwrap();
    folder
}

/// Starts the exec fixture in `mode` inside the box helper's job, with its working folder in
/// `scratch`, where the fixture writes its pid file.
#[cfg(windows)]
pub fn start_in_box_job(
    scratch: &Path,
    mode: &str,
) -> (std::process::Child, flash_plugin_host::os::KillTarget) {
    use std::process::{Command, Stdio};

    use flash_plugin_host::box_confinement;
    use flash_plugin_host::os;
    use flash_plugin_protocol::limits::BOX_MEMORY_MIB;
    let folder = exec_plugin(scratch, mode, mode);
    let mut command = Command::new(folder.join("bin").join("p.exe"));
    command
        .current_dir(scratch)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    os::prepare(&mut command);
    let child = command.spawn().unwrap();
    let target = os::contain_box(&child, box_confinement(BOX_MEMORY_MIB)).unwrap();
    (child, target)
}
