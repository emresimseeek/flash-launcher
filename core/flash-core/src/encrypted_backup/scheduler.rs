//! Schedule cadence evaluation, battery-deferral state, and destination resolution for
//! scheduled encrypted backups.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::settings::BackupSettings;
use crate::sync::lock;

const MS_PER_DAY: i64 = 86_400_000;
const SCHEDULE_STATE_FILE: &str = "schedule_state.json";

/// Persisted lightweight status of scheduled encrypted backups (contains zero secrets).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupScheduleState {
    /// Timestamp of the last completed backup (Unix ms), or `0` if none yet.
    pub last_backup_ms: i64,
    /// Last backup file name (basename only).
    #[serde(default)]
    pub last_file_name: String,
    /// Last non-fatal status message (e.g. `"deferred_on_battery"`, `"ok"`, `"missing_passphrase"`).
    #[serde(default)]
    pub last_status: String,
}

/// Manages schedule state, cached host battery flag, and backup directory resolution.
pub struct BackupScheduler {
    data_dir: PathBuf,
    state: Mutex<BackupScheduleState>,
    on_battery: Mutex<bool>,
}

impl BackupScheduler {
    /// Loads existing schedule state from `<data_dir>/backups/schedule_state.json` if present.
    #[must_use]
    pub fn new(data_dir: PathBuf) -> Self {
        let state_path = data_dir.join("backups").join(SCHEDULE_STATE_FILE);
        let state = fs::read(&state_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            data_dir,
            state: Mutex::new(state),
            on_battery: Mutex::new(false),
        }
    }

    /// Resolves the active encrypted backup directory (custom `[backup] directory` or
    /// `<data_dir>/backups/scheduled`).
    #[must_use]
    pub fn backup_dir(&self, settings: &BackupSettings) -> PathBuf {
        let custom = settings.directory.trim();
        if custom.is_empty() {
            self.data_dir.join("backups").join("scheduled")
        } else {
            PathBuf::from(custom)
        }
    }

    /// Updates cached host battery status fed by macOS/Windows power listeners.
    pub fn set_on_battery(&self, on_battery: bool) {
        *lock(&self.on_battery) = on_battery;
    }

    /// Returns whether the host is currently reported as running on battery power.
    #[must_use]
    pub fn on_battery(&self) -> bool {
        *lock(&self.on_battery)
    }

    /// Returns the current schedule state snapshot.
    #[must_use]
    pub fn state(&self) -> BackupScheduleState {
        lock(&self.state).clone()
    }

    /// Checks whether a scheduled backup should run now, respecting `enabled`, `schedule`,
    /// `skip_on_battery`, and `last_backup_ms`.
    #[must_use]
    pub fn check_due(&self, settings: &BackupSettings, now_ms: i64) -> BackupDueDecision {
        if !settings.enabled || settings.schedule == "off" {
            return BackupDueDecision::Disabled;
        }
        let last_ms = lock(&self.state).last_backup_ms;
        if !is_backup_due(now_ms, last_ms, &settings.schedule) {
            return BackupDueDecision::NotDue;
        }
        if settings.skip_on_battery && self.on_battery() {
            let mut st = lock(&self.state);
            "deferred_on_battery".clone_into(&mut st.last_status);
            return BackupDueDecision::DeferredOnBattery;
        }
        BackupDueDecision::Due
    }

    /// Records a completed backup and persists `schedule_state.json` atomically.
    pub fn record_completed(&self, now_ms: i64, file_path: &Path) -> Result<(), Error> {
        let file_name = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let next = {
            let mut st = lock(&self.state);
            st.last_backup_ms = now_ms;
            st.last_file_name = file_name;
            "ok".clone_into(&mut st.last_status);
            st.clone()
        };
        self.persist_state(&next)
    }

    /// Records a non-fatal status string (never contains secrets or paths).
    pub fn record_status(&self, status: &str) {
        let next = {
            let mut st = lock(&self.state);
            status.clone_into(&mut st.last_status);
            st.clone()
        };
        let _ = self.persist_state(&next);
    }

    fn persist_state(&self, state: &BackupScheduleState) -> Result<(), Error> {
        let dir = self.data_dir.join("backups");
        fs::create_dir_all(&dir).map_err(|source| Error::Io {
            context: "creating backup state directory",
            source,
        })?;
        let tmp = dir.join(format!(".{SCHEDULE_STATE_FILE}.tmp"));
        let dst = dir.join(SCHEDULE_STATE_FILE);
        let bytes = serde_json::to_vec_pretty(state).map_err(|e| Error::Internal {
            message: format!("serializing backup schedule state: {e}"),
        })?;
        fs::write(&tmp, bytes).map_err(|source| Error::Io {
            context: "writing backup schedule state",
            source,
        })?;
        fs::rename(&tmp, &dst).map_err(|source| Error::Io {
            context: "replacing backup schedule state",
            source,
        })
    }
}

/// Outcome of evaluating whether an automatic scheduled backup should run now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupDueDecision {
    /// Scheduled backups are disabled or schedule is `"off"`.
    Disabled,
    /// Last backup is still within the configured interval.
    NotDue,
    /// Due, but deferred because `skip_on_battery` is true and host is on battery.
    DeferredOnBattery,
    /// Due and permitted to run now.
    Due,
}

/// Returns `true` when `now_ms` has passed the configured cadence since `last_backup_ms`.
#[must_use]
pub fn is_backup_due(now_ms: i64, last_backup_ms: i64, schedule: &str) -> bool {
    let interval_ms = match schedule {
        "daily" => MS_PER_DAY,
        "weekly" => 7 * MS_PER_DAY,
        "monthly" => 30 * MS_PER_DAY,
        _ => return false,
    };
    if last_backup_ms <= 0 {
        return true;
    }
    now_ms.saturating_sub(last_backup_ms) >= interval_ms
}
