//! Small desktop tools (`tool.*` commands) mirroring the macOS FlashKit surfaces on Hyprland.
//! Every tool window cleans up its processes, timers, and overlays when closed or when Flash quits.

pub mod ambient_noise;
pub mod auto_theme;
pub mod battery_health;
pub mod break_curtain;
pub mod camera_mirror;
pub mod css;
pub mod cursor_spotlight;
pub mod display_inspector;
pub mod file_locksmith;
pub mod file_shelf;
pub mod game_mode_guard;
pub mod helpers;
pub mod monitor_brightness;
pub mod night_dim;
pub mod read_aloud;
pub mod settings;
pub mod teleprompter;
pub mod video_tools;
pub mod visual_switcher;

use std::rc::Rc;

use crate::actions::ActionOutcome;
use crate::panel::PanelApp;

pub use self::css::build_tools_css;

/// Per-`PanelApp` holder for active tool windows and zero-idle-cost overlay controllers.
#[derive(Default)]
pub struct ToolsState {
    pub display_inspector: Option<Rc<display_inspector::DisplayInspectorWindow>>,
    pub spotlight: cursor_spotlight::CursorSpotlightController,
    pub night_dim: night_dim::NightDimController,
    pub break_curtain: break_curtain::BreakCurtainController,
    pub teleprompter: Option<Rc<teleprompter::TeleprompterWindow>>,
    pub ambient_noise: Option<Rc<ambient_noise::AmbientNoiseWindow>>,
    pub read_aloud: Option<Rc<read_aloud::ReadAloudWindow>>,
    pub battery_health: Option<Rc<battery_health::BatteryHealthWindow>>,
    pub auto_theme: Option<Rc<auto_theme::AutoThemeWindow>>,
    pub monitor_brightness: Option<Rc<monitor_brightness::MonitorBrightnessWindow>>,
    pub file_locksmith: Option<Rc<file_locksmith::FileLocksmithWindow>>,
    pub video_tools: Option<Rc<video_tools::VideoToolsWindow>>,
    pub file_shelf: Option<Rc<file_shelf::FileShelfWindow>>,
    pub camera_mirror: Option<Rc<camera_mirror::CameraMirrorWindow>>,
    pub visual_switcher: Option<Rc<visual_switcher::VisualSwitcherWindow>>,
    pub game_mode: game_mode_guard::GameModeGuard,
}

impl ToolsState {
    pub fn close_file_locksmith(&mut self) {
        if let Some(w) = self.file_locksmith.take() {
            w.close();
        }
    }

    pub fn close_file_shelf(&mut self) {
        if let Some(w) = self.file_shelf.take() {
            w.close();
        }
    }

    pub fn close_camera_mirror(&mut self) {
        if let Some(w) = self.camera_mirror.take() {
            w.close();
        }
    }

    pub fn close_battery_health(&mut self) {
        if let Some(w) = self.battery_health.take() {
            w.close();
        }
    }

    pub fn close_auto_theme(&mut self) {
        if let Some(w) = self.auto_theme.take() {
            w.close();
        }
    }

    pub fn close_monitor_brightness(&mut self) {
        if let Some(w) = self.monitor_brightness.take() {
            w.close();
        }
    }

    pub fn close_visual_switcher(&mut self) {
        if let Some(w) = self.visual_switcher.take() {
            w.close();
        }
    }

    pub fn shutdown(&mut self) {
        self.spotlight.stop();
        self.night_dim.stop();
        self.break_curtain.stop();
        if let Some(w) = self.display_inspector.take() {
            w.close();
        }
        if let Some(w) = self.teleprompter.take() {
            w.close();
        }
        if let Some(w) = self.ambient_noise.take() {
            w.close();
        }
        if let Some(w) = self.read_aloud.take() {
            w.close();
        }
        self.close_battery_health();
        self.close_auto_theme();
        self.close_monitor_brightness();
        self.close_file_locksmith();
        if let Some(w) = self.video_tools.take() {
            w.close();
        }
        self.close_file_shelf();
        self.close_camera_mirror();
        self.close_visual_switcher();
    }
}

