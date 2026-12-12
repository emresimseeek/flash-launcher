//! Pure Flash Focus state machine, Block/Allow decision rules, categories, and JSON import/export.

use flash_store::{FocusCategoryRow, FocusSessionRow};
use serde::{Deserialize, Serialize};

use crate::error::Error;

/// Whether a Focus category blocks listed targets or allows only listed targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusMode {
    /// Block listed apps (and URLs).
    Block,
    /// Allow only listed apps (plus Flash and OS essentials); block all others.
    Allow,
}

impl FocusMode {
    /// Numeric representation stored in SQLite.
    #[must_use]
    pub const fn to_i64(self) -> i64 {
        match self {
            Self::Block => 0,
            Self::Allow => 1,
        }
    }

    /// Parses SQLite numeric mode.
    #[must_use]
    pub const fn from_i64(v: i64) -> Self {
        match v {
            1 => Self::Allow,
            _ => Self::Block,
        }
    }

    /// Parses a string setting value.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "allow" | "whitelist" => Self::Allow,
            _ => Self::Block,
        }
    }
}

/// Allowed snooze policy for a Focus session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnoozePolicy {
    /// Strict mode: snooze is refused.
    None,
    /// 1 minute snooze.
    #[serde(rename = "1m")]
    OneMin,
    /// 3 minute snooze.
    #[serde(rename = "3m")]
    ThreeMin,
    /// 5 minute snooze.
    #[serde(rename = "5m")]
    FiveMin,
    /// 10 minute snooze.
    #[serde(rename = "10m")]
    TenMin,
}

impl SnoozePolicy {
    /// Snooze duration in milliseconds, or `None` for strict no-snooze.
    #[must_use]
    pub const fn duration_ms(self) -> Option<i64> {
        match self {
            Self::None => None,
            Self::OneMin => Some(60_000),
            Self::ThreeMin => Some(180_000),
            Self::FiveMin => Some(300_000),
            Self::TenMin => Some(600_000),
        }
    }

    /// Numeric code stored in SQLite.
    #[must_use]
    pub const fn to_i64(self) -> i64 {
        match self {
            Self::None => 0,
            Self::OneMin => 1,
            Self::ThreeMin => 2,
            Self::FiveMin => 3,
            Self::TenMin => 4,
        }
    }

    /// Parses SQLite numeric code.
    #[must_use]
    pub const fn from_i64(v: i64) -> Self {
        match v {
            0 => Self::None,
            1 => Self::OneMin,
            2 => Self::ThreeMin,
            4 => Self::TenMin,
            _ => Self::FiveMin,
        }
    }

    /// Parses a setting string (`"none"`, `"1m"`, `"3m"`, `"5m"`, `"10m"`).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" | "strict" | "0" => Self::None,
            "1m" | "1" => Self::OneMin,
            "3m" | "3" => Self::ThreeMin,
            "10m" | "10" => Self::TenMin,
            _ => Self::FiveMin,
        }
    }
}

/// Lifecycle phase of the singleton Focus session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusStatus {
    /// No active Focus session.
    Idle,
    /// Session is actively enforcing app/URL rules.
    Active,
    /// Session countdown and enforcement are paused.
    Paused,
    /// Session enforcement is temporarily paused until `snooze_until_ms`.
    Snoozed,
}

impl FocusStatus {
    /// Numeric code stored in SQLite (`1`=active, `2`=paused, `3`=snoozed).
    #[must_use]
    pub const fn to_i64(self) -> i64 {
        match self {
            Self::Idle => 0,
            Self::Active => 1,
            Self::Paused => 2,
            Self::Snoozed => 3,
        }
    }

    /// Parses SQLite numeric code.
    #[must_use]
    pub const fn from_i64(v: i64) -> Self {
        match v {
            1 => Self::Active,
            2 => Self::Paused,
            3 => Self::Snoozed,
            _ => Self::Idle,
        }
    }
}

/// An app terminated during Focus so it can be relaunched on completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreApp {
    /// Bundle ID on macOS or executable/AUMID on Windows.
    pub app_id: String,
    /// Optional executable or `.app` bundle path to relaunch.
    #[serde(default)]
    pub launch_path: String,
    /// Display name for UI diagnostics.
    #[serde(default)]
    pub name: String,
}

