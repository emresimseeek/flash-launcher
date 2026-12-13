//! Flash Focus engine: Block/Allow session state, snooze, app restore list, categories, and
//! live Root Search status row.

mod plugin;
pub mod state;
#[cfg(test)]
mod tests;

pub use self::plugin::FocusPlugin;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use flash_store::WriteOp;
use serde::{Deserialize, Serialize};

use crate::clock::CoreClock;
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::settings::{SettingsSnapshot, Table, Value};
use crate::sync::lock;
use crate::writer::WriterHandle;

use self::state::{
    FocusCategory, FocusMode, FocusSession, FocusStatus, RestoreApp, SnoozePolicy,
    default_categories, export_categories_json, import_categories_json,
};

/// Live `[focus]` settings snapshot used as defaults when starting a session.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the independent boolean toggles in [focus] config.toml"
)]
#[derive(Debug, Clone)]
pub struct FocusDefaults {
    /// Default duration in minutes.
    pub default_duration_min: i64,
    /// Default mode (`Block` or `Allow`).
    pub default_mode: FocusMode,
    /// Default snooze policy.
    pub snooze_policy: SnoozePolicy,
    /// Restore terminated apps on completion.
    pub restore_terminated_apps: bool,
    /// Auto-pair Focus Dimmer.
    pub pair_focus_dimmer: bool,
    /// Auto-pair Ambient Noise.
    pub pair_ambient_noise: bool,
    /// Auto-pair Pomodoro.
    pub pair_pomodoro: bool,
    /// Show countdown in menu bar / tray.
    pub show_menubar_countdown: bool,
}

impl Default for FocusDefaults {
    fn default() -> Self {
        Self {
            default_duration_min: 25,
            default_mode: FocusMode::Block,
            snooze_policy: SnoozePolicy::FiveMin,
            restore_terminated_apps: true,
            pair_focus_dimmer: false,
            pair_ambient_noise: false,
            pair_pomodoro: false,
            show_menubar_countdown: true,
        }
    }
}

impl FocusDefaults {
    /// Extracts typed `[focus]` defaults from a settings snapshot.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        snap.section("focus").map_or_default(Self::from_table)
    }

    /// Extracts typed `[focus]` defaults from a `[focus]` table.
    #[must_use]
    pub fn from_table(table: &Table) -> Self {
        let mut out = Self::default();
        if let Some(v) = table
            .get("default_duration_min")
            .and_then(Value::as_integer)
        {
            out.default_duration_min = v.clamp(1, 480);
        }
        if let Some(v) = table.get("default_mode").and_then(Value::as_str) {
            out.default_mode = FocusMode::parse(v);
        }
        if let Some(v) = table.get("snooze_policy").and_then(Value::as_str) {
            out.snooze_policy = SnoozePolicy::parse(v);
        }
        if let Some(v) = table
            .get("restore_terminated_apps")
            .and_then(Value::as_bool)
        {
            out.restore_terminated_apps = v;
        }
        if let Some(v) = table.get("pair_focus_dimmer").and_then(Value::as_bool) {
            out.pair_focus_dimmer = v;
        }
        if let Some(v) = table.get("pair_ambient_noise").and_then(Value::as_bool) {
            out.pair_ambient_noise = v;
        }
        if let Some(v) = table.get("pair_pomodoro").and_then(Value::as_bool) {
            out.pair_pomodoro = v;
        }
        if let Some(v) = table.get("show_menubar_countdown").and_then(Value::as_bool) {
            out.show_menubar_countdown = v;
        }
        out
    }
}

