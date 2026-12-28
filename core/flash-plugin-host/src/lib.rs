//! The plugin process host: local plugins run as child processes that speak protocol v1 over
//! stdio, and no plugin can slow typing, block a caller, hang Flash or outlive it.
//!
//! - [`ThreadHost`] implements [`ProcessHost`], the seam flash-core sees: three std threads per
//!   running plugin, one lazy supervisor for every deadline, a prep thread per spawn.
//! - [`spawn::OsSpawn`] starts real processes contained for a tree kill; [`discovery`] finds Node;
//!   [`runner`] holds the embedded TypeScript runner; [`manifest_io`] reads plugin.json.
//! - `os` holds every OS call and is the only module allowed `unsafe`.
//!
//! The host never reads the core's settings or hashes a folder itself: flash-core injects the
//! folder check, and the clock's UTC date.
#![deny(unsafe_code)]

mod api;
pub mod box_code;
pub mod capability;
pub mod clock;
pub mod compile_queue;
pub mod discovery;
#[cfg(feature = "test-hooks")]
pub mod fake;
mod host;
pub mod manifest_io;
pub mod once;
#[expect(
    unsafe_code,
    reason = "the SIGPIPE guard, the group kill, the Job Object calls and volatile memory wipe"
)]
pub mod os;
pub mod pin;
mod plog;
pub mod program;
pub mod runner;
pub mod script_run;
pub mod secret;
mod secrets_gate;
pub mod spawn;
pub mod submit;

pub use api::{
    ActionEnd, BoxConfinement, FolderCheck, FolderVerdict, HostClock, HostConfig, HostEvents,
    HostState, Installed, InstalledKind, InstalledScripts, Kill, ManifestRead, NodeDiscovery,
    NodeFound, PluginInput, PluginRows, PluginStatus, PluginToast, ProbeRun, ProcessHost, Reap,
    RichQuery, ScriptNotStarted, ScriptOutcome, Spawn, SpawnSpec, Spawned, UtcNow,
};
pub use box_code::{
    BoxSandboxLevel, CodeDigest, CompiledKey, SANDBOX_REPORT_PREFIX, box_cache_dir,
    box_confinement, box_run_spec, build_preamble, compile_confinement, parse_sandbox_level,
    parse_sandbox_level_from_stderr, read_verified_cwasm, write_compiled_cache,
};
pub use capability::{CapabilityServer, NoopCapabilityServer};
pub use clock::{SystemClock, civil_from_days, utc_now_from_system_time};
pub use compile_queue::CompileQueue;
pub use discovery::{
    ChainDiscovery, ChainGitDiscovery, GIT_MIN_VERSION, GitDiscovery, GitFound,
    MACOS_GIT_FALLBACKS, MACOS_GIT_SHIM, MIN_NODE, parse_git_version,
};
pub use host::{Counts, Deps, ThreadHost};
pub use once::{CompileRun, OnceProbe, OnceRun, run_compile_once, run_once};
pub use plog::MIN_MASK_SECRET_BYTES;
pub use program::{
    Capture, ChunkSink, DRAIN_DEADLINE, RUN_FAST_PHASE, RUN_POLL_FAST, RUN_POLL_SLOW, RunOutcome,
    RunResult, RunSpec, RunStop, SHUTDOWN_RUN_WAIT, run,
};
pub use secret::{SecretBytes, SecretString};
