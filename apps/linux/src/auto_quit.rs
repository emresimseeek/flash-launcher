//! Auto-Quit monitor matching `IdleAppMonitor.swift` using Hyprland focus events and a single
//! one-shot deadline timer (zero polling). Closes idle apps politely via `hypr_windows::close_window`.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use flash_core::Core;
use gtk4::glib;

use crate::hypr_windows::HyprClient;
use crate::settings::toml_frag;

const DEFAULT_IDLE_MINUTES: u64 = 30;
const MIN_IDLE_MINUTES: u64 = 1;
const MAX_IDLE_MINUTES: u64 = 1_440;
const SECS_PER_MINUTE: u64 = 60;

/// Desktop shells, bars, lock screens, notification daemons, and portals that Auto-Quit never closes.
const NEVER_QUIT_SHELL: &[&str] = &[
    "app.flashlauncher.flash",
    "flash",
    "flash-linux",
    "waybar",
    "swaync",
    "mako",
    "dunst",
    "ags",
    "quickshell",
    "eww",
    "rofi",
    "wofi",
    "fuzzel",
    "hyprpaper",
    "hyprlock",
    "hypridle",
    "hyprpolkitagent",
    "wlogout",
    "polkit",
    "polkit-gnome-authentication-agent-1",
    "org.kde.polkit-kde-authentication-agent-1",
    "xdg-desktop-portal",
    "nm-applet",
    "blueman-applet",
];

/// Parsed `[auto_quit]` settings matching macOS `AutoQuitSettings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoQuitSettings {
    pub enabled: bool,
    pub idle_minutes: u64,
    pub excluded_apps: HashSet<String>,
    pub app_timeouts: HashMap<String, u64>,
}

impl Default for AutoQuitSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            idle_minutes: DEFAULT_IDLE_MINUTES,
            excluded_apps: HashSet::new(),
            app_timeouts: HashMap::new(),
        }
    }
}

