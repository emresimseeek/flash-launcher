//! Local Docker Control plugin (`Scope::Docker`, `PluginId::DOCKER`).
//!
//! Queries `docker ps -a --format json` lazily on scope open via [`ProgramRuns`] /
//! `flash-plugin-host` (so tests run deterministically via [`crate::program_runs::ProgramRunner`]
//! without ever requiring a live Docker daemon), caches the snapshot until scope exit or
//! container action, and exposes Start, Stop, Restart, Copy Logs, Copy Container ID, and Open
//! Shell in Terminal (`docker exec -it <id> /bin/sh`).

pub mod parse;
#[cfg(test)]
mod stop_tests;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flash_plugin_host::{Capture, RunOutcome, RunResult, RunSpec, RunStop};
use flash_search::{
    Candidate, DefaultMatcher, FoldedQuery, Hit, Matcher, NO_KEY, Pass, Query, Sink, Tier,
};

use self::parse::{
    ContainerState, DockerContainer, find_docker_binary, is_valid_container_id, parse_ps_json,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::plugins::terminals::TerminalResolver;
use crate::program_runs::ProgramRuns;
use crate::programs::{default_shell_program, last_non_empty_clean_line};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::search::Shared;
use crate::sync::lock;

/// Timeout for `docker ps -a --format json`.
const DOCKER_PS_TIMEOUT: Duration = Duration::from_secs(3);
/// Output cap for `docker ps -a --format json` (2 MiB).
const DOCKER_PS_CAP: usize = 2 * 1024 * 1024;
/// Timeout for `docker start|stop|restart`.
const DOCKER_OP_TIMEOUT: Duration = Duration::from_secs(15);
/// Output cap for container lifecycle commands (64 KiB).
const DOCKER_OP_CAP: usize = 64 * 1024;
/// Timeout for `docker logs --tail 200`.
const DOCKER_LOGS_TIMEOUT: Duration = Duration::from_secs(5);
/// Output cap for `docker logs --tail 200` (256 KiB).
const DOCKER_LOGS_CAP: usize = 256 * 1024;

const CONTAINER_PREFIX: &str = "ctr:";
const REFRESH_ID: &str = "act:refresh";

const REFRESH_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Refresh Containers",
    "Refresh Containers",
)];

const RUNNING_ACTIONS: [RowAction; 6] = [
    RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Shell in Terminal",
        "Open Shell in Terminal",
    ),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Stop Container",
        "Stop Container",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Restart Container", "Restart Container"),
    RowAction::activate_unkeyed(
        Pick::Action4,
        "Copy Logs (Last 200 Lines)",
        "Copy Logs (Last 200 Lines)",
    ),
    RowAction::activate_unkeyed(Pick::Action5, "Copy Container ID", "Copy Container ID"),
    RowAction::activate_unkeyed(Pick::Action6, "Refresh Containers", "Refresh Containers"),
];

const STOPPED_ACTIONS: [RowAction; 5] = [
    RowAction::activate(Pick::Primary, ENTER, "Start Container", "Start Container"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Restart Container",
        "Restart Container",
    ),
    RowAction::activate_unkeyed(
        Pick::Action3,
        "Copy Logs (Last 200 Lines)",
        "Copy Logs (Last 200 Lines)",
    ),
    RowAction::activate_unkeyed(Pick::Action4, "Copy Container ID", "Copy Container ID"),
    RowAction::activate_unkeyed(Pick::Action5, "Refresh Containers", "Refresh Containers"),
];

#[derive(Debug, Clone)]
enum DockerSnapshot {
    Ready(Vec<DockerContainer>),
    Unavailable(String),
}

/// Local Docker Container Control plugin (`Scope::Docker`).
pub struct DockerPlugin {
    enabled: bool,
    runs: Arc<ProgramRuns>,
    terminals: Arc<TerminalResolver>,
    search: Arc<Shared>,
    home_dir: Option<PathBuf>,
    cache: Mutex<Option<DockerSnapshot>>,
}

impl std::fmt::Debug for DockerPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DockerPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl DockerPlugin {
    /// Creates the Local Docker Control plugin.
    #[must_use]
    pub(crate) fn new(
        enabled: bool,
        runs: Arc<ProgramRuns>,
        terminals: Arc<TerminalResolver>,
        search: Arc<Shared>,
        home_dir: Option<PathBuf>,
    ) -> Self {
        Self {
            enabled,
            runs,
            terminals,
            search,
            home_dir,
            cache: Mutex::new(None),
        }
    }