/// One reusable Focus category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusCategory {
    /// Stable identifier (slug or UUID).
    pub id: String,
    /// Human-readable category name.
    pub name: String,
    /// Block or Allow (whitelist) mode.
    pub mode: FocusMode,
    /// Target app identifiers (case-insensitive exact or suffix match).
    #[serde(default)]
    pub apps: Vec<String>,
    /// Target URL/domain patterns (for browser bridge readiness).
    #[serde(default)]
    pub urls: Vec<String>,
    /// Auto-enable Focus Dimmer when starting this category.
    #[serde(default)]
    pub pair_dimmer: bool,
    /// Auto-start Ambient Noise when starting this category.
    #[serde(default)]
    pub pair_ambient: bool,
    /// Auto-start Pomodoro when starting this category.
    #[serde(default)]
    pub pair_pomodoro: bool,
    /// Last updated timestamp in Unix ms.
    #[serde(default)]
    pub updated_at_ms: i64,
}

impl FocusCategory {
    /// Converts into a SQLite row.
    #[must_use]
    pub fn to_row(&self) -> FocusCategoryRow {
        FocusCategoryRow {
            id: self.id.clone(),
            name: self.name.clone(),
            mode: self.mode.to_i64(),
            apps_json: serde_json::to_string(&self.apps).unwrap_or_else(|_| "[]".to_owned()),
            urls_json: serde_json::to_string(&self.urls).unwrap_or_else(|_| "[]".to_owned()),
            pair_dimmer: self.pair_dimmer,
            pair_ambient: self.pair_ambient,
            pair_pomodoro: self.pair_pomodoro,
            updated_at: self.updated_at_ms,
        }
    }

    /// Reconstructs from a SQLite row.
    #[must_use]
    pub fn from_row(row: FocusCategoryRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            mode: FocusMode::from_i64(row.mode),
            apps: serde_json::from_str(&row.apps_json).unwrap_or_default(),
            urls: serde_json::from_str(&row.urls_json).unwrap_or_default(),
            pair_dimmer: row.pair_dimmer,
            pair_ambient: row.pair_ambient,
            pair_pomodoro: row.pair_pomodoro,
            updated_at_ms: row.updated_at,
        }
    }

    /// Cleans whitespace, drops blanks, and validates constraints.
    pub fn normalize(&mut self) -> Result<(), Error> {
        self.id = self.id.trim().to_owned();
        self.name = self.name.trim().to_owned();
        if self.name.is_empty() || self.name.len() > 80 || self.name.chars().any(char::is_control) {
            return Err(Error::InvalidArgument {
                what: "focus category name",
            });
        }
        if self.id.is_empty() {
            self.id = slugify(&self.name);
        }
        if self.id.len() > 64 || self.id.chars().any(char::is_control) {
            return Err(Error::InvalidArgument {
                what: "focus category id",
            });
        }
        self.apps = dedup_clean(&self.apps, 256);
        self.urls = dedup_clean(&self.urls, 256);
        Ok(())
    }
}

/// Active, paused, or snoozed Focus session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusSession {
    /// Current phase.
    pub status: FocusStatus,
    /// Category id (`"custom"` for ad-hoc sessions).
    pub category_id: String,
    /// Display name shown in Root Search and menu bar.
    pub category_name: String,
    /// Block or Allow mode.
    pub mode: FocusMode,
    /// Start timestamp (Unix ms).
    pub started_at_ms: i64,
    /// Scheduled end timestamp (Unix ms).
    pub ends_at_ms: i64,
    /// Pause timestamp (Unix ms, `0` if not paused).
    pub paused_at_ms: i64,
    /// Snooze expiry timestamp (Unix ms, `0` if not snoozed).
    pub snooze_until_ms: i64,
    /// Snooze policy governing this session.
    pub snooze_policy: SnoozePolicy,
    /// Target app identifiers.
    pub apps: Vec<String>,
    /// Target URL patterns.
    pub urls: Vec<String>,
    /// Apps terminated during this session for restore on completion.
    pub restore_apps: Vec<RestoreApp>,
    /// Focus Dimmer pairing state.
    pub pair_dimmer: bool,
    /// Ambient Noise pairing state.
    pub pair_ambient: bool,
    /// Pomodoro pairing state.
    pub pair_pomodoro: bool,
}