impl AutoQuitSettings {
    pub fn from_core(core: &Core) -> Self {
        let enabled = core
            .setting_get("auto_quit.enabled")
            .ok()
            .and_then(|r| toml_frag::decode_bool(&r))
            .unwrap_or(false);
        let idle_minutes = core
            .setting_get("auto_quit.idle_minutes")
            .ok()
            .and_then(|r| toml_frag::decode_int(&r))
            .map_or(DEFAULT_IDLE_MINUTES, |m| {
                m.clamp(MIN_IDLE_MINUTES as i64, MAX_IDLE_MINUTES as i64) as u64
            });
        let excluded_apps = core
            .setting_get("auto_quit.excluded_apps")
            .ok()
            .and_then(|r| toml_frag::decode_string_list(&r))
            .map(|list| {
                list.into_iter()
                    .map(|s| normalize_app_id(&s))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let app_timeouts = core
            .setting_get("auto_quit.app_timeouts")
            .ok()
            .and_then(|r| toml_frag::decode_string_map(&r))
            .map(|map| {
                map.into_iter()
                    .filter_map(|(k, v)| {
                        let id = normalize_app_id(&k);
                        let mins = v.trim().parse::<u64>().ok()?;
                        if id.is_empty() || mins == 0 {
                            return None;
                        }
                        Some((id, mins.clamp(MIN_IDLE_MINUTES, MAX_IDLE_MINUTES)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            enabled,
            idle_minutes,
            excluded_apps,
            app_timeouts,
        }
    }

    pub fn timeout_secs(&self, app_id: &str) -> u64 {
        let mins = self
            .app_timeouts
            .get(app_id)
            .copied()
            .unwrap_or(self.idle_minutes)
            .clamp(MIN_IDLE_MINUTES, MAX_IDLE_MINUTES);
        mins.saturating_mul(SECS_PER_MINUTE)
    }
}

/// One running application grouped from its mapped Hyprland windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppCandidate {
    pub app_id: String,
    pub raw_classes: Vec<String>,
    pub addresses: Vec<String>,
    pub pids: Vec<i32>,
    pub fullscreen: bool,
}

pub fn normalize_app_id(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

pub fn is_protected_app_id(app_id: &str) -> bool {
    if app_id.is_empty() {
        return true;
    }
    if NEVER_QUIT_SHELL.contains(&app_id)
        || app_id.starts_with("xdg-desktop-portal")
        || app_id.starts_with("org.freedesktop.portal")
    {
        return true;
    }
    crate::paste::is_terminal_class(app_id)
}

pub fn group_clients(clients: &[HyprClient]) -> Vec<AppCandidate> {
    let mut by_id: HashMap<String, AppCandidate> = HashMap::new();
    for c in clients {
        if !c.mapped {
            continue;
        }
        let primary = if !c.class.trim().is_empty() {
            c.class.trim()
        } else {
            c.initial_class.trim()
        };
        let app_id = normalize_app_id(primary);
        if app_id.is_empty() {
            continue;
        }
        let entry = by_id.entry(app_id.clone()).or_insert_with(|| AppCandidate {
            app_id,
            raw_classes: Vec::new(),
            addresses: Vec::new(),
            pids: Vec::new(),
            fullscreen: false,
        });
        for cls in [&c.class, &c.initial_class] {
            let norm = normalize_app_id(cls);
            if !norm.is_empty() && !entry.raw_classes.contains(&norm) {
                entry.raw_classes.push(norm);
            }
        }
        if !entry.addresses.contains(&c.address) {
            entry.addresses.push(c.address.clone());
        }
        if c.pid > 0 && !entry.pids.contains(&c.pid) {
            entry.pids.push(c.pid);
        }
        if c.fullscreen == 2 || c.fullscreen == 3 {
            entry.fullscreen = true;
        }
    }
    by_id.into_values().collect()
}

/// Pure Auto-Quit state machine driven by a monotonic clock in seconds (fakeable in unit tests).
#[derive(Debug, Default)]
pub struct AutoQuitState {
    pub settings: AutoQuitSettings,
    pub last_active: HashMap<String, u64>,
    pub focused_app: Option<String>,
}

impl AutoQuitState {
    pub fn apply_settings(&mut self, next: AutoQuitSettings) {
        let was_enabled = self.settings.enabled;
        self.settings = next;
        if self.settings.enabled && !was_enabled {
            self.last_active.clear();
        } else if !self.settings.enabled {
            self.last_active.clear();
            self.focused_app = None;
        }
    }

    pub fn on_active_window(&mut self, class: &str, now_secs: u64) {
        if !self.settings.enabled {
            return;
        }
        if let Some(prev) = self.focused_app.take() {
            self.last_active.insert(prev, now_secs);
        }
        let id = normalize_app_id(class);
        if !id.is_empty() {
            self.last_active.insert(id.clone(), now_secs);
            self.focused_app = Some(id);
        }
    }

    fn is_excluded(&self, app_id: &str, raw_classes: &[String]) -> bool {
        if self.settings.excluded_apps.contains(app_id) {
            return true;
        }
        raw_classes
            .iter()
            .any(|c| self.settings.excluded_apps.contains(c))
    }

    fn is_protected(&self, cand: &AppCandidate, own_pid: u32) -> bool {
        if own_pid > 0 && cand.pids.iter().any(|&p| p > 0 && p as u32 == own_pid) {
            return true;
        }
        if is_protected_app_id(&cand.app_id) {
            return true;
        }
        cand.raw_classes.iter().any(|c| is_protected_app_id(c))
    }

    fn is_playing_audio(
        cand: &AppCandidate,
        playing_pids: &HashSet<i32>,
        playing_names: &HashSet<String>,
    ) -> bool {
        if cand.pids.iter().any(|pid| playing_pids.contains(pid)) {
            return true;
        }
        if playing_names.contains(&cand.app_id) {
            return true;
        }
        cand.raw_classes.iter().any(|c| playing_names.contains(c))
    }

    /// Evaluates which window addresses should be asked to close politely at `now_secs`.
    /// Newly seen apps are seeded at `now_secs` and never closed in the same pass.
    pub fn evaluate(
        &mut self,
        candidates: &[AppCandidate],
        playing_pids: &HashSet<i32>,
        playing_names: &HashSet<String>,
        own_pid: u32,
        now_secs: u64,
    ) -> Vec<String> {
        if !self.settings.enabled {
            return Vec::new();
        }
        let running: HashSet<&str> = candidates.iter().map(|c| c.app_id.as_str()).collect();
        self.last_active
            .retain(|id, _| running.contains(id.as_str()));

        let mut to_close = Vec::new();
        for cand in candidates {
            if self.focused_app.as_deref() == Some(cand.app_id.as_str()) {
                self.last_active.insert(cand.app_id.clone(), now_secs);
                continue;
            }
            let Some(&seen) = self.last_active.get(&cand.app_id) else {
                // App started after the last pass: begin counting from now, never from zero.
                self.last_active.insert(cand.app_id.clone(), now_secs);
                continue;
            };
            if self.is_protected(cand, own_pid)
                || self.is_excluded(&cand.app_id, &cand.raw_classes)
                || cand.fullscreen
                || Self::is_playing_audio(cand, playing_pids, playing_names)
            {
                continue;
            }
            if now_secs >= seen && now_secs - seen >= self.settings.timeout_secs(&cand.app_id) {
                to_close.extend(cand.addresses.iter().cloned());
                // Restart the clock so an app with an unsaved-changes dialog gets a full timeout.
                self.last_active.insert(cand.app_id.clone(), now_secs);
            }
        }
        to_close
    }

    /// Returns delay until the earliest eligible app reaches its idle timeout, or `None` when
    /// disabled or no eligible app is tracked.
    pub fn next_deadline_delay(&self, now_secs: u64) -> Option<Duration> {
        if !self.settings.enabled {
            return None;
        }
        let mut min_wait: Option<u64> = None;
        for (id, &seen) in &self.last_active {
            if self.focused_app.as_deref() == Some(id.as_str())
                || is_protected_app_id(id)
                || self.settings.excluded_apps.contains(id)
            {
                continue;
            }
            let due = seen.saturating_add(self.settings.timeout_secs(id));
            let wait = due.saturating_sub(now_secs).max(1);
            min_wait = Some(min_wait.map_or(wait, |cur| cur.min(wait)));
        }
        min_wait.map(Duration::from_secs)
    }
}

/// GTK main-thread wrapper owning the single one-shot deadline timer (zero polling).
pub struct AutoQuitController {
    state: AutoQuitState,
    timer: Option<glib::SourceId>,
    in_flight: bool,
    origin: Instant,
}

impl AutoQuitController {
    pub fn new() -> Self {
        Self {
            state: AutoQuitState::default(),
            timer: None,
            in_flight: false,
            origin: Instant::now(),
        }
    }

    fn now_secs(&self) -> u64 {
        self.origin.elapsed().as_secs()
    }

    pub fn reload_settings(&mut self, core: &Core) {
        let next = AutoQuitSettings::from_core(core);
        let enabled = next.enabled;
        let was_enabled = self.state.settings.enabled;
        self.state.apply_settings(next);
        if !enabled {
            self.stop_timer();
            return;
        }
        if !was_enabled {
            self.request_check();
        } else {
            self.rearm_timer();
        }
    }

    pub fn on_active_window(&mut self, class: &str) {
        if !self.state.settings.enabled {
            return;
        }
        self.state.on_active_window(class, self.now_secs());
        self.rearm_timer();
    }

    pub fn stop(&mut self) {
        self.stop_timer();
        self.state.last_active.clear();
        self.state.focused_app = None;
    }

    fn stop_timer(&mut self) {
        if let Some(id) = self.timer.take() {
            id.remove();
        }
    }

    fn rearm_timer(&mut self) {
        self.stop_timer();
        let Some(delay) = self.state.next_deadline_delay(self.now_secs()) else {
            return;
        };
        let id = glib::timeout_add_local_once(delay, || {
            crate::panel::with_app_state(|st| {
                st.auto_quit.timer = None;
                st.auto_quit.request_check();
            });
        });
        self.timer = Some(id);
    }

    fn request_check(&mut self) {
        if !self.state.settings.enabled || self.in_flight {
            return;
        }
        self.in_flight = true;
        crate::panel::spawn_worker("flash-auto-quit", || {
            let clients = crate::hypr_windows::query_clients();
            let (playing_pids, playing_names) = crate::audio::backend::playing_audio_sources();
            glib::MainContext::default().invoke(move || {
                crate::panel::with_app_state(move |st| {
                    st.auto_quit
                        .finish_check(&clients, &playing_pids, &playing_names);
                });
            });
        });
    }

    fn finish_check(
        &mut self,
        clients: &[HyprClient],
        playing_pids: &HashSet<i32>,
        playing_names: &HashSet<String>,
    ) {
        self.in_flight = false;
        if !self.state.settings.enabled {
            return;
        }
        let candidates = group_clients(clients);
        let to_close = self.state.evaluate(
            &candidates,
            playing_pids,
            playing_names,
            std::process::id(),
            self.now_secs(),
        );
        self.rearm_timer();
        if !to_close.is_empty() {
            let count = to_close.len();
            crate::panel::spawn_worker("flash-auto-quit-close", move || {
                let mut closed = 0usize;
                for addr in to_close {
                    if let Err(err) = crate::hypr_windows::close_window(&addr) {
                        eprintln!("flash-linux: auto_quit could not close window: {err}");
                    } else {
                        closed += 1;
                    }
                }
                if closed > 0 {
                    eprintln!("flash-linux: auto_quit asked {closed}/{count} window(s) to close");
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(id: &str, addr: &str, pid: i32, fullscreen: bool) -> AppCandidate {
        AppCandidate {
            app_id: normalize_app_id(id),
            raw_classes: vec![normalize_app_id(id)],
            addresses: vec![addr.to_owned()],
            pids: vec![pid],
            fullscreen,
        }
    }

    fn enabled_settings(idle_minutes: u64) -> AutoQuitSettings {
        AutoQuitSettings {
            enabled: true,
            idle_minutes,
            excluded_apps: HashSet::new(),
            app_timeouts: HashMap::new(),
        }
    }

    #[test]
    fn disabled_closes_nothing_and_arms_no_timer() {
        let mut st = AutoQuitState::default();
        let apps = [cand("firefox", "0x1", 100, false)];
        assert!(
            st.evaluate(&apps, &HashSet::new(), &HashSet::new(), 1, 10_000)
                .is_empty()
        );
        assert_eq!(st.next_deadline_delay(10_000), None);
    }

    #[test]
    fn seeds_new_apps_and_closes_only_after_full_timeout() {
        let mut st = AutoQuitState::default();
        st.apply_settings(enabled_settings(30));
        let apps = [cand("firefox", "0x1", 100, false)];
        let empty_p = HashSet::new();
        let empty_n = HashSet::new();

        // First sighting starts clock at t=100; nothing closes.
        assert!(st.evaluate(&apps, &empty_p, &empty_n, 1, 100).is_empty());
        assert_eq!(st.next_deadline_delay(100), Some(Duration::from_secs(1800)));

        // Just before 30 min: still open.
        assert!(st.evaluate(&apps, &empty_p, &empty_n, 1, 1899).is_empty());

        // App started after the check is also seeded at t=1900, never closed immediately.
        let with_new = [
            cand("firefox", "0x1", 100, false),
            cand("gimp", "0x2", 200, false),
        ];
        assert_eq!(
            st.evaluate(&with_new, &empty_p, &empty_n, 1, 1900),
            vec!["0x1".to_owned()]
        );

        // Clock restarted for firefox (save-dialog protection): must wait another full timeout.
        assert!(
            st.evaluate(&with_new, &empty_p, &empty_n, 1, 3699)
                .is_empty()
        );
        assert_eq!(st.evaluate(&with_new, &empty_p, &empty_n, 1, 3700).len(), 2);
    }

    #[test]
    fn protects_focused_flash_terminals_shell_excluded_fullscreen_and_audio() {
        let mut settings = enabled_settings(10);
        settings.excluded_apps.insert("slack".to_owned());
        settings.app_timeouts.insert("notes".to_owned(), 2);

        let mut st = AutoQuitState::default();
        st.apply_settings(settings);
        let apps = [
            cand("focused-app", "0x1", 10, false),
            cand("app.flashlauncher.flash", "0x2", 20, false),
            cand("other-class", "0x3", 999, false),
            cand("kitty", "0x4", 40, false),
            cand("waybar", "0x5", 50, false),
            cand("Slack", "0x6", 60, false),
            cand("mpv", "0x7", 70, true),
            cand("spotify", "0x8", 80, false),
            cand("notes", "0x9", 90, false),
        ];
        let mut playing_pids = HashSet::new();
        playing_pids.insert(80);
        let playing_names = HashSet::new();

        st.on_active_window("focused-app", 0);
        assert!(
            st.evaluate(&apps, &playing_pids, &playing_names, 999, 0)
                .is_empty()
        );
        // Only "notes" has a 2-minute timeout; next deadline must be 120s.
        assert_eq!(st.next_deadline_delay(0), Some(Duration::from_secs(120)));

        // Advance well past 10 minutes: only "notes" should be asked to close.
        let closed = st.evaluate(&apps, &playing_pids, &playing_names, 999, 1_200);
        assert_eq!(closed, vec!["0x9".to_owned()]);
    }
}