    /// Evicts the cached container snapshot when the user leaves `Scope::Docker`.
    pub fn leave_scope(&self) {
        *lock(&self.cache) = None;
    }

    fn docker_bin(&self) -> PathBuf {
        find_docker_binary(self.home_dir.as_deref())
    }

    fn docker_spec(
        &self,
        purpose: &'static str,
        args: Vec<OsString>,
        deadline: Duration,
        cap_bytes: usize,
    ) -> RunSpec {
        RunSpec {
            purpose,
            program: self.docker_bin(),
            args,
            cwd: None,
            env_add: Vec::new(),
            env_secret: Vec::new(),
            env_remove: Vec::new(),
            deadline,
            capture: Some(Capture::plain(cap_bytes, true)),
            is_secret: false,
        }
    }

    /// Every docker call blocks the thread that asked for it until the deadline at worst, so the
    /// stop is registered where closing the core reaches it: a daemon that hangs never holds
    /// shutdown for the rest of the deadline.
    fn run_docker(&self, spec: &RunSpec) -> RunResult {
        let stop = Arc::new(RunStop::new());
        self.runs.register_stop(&stop);
        let result = self.runs.execute_sync(spec, &stop);
        self.runs.unregister_stop(&stop);
        result
    }

    fn load_snapshot(&self) -> DockerSnapshot {
        if !self.enabled {
            return DockerSnapshot::Unavailable("Docker control is disabled".to_owned());
        }
        if let Some(cached) = lock(&self.cache).clone() {
            return cached;
        }
        let fresh = self.fetch_containers();
        *lock(&self.cache) = Some(fresh.clone());
        fresh
    }

    fn fetch_containers(&self) -> DockerSnapshot {
        let spec = self.docker_spec(
            "docker.ps",
            vec![
                OsString::from("ps"),
                OsString::from("-a"),
                OsString::from("--format"),
                OsString::from("json"),
            ],
            DOCKER_PS_TIMEOUT,
            DOCKER_PS_CAP,
        );
        let result = self.run_docker(&spec);
        match result.outcome {
            RunOutcome::Exited(0) => match parse_ps_json(&result.output) {
                Ok(containers) => DockerSnapshot::Ready(containers),
                Err(err) => DockerSnapshot::Unavailable(err),
            },
            RunOutcome::NotStarted => DockerSnapshot::Unavailable(
                "Docker CLI not found (install Docker Desktop, OrbStack, or Colima)".to_owned(),
            ),
            RunOutcome::TimedOut => {
                DockerSnapshot::Unavailable("Docker daemon timed out".to_owned())
            }
            RunOutcome::Cancelled => DockerSnapshot::Unavailable("Cancelled".to_owned()),
            _ => {
                let line = last_non_empty_clean_line(&result.output);
                if line.is_empty() {
                    DockerSnapshot::Unavailable(
                        "Docker daemon is not running or unreachable".to_owned(),
                    )
                } else {
                    DockerSnapshot::Unavailable(line)
                }
            }
        }
    }

    fn run_lifecycle_op(&self, op: &'static str, container: &DockerContainer) -> Action {
        let purpose = match op {
            "start" => "docker.start",
            "stop" => "docker.stop",
            _ => "docker.restart",
        };
        let spec = self.docker_spec(
            purpose,
            vec![OsString::from(op), OsString::from(&container.id)],
            DOCKER_OP_TIMEOUT,
            DOCKER_OP_CAP,
        );
        let result = self.run_docker(&spec);
        *lock(&self.cache) = None;
        self.search.mark_stale();
        match result.outcome {
            RunOutcome::Exited(0) => {
                let verb = match op {
                    "start" => "Started",
                    "stop" => "Stopped",
                    _ => "Restarted",
                };
                Action::ShowMessage(format!("{verb} {}", container.name))
            }
            RunOutcome::TimedOut => {
                Action::ShowMessage(format!("docker {op} timed out for {}", container.name))
            }
            RunOutcome::NotStarted => Action::ShowMessage("Docker CLI not found".to_owned()),
            _ => {
                let line = last_non_empty_clean_line(&result.output);
                if line.is_empty() {
                    Action::ShowMessage(format!("docker {op} failed for {}", container.name))
                } else {
                    Action::ShowMessage(format!("docker {op} failed: {line}"))
                }
            }
        }
    }