/// JSON snapshot returned by `flash_focus_state_json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusStatePayload {
    /// Current lifecycle phase (`"idle"`, `"active"`, `"paused"`, `"snoozed"`).
    pub status: FocusStatus,
    /// Active category id (empty when idle).
    pub category_id: String,
    /// Active category display name (empty when idle).
    pub category_name: String,
    /// Active mode (`"block"` or `"allow"`).
    pub mode: FocusMode,
    /// Start time in Unix ms (`0` when idle).
    pub started_at_ms: i64,
    /// Scheduled end time in Unix ms (`0` when idle).
    pub ends_at_ms: i64,
    /// Pause timestamp in Unix ms (`0` when not paused).
    pub paused_at_ms: i64,
    /// Snooze expiry timestamp in Unix ms (`0` when not snoozed).
    pub snooze_until_ms: i64,
    /// Remaining session seconds.
    pub remaining_seconds: i64,
    /// Remaining snooze seconds.
    pub snooze_remaining_seconds: i64,
    /// Effective snooze policy.
    pub snooze_policy: SnoozePolicy,
    /// Target app identifiers.
    pub apps: Vec<String>,
    /// Target URL patterns.
    pub urls: Vec<String>,
    /// Apps terminated during the session awaiting restore.
    pub restore_apps: Vec<RestoreApp>,
    /// Auto-pair Focus Dimmer.
    pub pair_dimmer: bool,
    /// Auto-pair Ambient Noise.
    pub pair_ambient: bool,
    /// Auto-pair Pomodoro.
    pub pair_pomodoro: bool,
    /// Formatted Root Search title (empty when idle).
    pub status_title: String,
    /// Formatted Root Search subtitle (empty when idle).
    pub status_subtitle: String,
}

impl FocusStatePayload {
    fn idle(defaults: &FocusDefaults) -> Self {
        Self {
            status: FocusStatus::Idle,
            category_id: String::new(),
            category_name: String::new(),
            mode: defaults.default_mode,
            started_at_ms: 0,
            ends_at_ms: 0,
            paused_at_ms: 0,
            snooze_until_ms: 0,
            remaining_seconds: 0,
            snooze_remaining_seconds: 0,
            snooze_policy: defaults.snooze_policy,
            apps: Vec::new(),
            urls: Vec::new(),
            restore_apps: Vec::new(),
            pair_dimmer: defaults.pair_focus_dimmer,
            pair_ambient: defaults.pair_ambient_noise,
            pair_pomodoro: defaults.pair_pomodoro,
            status_title: String::new(),
            status_subtitle: String::new(),
        }
    }