impl FocusSession {
    /// Converts into a SQLite row.
    #[must_use]
    pub fn to_row(&self) -> FocusSessionRow {
        FocusSessionRow {
            state: self.status.to_i64(),
            category_id: self.category_id.clone(),
            category_name: self.category_name.clone(),
            mode: self.mode.to_i64(),
            started_at: self.started_at_ms,
            ends_at: self.ends_at_ms,
            paused_at: self.paused_at_ms,
            snooze_until: self.snooze_until_ms,
            snooze_policy: self.snooze_policy.to_i64(),
            apps_json: serde_json::to_string(&self.apps).unwrap_or_else(|_| "[]".to_owned()),
            urls_json: serde_json::to_string(&self.urls).unwrap_or_else(|_| "[]".to_owned()),
            restore_apps_json: serde_json::to_string(&self.restore_apps)
                .unwrap_or_else(|_| "[]".to_owned()),
            pair_dimmer: self.pair_dimmer,
            pair_ambient: self.pair_ambient,
            pair_pomodoro: self.pair_pomodoro,
        }
    }

    /// Reconstructs from a SQLite row.
    #[must_use]
    pub fn from_row(row: FocusSessionRow) -> Self {
        Self {
            status: FocusStatus::from_i64(row.state),
            category_id: row.category_id,
            category_name: row.category_name,
            mode: FocusMode::from_i64(row.mode),
            started_at_ms: row.started_at,
            ends_at_ms: row.ends_at,
            paused_at_ms: row.paused_at,
            snooze_until_ms: row.snooze_until,
            snooze_policy: SnoozePolicy::from_i64(row.snooze_policy),
            apps: serde_json::from_str(&row.apps_json).unwrap_or_default(),
            urls: serde_json::from_str(&row.urls_json).unwrap_or_default(),
            restore_apps: serde_json::from_str(&row.restore_apps_json).unwrap_or_default(),
            pair_dimmer: row.pair_dimmer,
            pair_ambient: row.pair_ambient,
            pair_pomodoro: row.pair_pomodoro,
        }
    }

    /// Remaining seconds in the session at `now_ms`.
    #[must_use]
    pub fn remaining_seconds(&self, now_ms: i64) -> i64 {
        let anchor_ms = if self.status == FocusStatus::Paused && self.paused_at_ms > 0 {
            self.paused_at_ms
        } else {
            now_ms
        };
        let remaining_ms = (self.ends_at_ms - anchor_ms).max(0);
        (remaining_ms + 999) / 1000
    }

    /// Remaining snooze seconds if currently snoozed.
    #[must_use]
    pub fn snooze_remaining_seconds(&self, now_ms: i64) -> i64 {
        if self.status != FocusStatus::Snoozed {
            return 0;
        }
        let rem_ms = (self.snooze_until_ms - now_ms).max(0);
        (rem_ms + 999) / 1000
    }

    /// Advances snooze expiry or session completion when `now_ms` crosses deadlines.
    /// Returns `true` if the session expired completely and should be completed.
    pub fn tick(&mut self, now_ms: i64) -> bool {
        if self.status == FocusStatus::Snoozed && now_ms >= self.snooze_until_ms {
            self.status = FocusStatus::Active;
            self.snooze_until_ms = 0;
        }
        self.status != FocusStatus::Paused && now_ms >= self.ends_at_ms
    }

    /// True when `app_id` should be blocked right now under this session's mode & rules.
    /// Never blocks Flash itself or critical OS shells/system settings.
    #[must_use]
    pub fn should_block_app(&self, app_id: &str, now_ms: i64) -> bool {
        if self.status == FocusStatus::Idle || self.status == FocusStatus::Paused {
            return false;
        }
        if self.status == FocusStatus::Snoozed && now_ms < self.snooze_until_ms {
            return false;
        }
        if now_ms >= self.ends_at_ms {
            return false;
        }
        let trimmed = app_id.trim();
        if trimmed.is_empty() || is_protected_system_app(trimmed) {
            return false;
        }
        let matched = self.apps.iter().any(|rule| app_id_matches(trimmed, rule));
        match self.mode {
            FocusMode::Block => matched,
            FocusMode::Allow => !matched,
        }
    }