    fn fetch_logs(&self, container: &DockerContainer) -> Action {
        let spec = self.docker_spec(
            "docker.logs",
            vec![
                OsString::from("logs"),
                OsString::from("--tail"),
                OsString::from("200"),
                OsString::from(&container.id),
            ],
            DOCKER_LOGS_TIMEOUT,
            DOCKER_LOGS_CAP,
        );
        let result = self.run_docker(&spec);
        match result.outcome {
            RunOutcome::Exited(0) => {
                let text = String::from_utf8_lossy(&result.output).into_owned();
                if text.trim().is_empty() {
                    Action::ShowMessage(format!("No logs for {}", container.name))
                } else {
                    Action::CopyText(text)
                }
            }
            RunOutcome::TimedOut => {
                Action::ShowMessage(format!("Fetching logs timed out for {}", container.name))
            }
            RunOutcome::NotStarted => Action::ShowMessage("Docker CLI not found".to_owned()),
            _ => {
                let line = last_non_empty_clean_line(&result.output);
                if line.is_empty() {
                    Action::ShowMessage(format!("Could not read logs for {}", container.name))
                } else {
                    Action::ShowMessage(format!("Could not read logs: {line}"))
                }
            }
        }
    }

    fn open_shell(&self, container: &DockerContainer) -> Action {
        let cmd = format!("docker exec -it {} /bin/sh", container.short_id);
        let cwd = self
            .home_dir
            .as_deref()
            .map_or_else(|| ".".to_owned(), |p| p.to_string_lossy().into_owned());
        self.terminals
            .open_terminal_with_command(&cwd, &cmd, &default_shell_program())
            .unwrap_or(Action::CopyText(cmd))
    }

    fn find_container(&self, id: &str) -> Option<DockerContainer> {
        let DockerSnapshot::Ready(list) = self.load_snapshot() else {
            return None;
        };
        list.into_iter().find(|c| c.id == id)
    }
}

impl Plugin for DockerPlugin {
    fn id(&self) -> u16 {
        PluginId::DOCKER
    }

    fn name(&self) -> &'static str {
        "docker"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::Docker
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::Docker
    }

    fn view(&self) -> Arc<dyn PluginView> {
        let snapshot = self.load_snapshot();
        Arc::new(DockerView {
            snapshot,
            cached: Mutex::new(None),
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == REFRESH_ID {
            for action in REFRESH_ACTIONS {
                out.push(action);
            }
            return;
        }
        if let Some(id) = stable_id.strip_prefix(CONTAINER_PREFIX)
            && let Some(ctr) = self.find_container(id)
        {
            let table: &[RowAction] = if ctr.state.is_running() {
                &RUNNING_ACTIONS
            } else {
                &STOPPED_ACTIONS
            };
            for action in table {
                out.push(action.clone());
            }
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound { what: "docker" });
        }
        if stable_id == REFRESH_ID {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            *lock(&self.cache) = None;
            self.search.mark_stale();
            return Ok(Action::ShowMessage(
                "Refreshed Docker containers".to_owned(),
            ));
        }
        let Some(id) = stable_id.strip_prefix(CONTAINER_PREFIX) else {
            return Err(Error::NotFound {
                what: "docker_container",
            });
        };
        if !is_valid_container_id(id) {
            return Err(Error::InvalidArgument {
                what: "docker_container_id",
            });
        }
        let Some(ctr) = self.find_container(id) else {
            return Err(Error::NotFound {
                what: "docker_container",
            });
        };

        if ctr.state.is_running() {
            match pick {
                Pick::Primary => Ok(self.open_shell(&ctr)),
                Pick::Alternate => Ok(self.run_lifecycle_op("stop", &ctr)),
                Pick::Action3 => Ok(self.run_lifecycle_op("restart", &ctr)),
                Pick::Action4 => Ok(self.fetch_logs(&ctr)),
                Pick::Action5 => Ok(Action::CopyText(ctr.short_id)),
                Pick::Action6 => {
                    *lock(&self.cache) = None;
                    self.search.mark_stale();
                    Ok(Action::ShowMessage(
                        "Refreshed Docker containers".to_owned(),
                    ))
                }
                _ => Err(Error::InvalidArgument { what: "pick" }),
            }
        } else {
            match pick {
                Pick::Primary => Ok(self.run_lifecycle_op("start", &ctr)),
                Pick::Alternate => Ok(self.run_lifecycle_op("restart", &ctr)),
                Pick::Action3 => Ok(self.fetch_logs(&ctr)),
                Pick::Action4 => Ok(Action::CopyText(ctr.short_id)),
                Pick::Action5 => {
                    *lock(&self.cache) = None;
                    self.search.mark_stale();
                    Ok(Action::ShowMessage(
                        "Refreshed Docker containers".to_owned(),
                    ))
                }
                _ => Err(Error::InvalidArgument { what: "pick" }),
            }
        }
    }
}