    fn from_session(s: &FocusSession, now_ms: i64) -> Self {
        Self {
            status: s.status,
            category_id: s.category_id.clone(),
            category_name: s.category_name.clone(),
            mode: s.mode,
            started_at_ms: s.started_at_ms,
            ends_at_ms: s.ends_at_ms,
            paused_at_ms: s.paused_at_ms,
            snooze_until_ms: s.snooze_until_ms,
            remaining_seconds: s.remaining_seconds(now_ms),
            snooze_remaining_seconds: s.snooze_remaining_seconds(now_ms),
            snooze_policy: s.snooze_policy,
            apps: s.apps.clone(),
            urls: s.urls.clone(),
            restore_apps: s.restore_apps.clone(),
            pair_dimmer: s.pair_dimmer,
            pair_ambient: s.pair_ambient,
            pair_pomodoro: s.pair_pomodoro,
            status_title: s.status_title(now_ms),
            status_subtitle: s.status_subtitle(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum FocusCommand {
    Start {
        #[serde(default)]
        category_id: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        mode: Option<FocusMode>,
        #[serde(default)]
        duration_min: Option<i64>,
        #[serde(default)]
        snooze_policy: Option<SnoozePolicy>,
        #[serde(default)]
        apps: Option<Vec<String>>,
        #[serde(default)]
        urls: Option<Vec<String>>,
        #[serde(default)]
        pair_dimmer: Option<bool>,
        #[serde(default)]
        pair_ambient: Option<bool>,
        #[serde(default)]
        pair_pomodoro: Option<bool>,
    },
    Toggle {
        #[serde(default)]
        category_id: Option<String>,
        #[serde(default)]
        duration_min: Option<i64>,
    },
    Pause,
    Resume,
    Complete,
    Snooze {
        #[serde(default)]
        minutes: Option<i64>,
    },
    Edit {
        #[serde(default)]
        duration_min: Option<i64>,
        #[serde(default)]
        add_minutes: Option<i64>,
        #[serde(default)]
        mode: Option<FocusMode>,
        #[serde(default)]
        snooze_policy: Option<SnoozePolicy>,
        #[serde(default)]
        apps: Option<Vec<String>>,
        #[serde(default)]
        urls: Option<Vec<String>>,
    },
    Tick,
    ShouldBlock {
        app_id: String,
    },
    PushTerminated {
        app_id: String,
        #[serde(default)]
        launch_path: String,
        #[serde(default)]
        name: String,
    },
    CategoriesList,
    CategorySave {
        category: FocusCategory,
    },
    CategoryDelete {
        id: String,
    },
    CategoriesExport,
    CategoriesImport {
        json: String,
        #[serde(default)]
        replace: bool,
    },
}

struct FocusInner {
    categories: Vec<FocusCategory>,
    session: Option<FocusSession>,
    defaults: FocusDefaults,
    writer: Option<WriterHandle>,
    shared: Option<Arc<Shared>>,
    browser_bridge: Option<Arc<crate::browser_bridge::BrowserBridgeService>>,
}

/// Core-owned Flash Focus service shared between Root Search, FFI, and native shells.
pub struct FocusService {
    clock: Arc<CoreClock>,
    active: AtomicBool,
    inner: Mutex<FocusInner>,
}

impl FocusService {
    /// Creates a new service with built-in starter categories and idle session.
    #[must_use]
    pub fn new(clock: Arc<CoreClock>) -> Self {
        Self {
            clock,
            active: AtomicBool::new(false),
            inner: Mutex::new(FocusInner {
                categories: default_categories(),
                session: None,
                defaults: FocusDefaults::default(),
                writer: None,
                shared: None,
                browser_bridge: None,
            }),
        }
    }

    /// Lock-free check for whether a Focus session is currently active, paused, or snoozed.
    #[must_use]
    pub(super) fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    /// Attaches persisted categories/session, `[focus]` settings, writer, and search notifier.
    pub(crate) fn attach(
        &self,
        categories: Vec<FocusCategory>,
        session: Option<FocusSession>,
        defaults: FocusDefaults,
        writer: WriterHandle,
        shared: Arc<Shared>,
    ) {
        let mut inner = lock(&self.inner);
        inner.defaults = defaults;
        inner.categories = if categories.is_empty() {
            default_categories()
        } else {
            categories
        };
        let now = self.clock.now_ms();
        inner.session = match session {
            Some(mut s) => {
                if s.status != FocusStatus::Idle && !s.tick(now) {
                    Some(s)
                } else {
                    writer.send(WriteOp::FocusSessionClear);
                    None
                }
            }
            None => None,
        };
        self.active
            .store(inner.session.is_some(), Ordering::Release);
        inner.writer = Some(writer);
        inner.shared = Some(shared);
    }

    /// Attaches the browser extension bridge so Focus transitions push `set_focus_rules`.
    pub(crate) fn attach_browser_bridge(
        &self,
        bridge: &Arc<crate::browser_bridge::BrowserBridgeService>,
    ) {
        let session = {
            let mut inner = lock(&self.inner);
            inner.browser_bridge = Some(Arc::clone(bridge));
            inner.session.clone()
        };
        bridge.sync_focus_session(session.as_ref());
    }

    /// Updates cached `[focus]` defaults when settings change.
    pub(crate) fn update_defaults(&self, table: &Table) {
        let mut inner = lock(&self.inner);
        inner.defaults = FocusDefaults::from_table(table);
    }

    /// Returns the live Focus state serialized as JSON.
    pub fn state_json(&self) -> Result<String, Error> {
        let now = self.clock.now_ms();
        let payload = {
            let mut inner = lock(&self.inner);
            Self::advance_locked(&self.active, &mut inner, now);
            match &inner.session {
                Some(s) => FocusStatePayload::from_session(s, now),
                None => FocusStatePayload::idle(&inner.defaults),
            }
        };
        serde_json::to_string(&payload).map_err(|_| Error::InvalidArgument {
            what: "focus state",
        })
    }

    /// Executes one JSON-encoded Focus command and returns a JSON response.
    #[expect(
        clippy::too_many_lines,
        reason = "single JSON command dispatcher across Focus session and category ops"
    )]
    pub fn handle_command_json(&self, raw: &str) -> Result<String, Error> {
        let cmd: FocusCommand = serde_json::from_str(raw).map_err(|_| Error::InvalidArgument {
            what: "focus command json",
        })?;
        let now = self.clock.now_ms();
        match cmd {
            FocusCommand::Start {
                category_id,
                name,
                mode,
                duration_min,
                snooze_policy,
                apps,
                urls,
                pair_dimmer,
                pair_ambient,
                pair_pomodoro,
            } => {
                let mut inner = lock(&self.inner);
                let session = build_session(
                    &inner,
                    now,
                    category_id.as_deref(),
                    name,
                    mode,
                    duration_min,
                    snooze_policy,
                    apps,
                    urls,
                    pair_dimmer,
                    pair_ambient,
                    pair_pomodoro,
                );
                persist_session(&inner, Some(&session));
                inner.session = Some(session.clone());
                self.active.store(true, Ordering::Release);
                notify_changed(&inner);
                let payload = FocusStatePayload::from_session(&session, now);
                to_json(&payload)
            }
            FocusCommand::Toggle {
                category_id,
                duration_min,
            } => {
                let mut inner = lock(&self.inner);
                Self::advance_locked(&self.active, &mut inner, now);
                if let Some(existing) = inner.session.take() {
                    self.active.store(false, Ordering::Release);
                    let restore = if inner.defaults.restore_terminated_apps {
                        existing.restore_apps
                    } else {
                        Vec::new()
                    };
                    persist_session(&inner, None);
                    notify_changed(&inner);
                    return to_json(&serde_json::json!({
                        "action": "completed",
                        "restoreApps": restore,
                        "state": FocusStatePayload::idle(&inner.defaults),
                    }));
                }
                let session = build_session(
                    &inner,
                    now,
                    category_id.as_deref(),
                    None,
                    None,
                    duration_min,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                );
                persist_session(&inner, Some(&session));
                inner.session = Some(session.clone());
                self.active.store(true, Ordering::Release);
                notify_changed(&inner);
                to_json(&serde_json::json!({
                    "action": "started",
                    "restoreApps": [],
                    "state": FocusStatePayload::from_session(&session, now),
                }))
            }
            FocusCommand::Pause => {
                let mut inner = lock(&self.inner);
                Self::advance_locked(&self.active, &mut inner, now);
                let Some(session) = inner.session.as_mut() else {
                    return Err(Error::NotFound {
                        what: "active focus session",
                    });
                };
                if session.status != FocusStatus::Paused {
                    session.status = FocusStatus::Paused;
                    session.paused_at_ms = now;
                    session.snooze_until_ms = 0;
                    let snapshot = session.clone();
                    persist_session(&inner, Some(&snapshot));
                    notify_changed(&inner);
                    return to_json(&FocusStatePayload::from_session(&snapshot, now));
                }
                let snapshot = session.clone();
                to_json(&FocusStatePayload::from_session(&snapshot, now))
            }
            FocusCommand::Resume => {
                let mut inner = lock(&self.inner);
                let Some(session) = inner.session.as_mut() else {
                    return Err(Error::NotFound {
                        what: "focus session",
                    });
                };
                if session.status == FocusStatus::Paused && session.paused_at_ms > 0 {
                    let paused_delta = (now - session.paused_at_ms).max(0);
                    session.ends_at_ms = session.ends_at_ms.saturating_add(paused_delta);
                }
                session.status = FocusStatus::Active;
                session.paused_at_ms = 0;
                session.snooze_until_ms = 0;
                let snapshot = session.clone();
                persist_session(&inner, Some(&snapshot));
                notify_changed(&inner);
                to_json(&FocusStatePayload::from_session(&snapshot, now))
            }
            FocusCommand::Complete => {
                let mut inner = lock(&self.inner);
                let restore = inner.session.take().map_or_default(|s| {
                    if inner.defaults.restore_terminated_apps {
                        s.restore_apps
                    } else {
                        Vec::new()
                    }
                });
                self.active.store(false, Ordering::Release);
                persist_session(&inner, None);
                notify_changed(&inner);
                to_json(&serde_json::json!({
                    "restoreApps": restore,
                    "state": FocusStatePayload::idle(&inner.defaults),
                }))
            }
            FocusCommand::Snooze { minutes } => {
                let mut inner = lock(&self.inner);
                Self::advance_locked(&self.active, &mut inner, now);
                let Some(session) = inner.session.as_mut() else {
                    return Err(Error::NotFound {
                        what: "active focus session",
                    });
                };
                let Some(policy_ms) = session.snooze_policy.duration_ms() else {
                    return Err(Error::InvalidArgument {
                        what: "snooze disabled by strict focus policy",
                    });
                };
                let dur_ms = minutes
                    .filter(|&m| (1..=10).contains(&m))
                    .map_or(policy_ms, |m| (m * 60_000).min(policy_ms));
                session.status = FocusStatus::Snoozed;
                session.paused_at_ms = 0;
                session.snooze_until_ms = now.saturating_add(dur_ms);
                let snapshot = session.clone();
                persist_session(&inner, Some(&snapshot));
                notify_changed(&inner);
                to_json(&FocusStatePayload::from_session(&snapshot, now))
            }
            FocusCommand::Edit {
                duration_min,
                add_minutes,
                mode,
                snooze_policy,
                apps,
                urls,
            } => {
                let mut inner = lock(&self.inner);
                Self::advance_locked(&self.active, &mut inner, now);
                let Some(session) = inner.session.as_mut() else {
                    return Err(Error::NotFound {
                        what: "active focus session",
                    });
                };
                if let Some(mins) = duration_min {
                    let clamped = mins.clamp(1, 480);
                    let anchor =
                        if session.status == FocusStatus::Paused && session.paused_at_ms > 0 {
                            session.paused_at_ms
                        } else {
                            now
                        };
                    session.ends_at_ms = anchor.saturating_add(clamped * 60_000);
                }
                if let Some(add) = add_minutes {
                    let delta = add.clamp(-240, 240) * 60_000;
                    session.ends_at_ms = session.ends_at_ms.saturating_add(delta).max(now + 1_000);
                }
                if let Some(m) = mode {
                    session.mode = m;
                }
                if let Some(p) = snooze_policy {
                    session.snooze_policy = p;
                }
                if let Some(a) = apps {
                    session.apps = a;
                }
                if let Some(u) = urls {
                    session.urls = u;
                }
                let snapshot = session.clone();
                persist_session(&inner, Some(&snapshot));
                notify_changed(&inner);
                to_json(&FocusStatePayload::from_session(&snapshot, now))
            }
            FocusCommand::Tick => {
                let mut inner = lock(&self.inner);
                let completed_restore = Self::advance_locked(&self.active, &mut inner, now);
                let payload = match &inner.session {
                    Some(s) => FocusStatePayload::from_session(s, now),
                    None => FocusStatePayload::idle(&inner.defaults),
                };
                to_json(&serde_json::json!({
                    "completed": completed_restore.is_some(),
                    "restoreApps": completed_restore.unwrap_or_default(),
                    "state": payload,
                }))
            }
            FocusCommand::ShouldBlock { app_id } => {
                let mut inner = lock(&self.inner);
                Self::advance_locked(&self.active, &mut inner, now);
                let blocked = inner
                    .session
                    .as_ref()
                    .is_some_and(|s| s.should_block_app(&app_id, now));
                to_json(&serde_json::json!({ "blocked": blocked }))
            }
            FocusCommand::PushTerminated {
                app_id,
                launch_path,
                name,
            } => {
                let mut inner = lock(&self.inner);
                if let Some(session) = inner.session.as_mut() {
                    session.record_terminated(&RestoreApp {
                        app_id,
                        launch_path,
                        name,
                    });
                    let snapshot = session.clone();
                    persist_session(&inner, Some(&snapshot));
                    return to_json(&serde_json::json!({
                        "count": snapshot.restore_apps.len(),
                    }));
                }
                to_json(&serde_json::json!({ "count": 0 }))
            }
            FocusCommand::CategoriesList => {
                let inner = lock(&self.inner);
                to_json(&inner.categories)
            }
            FocusCommand::CategorySave { mut category } => {
                category.normalize()?;
                category.updated_at_ms = now;
                let mut inner = lock(&self.inner);
                if let Some(slot) = inner
                    .categories
                    .iter_mut()
                    .find(|c| c.id.eq_ignore_ascii_case(&category.id))
                {
                    *slot = category.clone();
                } else {
                    if inner.categories.len() >= 64 {
                        return Err(Error::InvalidArgument {
                            what: "focus category limit (64)",
                        });
                    }
                    inner.categories.push(category.clone());
                }
                inner.categories.sort_by_key(|a| a.name.to_lowercase());
                if let Some(writer) = &inner.writer {
                    writer.send(WriteOp::FocusCategoryPut(category.to_row()));
                }
                notify_changed(&inner);
                to_json(&category)
            }
            FocusCommand::CategoryDelete { id } => {
                let mut inner = lock(&self.inner);
                let before = inner.categories.len();
                inner
                    .categories
                    .retain(|c| !c.id.eq_ignore_ascii_case(id.trim()));
                if inner.categories.len() == before {
                    return Err(Error::NotFound {
                        what: "focus category",
                    });
                }
                if let Some(writer) = &inner.writer {
                    writer.send(WriteOp::FocusCategoryDelete {
                        id: id.trim().to_owned(),
                    });
                }
                notify_changed(&inner);
                to_json(&serde_json::json!({ "deleted": id.trim() }))
            }
            FocusCommand::CategoriesExport => {
                let inner = lock(&self.inner);
                let exported = export_categories_json(&inner.categories)?;
                to_json(&serde_json::json!({ "json": exported }))
            }
            FocusCommand::CategoriesImport { json, replace } => {
                let mut incoming = import_categories_json(&json)?;
                for cat in &mut incoming {
                    cat.updated_at_ms = now;
                }
                let mut inner = lock(&self.inner);
                if replace {
                    for old in &inner.categories {
                        if let Some(writer) = &inner.writer {
                            writer.send(WriteOp::FocusCategoryDelete { id: old.id.clone() });
                        }
                    }
                    inner.categories.clear();
                }
                for cat in incoming {
                    if let Some(slot) = inner
                        .categories
                        .iter_mut()
                        .find(|c| c.id.eq_ignore_ascii_case(&cat.id))
                    {
                        *slot = cat.clone();
                    } else if inner.categories.len() < 64 {
                        inner.categories.push(cat.clone());
                    }
                    if let Some(writer) = &inner.writer {
                        writer.send(WriteOp::FocusCategoryPut(cat.to_row()));
                    }
                }
                inner.categories.sort_by_key(|a| a.name.to_lowercase());
                notify_changed(&inner);
                to_json(&inner.categories)
            }
        }
    }

    fn advance_locked(
        active: &AtomicBool,
        inner: &mut FocusInner,
        now_ms: i64,
    ) -> Option<Vec<RestoreApp>> {
        let session = inner.session.as_mut()?;
        let prev_status = session.status;
        if session.tick(now_ms) {
            let finished = inner.session.take()?;
            active.store(false, Ordering::Release);
            let restore = if inner.defaults.restore_terminated_apps {
                finished.restore_apps
            } else {
                Vec::new()
            };
            persist_session(inner, None);
            notify_changed(inner);
            return Some(restore);
        }
        if session.status != prev_status {
            let snap = session.clone();
            persist_session(inner, Some(&snap));
            notify_changed(inner);
        }
        None
    }

    pub(super) fn snapshot_for_root(&self) -> Option<(String, String, FocusStatus)> {
        let now = self.clock.now_ms();
        let mut inner = lock(&self.inner);
        Self::advance_locked(&self.active, &mut inner, now);
        let session = inner.session.as_ref()?;
        Some((
            session.status_title(now),
            session.status_subtitle(),
            session.status,
        ))
    }

    /// Returns `(name, remaining_secs, is_paused)` for an active Focus session (used by Root Widgets).
    #[must_use]
    pub(crate) fn widget_snapshot(&self) -> Option<(String, i64, bool)> {
        let now = self.clock.now_ms();
        let mut inner = lock(&self.inner);
        Self::advance_locked(&self.active, &mut inner, now);
        let session = inner.session.as_ref()?;
        let remaining_s = session.remaining_seconds(now);
        Some((
            session.category_name.clone(),
            remaining_s,
            session.status == FocusStatus::Paused,
        ))
    }

    /// Returns a cloned snapshot of all saved Focus categories (used by encrypted backups).
    #[must_use]
    pub(crate) fn categories_snapshot(&self) -> Vec<FocusCategory> {
        lock(&self.inner).categories.clone()
    }

    /// Replaces Focus categories from an encrypted backup restore and persists them.
    pub(crate) fn replace_categories(&self, categories: Vec<FocusCategory>) {
        let mut inner = lock(&self.inner);
        if let Some(writer) = &inner.writer {
            for existing in &inner.categories {
                let _ = writer.commit(vec![WriteOp::FocusCategoryDelete {
                    id: existing.id.clone(),
                }]);
            }
            for cat in &categories {
                let _ = writer.commit(vec![WriteOp::FocusCategoryPut(cat.to_row())]);
            }
        }
        inner.categories = categories;
        notify_changed(&inner);
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "maps optional FocusCommand::Start overrides onto FocusDefaults"
)]
fn build_session(
    inner: &FocusInner,
    now_ms: i64,
    category_id: Option<&str>,
    name: Option<String>,
    mode: Option<FocusMode>,
    duration_min: Option<i64>,
    snooze_policy: Option<SnoozePolicy>,
    apps: Option<Vec<String>>,
    urls: Option<Vec<String>>,
    pair_dimmer: Option<bool>,
    pair_ambient: Option<bool>,
    pair_pomodoro: Option<bool>,
) -> FocusSession {
    let cat = category_id
        .and_then(|id| {
            inner
                .categories
                .iter()
                .find(|c| c.id.eq_ignore_ascii_case(id.trim()))
        })
        .or_else(|| {
            if category_id.is_none() && apps.is_none() && name.is_none() {
                inner.categories.first()
            } else {
                None
            }
        });
    let mins = duration_min
        .unwrap_or(inner.defaults.default_duration_min)
        .clamp(1, 480);
    let final_name = name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| cat.map(|c| c.name.clone()))
        .unwrap_or_else(|| "Focus".to_owned());
    let final_id = cat.map_or_else(|| "custom".to_owned(), |c| c.id.clone());
    let final_mode = mode
        .or_else(|| cat.map(|c| c.mode))
        .unwrap_or(inner.defaults.default_mode);
    let final_apps = apps
        .or_else(|| cat.map(|c| c.apps.clone()))
        .unwrap_or_default();
    let final_urls = urls
        .or_else(|| cat.map(|c| c.urls.clone()))
        .unwrap_or_default();
    let final_snooze = snooze_policy.unwrap_or(inner.defaults.snooze_policy);
    FocusSession {
        status: FocusStatus::Active,
        category_id: final_id,
        category_name: final_name,
        mode: final_mode,
        started_at_ms: now_ms,
        ends_at_ms: now_ms.saturating_add(mins * 60_000),
        paused_at_ms: 0,
        snooze_until_ms: 0,
        snooze_policy: final_snooze,
        apps: final_apps,
        urls: final_urls,
        restore_apps: Vec::new(),
        pair_dimmer: pair_dimmer.unwrap_or_else(|| {
            cat.map_or(inner.defaults.pair_focus_dimmer, |c| {
                c.pair_dimmer || inner.defaults.pair_focus_dimmer
            })
        }),
        pair_ambient: pair_ambient.unwrap_or_else(|| {
            cat.map_or(inner.defaults.pair_ambient_noise, |c| {
                c.pair_ambient || inner.defaults.pair_ambient_noise
            })
        }),
        pair_pomodoro: pair_pomodoro.unwrap_or_else(|| {
            cat.map_or(inner.defaults.pair_pomodoro, |c| {
                c.pair_pomodoro || inner.defaults.pair_pomodoro
            })
        }),
    }
}

fn persist_session(inner: &FocusInner, session: Option<&FocusSession>) {
    if let Some(writer) = &inner.writer {
        match session {
            Some(s) => writer.send(WriteOp::FocusSessionPut(s.to_row())),
            None => writer.send(WriteOp::FocusSessionClear),
        }
    }
}

fn notify_changed(inner: &FocusInner) {
    if let Some(bridge) = &inner.browser_bridge {
        bridge.sync_focus_session(inner.session.as_ref());
    }
    if let Some(shared) = &inner.shared {
        shared.mark_stale();
        shared.post(Notice::FocusChanged);
    }
}

fn to_json<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::InvalidArgument {
        what: "focus json response",
    })
}