    /// Records a terminated app once (deduplicated case-insensitively by `app_id`).
    pub fn record_terminated(&mut self, entry: &RestoreApp) {
        let id = entry.app_id.trim();
        if id.is_empty() || is_protected_system_app(id) {
            return;
        }
        if !self
            .restore_apps
            .iter()
            .any(|e| e.app_id.eq_ignore_ascii_case(id))
        {
            self.restore_apps.push(RestoreApp {
                app_id: id.to_owned(),
                launch_path: entry.launch_path.trim().to_owned(),
                name: entry.name.trim().to_owned(),
            });
        }
    }

    /// Formats the Root Search status row title.
    #[must_use]
    pub fn status_title(&self, now_ms: i64) -> String {
        let rem = format_mm_ss(self.remaining_seconds(now_ms));
        match self.status {
            FocusStatus::Idle => "Focus".to_owned(),
            FocusStatus::Active => format!("Focus: {} — {rem}", self.category_name),
            FocusStatus::Paused => format!("Focus Paused: {} — {rem}", self.category_name),
            FocusStatus::Snoozed => {
                let s = format_mm_ss(self.snooze_remaining_seconds(now_ms));
                format!("Focus Snoozed ({s}): {}", self.category_name)
            }
        }
    }

    /// Formats the Root Search status row subtitle.
    #[must_use]
    pub fn status_subtitle(&self) -> String {
        let mode = match self.mode {
            FocusMode::Block => "Blocking",
            FocusMode::Allow => "Allowing only",
        };
        let n = self.apps.len();
        let noun = if n == 1 { "app" } else { "apps" };
        format!("{mode} {n} {noun}")
    }
}

/// Built-in starter categories seeded once when the user has zero categories saved.
#[must_use]
pub fn default_categories() -> Vec<FocusCategory> {
    vec![
        FocusCategory {
            id: "social-distractions".to_owned(),
            name: "Social & Distractions".to_owned(),
            mode: FocusMode::Block,
            apps: vec![
                "com.tinyspeck.slackmacgap".to_owned(),
                "com.hnc.Discord".to_owned(),
                "com.apple.MobileSMS".to_owned(),
                "ru.keepcoder.Telegram".to_owned(),
                "net.whatsapp.WhatsApp".to_owned(),
                "slack.exe".to_owned(),
                "discord.exe".to_owned(),
                "telegram.exe".to_owned(),
            ],
            urls: vec![
                "x.com".to_owned(),
                "twitter.com".to_owned(),
                "reddit.com".to_owned(),
                "youtube.com".to_owned(),
            ],
            pair_dimmer: true,
            pair_ambient: false,
            pair_pomodoro: false,
            updated_at_ms: 0,
        },
        FocusCategory {
            id: "deep-coding".to_owned(),
            name: "Deep Coding".to_owned(),
            mode: FocusMode::Allow,
            apps: vec![
                "com.apple.dt.Xcode".to_owned(),
                "com.microsoft.VSCode".to_owned(),
                "com.todesktop.230313mzl4w4u92".to_owned(),
                "dev.zed.Zed".to_owned(),
                "com.apple.Terminal".to_owned(),
                "com.googlecode.iterm2".to_owned(),
                "com.mitchellh.ghostty".to_owned(),
                "code.exe".to_owned(),
                "windowsterminal.exe".to_owned(),
                "wt.exe".to_owned(),
            ],
            urls: Vec::new(),
            pair_dimmer: true,
            pair_ambient: true,
            pair_pomodoro: false,
            updated_at_ms: 0,
        },
        FocusCategory {
            id: "writing".to_owned(),
            name: "Writing".to_owned(),
            mode: FocusMode::Allow,
            apps: vec![
                "com.apple.Notes".to_owned(),
                "com.apple.iWork.Pages".to_owned(),
                "md.obsidian".to_owned(),
                "obsidian.exe".to_owned(),
                "notepad.exe".to_owned(),
                "winword.exe".to_owned(),
            ],
            urls: Vec::new(),
            pair_dimmer: true,
            pair_ambient: false,
            pair_pomodoro: false,
            updated_at_ms: 0,
        },
    ]
}