/// Maps a `tool.*` `FlashCommand` slug to an `ActionOutcome::OpenTool` variant, if owned here.
pub fn outcome_for_command(cmd: &str) -> Option<ActionOutcome> {
    match cmd {
        "display_inspector" | "cursor_spotlight" | "file_locksmith" | "video_tools"
        | "read_aloud" | "ambient_noise" | "battery_health" | "auto_theme" | "night_dim"
        | "monitor_brightness" | "file_shelf" | "camera_mirror" | "teleprompter"
        | "break_curtain" | "game_mode_guard" | "visual_switcher" => {
            Some(ActionOutcome::OpenTool(cmd.to_owned()))
        }
        _ => None,
    }
}

impl PanelApp {
    /// Handles `ActionOutcome::OpenTool`, returning `None` when consumed.
    pub(crate) fn handle_tool_outcome(&mut self, outcome: ActionOutcome) -> Option<ActionOutcome> {
        let ActionOutcome::OpenTool(slug) = outcome else {
            return Some(outcome);
        };
        let app = self.app.clone();
        let data_dir = self.data_dir.clone();
        match slug.as_str() {
            "display_inspector" => {
                self.hide();
                if let Some(old) = self.tools.display_inspector.take() {
                    old.close();
                }
                self.tools.display_inspector = Some(
                    display_inspector::DisplayInspectorWindow::open(&app, self.core.clone()),
                );
            }
            "cursor_spotlight" => {
                self.hide();
                let on = self.tools.spotlight.toggle(&app, &data_dir);
                self.set_status(if on {
                    "Cursor Spotlight enabled."
                } else {
                    "Cursor Spotlight disabled."
                });
            }
            "night_dim" => {
                self.hide();
                self.tools.night_dim.toggle(&app, &data_dir);
                self.set_status(&self.tools.night_dim.status_text());
            }
            "break_curtain" => {
                self.hide();
                self.tools
                    .break_curtain
                    .open(&app, break_curtain::BreakPreset::EyeRest20s);
            }
            "teleprompter" => {
                self.hide();
                if let Some(old) = self.tools.teleprompter.take() {
                    old.close();
                }
                self.tools.teleprompter = Some(teleprompter::TeleprompterWindow::open(&app));
            }
            "ambient_noise" => {
                self.hide();
                if let Some(old) = self.tools.ambient_noise.take() {
                    old.close();
                }
                self.tools.ambient_noise = Some(ambient_noise::AmbientNoiseWindow::open(&app));
            }
            "read_aloud" => {
                self.hide();
                if let Some(old) = self.tools.read_aloud.take() {
                    old.close();
                }
                self.tools.read_aloud = Some(read_aloud::ReadAloudWindow::open(&app, None));
            }
            "battery_health" => {
                self.hide();
                self.tools.close_battery_health();
                self.tools.battery_health =
                    Some(battery_health::BatteryHealthWindow::open(&app, &data_dir));
            }
            "auto_theme" => {
                self.hide();
                self.tools.close_auto_theme();
                self.tools.auto_theme = Some(auto_theme::AutoThemeWindow::open(&app, &data_dir));
            }
            "monitor_brightness" => {
                self.hide();
                self.tools.close_monitor_brightness();
                self.tools.monitor_brightness = Some(
                    monitor_brightness::MonitorBrightnessWindow::open(&app, &data_dir),
                );
            }
            "file_locksmith" => {
                self.hide();
                self.tools.close_file_locksmith();
                self.tools.file_locksmith = Some(file_locksmith::FileLocksmithWindow::open(&app));
            }
            "video_tools" => {
                self.hide();
                if let Some(old) = self.tools.video_tools.take() {
                    old.close();
                }
                self.tools.video_tools = Some(video_tools::VideoToolsWindow::open(&app));
            }
            "file_shelf" => {
                self.hide();
                self.tools.close_file_shelf();
                self.tools.file_shelf = Some(file_shelf::FileShelfWindow::open(&app));
            }
            "camera_mirror" => {
                self.hide();
                self.tools.close_camera_mirror();
                self.tools.camera_mirror = Some(camera_mirror::CameraMirrorWindow::open(&app));
            }
            "visual_switcher" => {
                self.hide();
                self.tools.close_visual_switcher();
                self.tools.visual_switcher =
                    Some(visual_switcher::VisualSwitcherWindow::open(&app));
            }
            "game_mode_guard" => {
                let on = self.tools.game_mode.toggle(&data_dir);
                self.set_status(if on {
                    "Game Mode Guard enabled."
                } else {
                    "Game Mode Guard disabled."
                });
            }
            other => {
                return Some(ActionOutcome::Status(format!(
                    "Command \"{other}\" is not available on Linux yet."
                )));
            }
        }
        None
    }
}
