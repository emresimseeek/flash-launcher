//! What the core hands the plugin host: its clock, the Node.js the user named, and the
//! production host itself.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use arc_swap::ArcSwapOption;
use flash_plugin_check::read_box_manifest;
use flash_plugin_host::capability::CapabilityServer;
use flash_plugin_host::discovery::ChainDiscovery;
use flash_plugin_host::manifest_io::{FsManifests, ManifestProblem, read_manifest};
use flash_plugin_host::spawn::OsSpawn;
use flash_plugin_host::{
    Deps, FolderCheck, HostClock, HostConfig, HostEvents, NodeDiscovery, NodeFound, ProbeRun,
    ProcessHost, SystemClock, ThreadHost, UtcNow,
};
use flash_plugin_protocol::Limits;
use flash_plugin_protocol::manifest::Manifest;

use super::hash::{FolderHasher, HashRefusal};
use crate::clock::{CoreClock, MS_PER_DAY, civil_date};

/// Reads a folder's plugin.json; may block on a slow volume, so it never runs on the key path.
pub trait ManifestSource: Send + Sync {
    /// The checked manifest, or why it is refused.
    fn read(&self, folder: &Path) -> Result<Manifest, ManifestProblem>;

    /// The checked box manifest (and `plugin.wasm` presence/magic), or why it is refused.
    fn read_box(&self, folder: &Path) -> Result<Manifest, ManifestProblem> {
        read_box_manifest(folder)
    }
}

/// The plugin.json files on disk.
#[derive(Debug, Default)]
pub struct DiskManifests;

impl ManifestSource for DiskManifests {
    fn read(&self, folder: &Path) -> Result<Manifest, ManifestProblem> {
        read_manifest(folder)
    }

    fn read_box(&self, folder: &Path) -> Result<Manifest, ManifestProblem> {
        read_box_manifest(folder)
    }
}

/// The hash install pins; blocks on the folder's I/O.
pub trait FolderPin: Send + Sync {
    /// Hashes the whole folder.
    fn pin(&self, folder: &Path) -> Result<String, HashRefusal>;
}

impl FolderPin for FolderHasher {
    fn pin(&self, folder: &Path) -> Result<String, HashRefusal> {
        FolderHasher::pin(self, folder)
    }
}

/// What a host is built from once the core exists.
pub struct HostWiring {
    /// The host's folders, version and limits.
    pub config: HostConfig,
    /// The core's side of the host's events.
    pub events: Arc<dyn HostEvents>,
    /// `[plugins] node` as it is now.
    pub node: Arc<ArcSwapOption<PathBuf>>,
    /// The core's clock, for the plugin log's date.
    pub clock: Arc<CoreClock>,
    /// Capability server for protocol 1.1 capability requests.
    pub capabilities: Arc<dyn CapabilityServer>,
}

/// Builds the host; tests put a fake in its place.
pub type HostFactory = Box<dyn FnOnce(HostWiring) -> Arc<dyn ProcessHost> + Send>;

/// The production host over real processes, the folder hash and the disk.
pub fn thread_host(hasher: Arc<FolderHasher>) -> HostFactory {
    Box::new(move |wiring: HostWiring| {
        let deps = Deps {
            spawn: Arc::new(OsSpawn),
            clock: Arc::new(CoreHostClock {
                system: SystemClock::new(),
                clock: wiring.clock,
            }),
            folders: hasher as Arc<dyn FolderCheck>,
            manifests: Arc::new(FsManifests),
            node: Arc::new(ConfiguredNode { node: wiring.node }),
        };
        let host = ThreadHost::new(wiring.config, deps, wiring.events);
        host.set_capabilities(wiring.capabilities);
        Arc::new(host) as Arc<dyn ProcessHost>
    })
}

/// The limits a production core runs plugins under.
#[must_use]
pub fn production_limits() -> Limits {
    Limits::default()
}

/// Monotonic time from the host's [`SystemClock`], the date from the core's clock (which tests
/// can fix).
struct CoreHostClock {
    system: SystemClock,
    clock: Arc<CoreClock>,
}

impl HostClock for CoreHostClock {
    fn now(&self) -> Duration {
        self.system.now()
    }

    fn utc_now(&self) -> UtcNow {
        let ms = self.clock.now_ms();
        let date = civil_date(ms);
        UtcNow {
            year: date.year,
            month: date.month,
            day: date.day,
            millis: u32::try_from(ms.rem_euclid(MS_PER_DAY)).unwrap_or(0),
        }
    }

    fn real_wait(&self, until: Option<Duration>) -> Option<Duration> {
        self.system.real_wait(until)
    }
}

/// The discovery chain with `[plugins] node` read at each discovery, so a hand edit applies at the
/// next search for Node.
struct ConfiguredNode {
    node: Arc<ArcSwapOption<PathBuf>>,
}

impl NodeDiscovery for ConfiguredNode {
    fn discover(&self, probe: &dyn ProbeRun, limits: &Limits) -> NodeFound {
        let chain = ChainDiscovery {
            setting: self.node.load_full().map(|p| (*p).clone()),
            ..ChainDiscovery::default()
        };
        chain.discover(probe, limits)
    }
}