/// JSON envelope for exporting and importing Focus categories.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoriesExportEnvelope {
    /// Schema version (`1`).
    pub version: u32,
    /// Exported categories.
    pub categories: Vec<FocusCategory>,
}

/// Serializes categories into pretty JSON.
pub fn export_categories_json(categories: &[FocusCategory]) -> Result<String, Error> {
    let envelope = CategoriesExportEnvelope {
        version: 1,
        categories: categories.to_vec(),
    };
    serde_json::to_string_pretty(&envelope).map_err(|_| Error::InvalidArgument {
        what: "focus categories export",
    })
}

/// Parses and validates categories from JSON (accepting either envelope `{version, categories}`
/// or a bare JSON array `[...]`).
pub fn import_categories_json(raw: &str) -> Result<Vec<FocusCategory>, Error> {
    let mut parsed: Vec<FocusCategory> =
        if let Ok(env) = serde_json::from_str::<CategoriesExportEnvelope>(raw) {
            if env.version != 1 {
                return Err(Error::InvalidArgument {
                    what: "focus categories version",
                });
            }
            env.categories
        } else if let Ok(list) = serde_json::from_str::<Vec<FocusCategory>>(raw) {
            list
        } else {
            return Err(Error::InvalidArgument {
                what: "focus categories json",
            });
        };
    if parsed.len() > 64 {
        return Err(Error::InvalidArgument {
            what: "too many focus categories (max 64)",
        });
    }
    for cat in &mut parsed {
        cat.normalize()?;
    }
    Ok(parsed)
}

/// Formats seconds as `MM:SS` or `H:MM:SS`.
#[must_use]
pub fn format_mm_ss(total_seconds: i64) -> String {
    let s = total_seconds.max(0);
    let hours = s / 3600;
    let mins = (s % 3600) / 60;
    let secs = s % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

/// Case-insensitive exact match or dot/path suffix match for bundle IDs and exe names.
#[must_use]
pub fn app_id_matches(app_id: &str, rule: &str) -> bool {
    let a = app_id.trim().to_ascii_lowercase();
    let r = rule.trim().to_ascii_lowercase();
    if a.is_empty() || r.is_empty() {
        return false;
    }
    if a == r {
        return true;
    }
    // Match exe basename (`C:\...\slack.exe` vs `slack.exe`) or bundle suffix.
    if let Some(prefix) = a.strip_suffix(&r) {
        return prefix.ends_with('.') || prefix.ends_with('\\') || prefix.ends_with('/');
    }
    false
}

/// OS shells and Flash itself are never blocked so Focus cannot lock the user out.
#[must_use]
pub fn is_protected_system_app(app_id: &str) -> bool {
    const PROTECTED: &[&str] = &[
        "app.flashlauncher.flash",
        "app.flashlauncher.flash.nightly",
        "flash.app.exe",
        "flash.exe",
        "com.apple.finder",
        "com.apple.systempreferences",
        "com.apple.systemsettings",
        "com.apple.loginwindow",
        "com.apple.dock",
        "com.apple.systemuiserver",
        "com.apple.controlcenter",
        "com.apple.notificationcenterui",
        "com.apple.securityagent",
        "explorer.exe",
        "shellexperiencehost.exe",
        "searchhost.exe",
        "startmenuexperiencehost.exe",
        "lockapp.exe",
        "taskmgr.exe",
        "systemsettings.exe",
    ];
    let lower = app_id.trim().to_ascii_lowercase();
    PROTECTED.iter().any(|p| app_id_matches(&lower, p))
}

fn dedup_clean(items: &[String], max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for raw in items {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 256 || trimmed.chars().any(char::is_control) {
            continue;
        }
        if !out
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
        {
            out.push(trimmed.to_owned());
            if out.len() >= max {
                break;
            }
        }
    }
    out
}

fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "focus-category".to_owned()
    } else {
        trimmed.chars().take(48).collect()
    }
}