#[derive(Clone)]
struct PreparedDockerRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
    tier: Tier,
    score: u16,
}

struct DockerView {
    snapshot: DockerSnapshot,
    cached: Mutex<Option<(String, Vec<PreparedDockerRow>)>>,
}

impl DockerView {
    fn evaluate(&self, raw: &str) -> Vec<PreparedDockerRow> {
        let trimmed = raw.trim();
        match &self.snapshot {
            DockerSnapshot::Unavailable(reason) => vec![PreparedDockerRow {
                stable_id: REFRESH_ID.to_owned(),
                title: "Docker unavailable".to_owned(),
                subtitle: reason.clone(),
                accessory: "Refresh".to_owned(),
                tier: Tier::Exact,
                score: u16::MAX,
            }],
            DockerSnapshot::Ready(containers) if containers.is_empty() => vec![PreparedDockerRow {
                stable_id: REFRESH_ID.to_owned(),
                title: "No Docker containers found".to_owned(),
                subtitle: "Press Enter to refresh `docker ps -a`".to_owned(),
                accessory: "Refresh".to_owned(),
                tier: Tier::Exact,
                score: u16::MAX,
            }],
            DockerSnapshot::Ready(containers) => {
                let mut folded = FoldedQuery::new();
                let mut matcher = DefaultMatcher::new();
                let has_filter = !trimmed.is_empty();
                if has_filter {
                    folded.set(trimmed);
                    matcher.prepare(&folded);
                }
                let mut cand_buf: Vec<Candidate> = Vec::with_capacity(1);
                let mut rows = Vec::with_capacity(containers.len());
                for (idx, ctr) in containers.iter().enumerate() {
                    let score = if has_filter {
                        let search_blob = format!(
                            "{} {} {} {}",
                            ctr.name.to_ascii_lowercase(),
                            ctr.image.to_ascii_lowercase(),
                            ctr.short_id.to_ascii_lowercase(),
                            ctr.state.badge().to_ascii_lowercase(),
                        );
                        cand_buf.clear();
                        matcher.match_batch(&[search_blob.as_str()], 0, Pass::Exact, &mut cand_buf);
                        let Some(c) = cand_buf.first() else {
                            continue;
                        };
                        c.score
                    } else {
                        u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX))
                    };
                    let tier = if ctr.state == ContainerState::Running {
                        Tier::Exact
                    } else {
                        Tier::Prefix
                    };
                    rows.push(PreparedDockerRow {
                        stable_id: format!("{CONTAINER_PREFIX}{}", ctr.id),
                        title: ctr.name.clone(),
                        subtitle: ctr.subtitle(),
                        accessory: ctr.state.badge().to_owned(),
                        tier,
                        score,
                    });
                }
                rows
            }
        }
    }
}

impl PluginView for DockerView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let mut guard = lock(&self.cached);
        let rows = match guard.as_ref() {
            Some((cached_raw, rows)) if cached_raw == q.raw => rows,
            _ => {
                let evaluated = self.evaluate(q.raw);
                &guard.insert((q.raw.to_owned(), evaluated)).1
            }
        };
        for (idx, row) in rows.iter().enumerate() {
            out.push(Hit {
                plugin: PluginId::DOCKER,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: row.tier,
                score: row.score,
                title_len: u16::try_from(row.title.len()).unwrap_or(u16::MAX),
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let mut guard = lock(&self.cached);
        if guard
            .as_ref()
            .is_none_or(|(cached_raw, _)| cached_raw != input.raw)
        {
            let evaluated = self.evaluate(input.raw);
            *guard = Some((input.raw.to_owned(), evaluated));
        }
        let item = guard.as_ref()?.1.get(hit.slot as usize)?.clone();
        drop(guard);
        scratch.title = item.title;
        scratch.subtitle = item.subtitle;
        "dev.docker".clone_into(&mut scratch.icon_key);
        scratch.accessory = item.accessory;
        scratch.stable_id = item.stable_id;
        Some(Row {
            kind: RecordKind::Command,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: "",
        })
    }
}
