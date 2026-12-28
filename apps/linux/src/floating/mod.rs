//! Coordinator for the small floating utility windows:
//! Quick Checklist, World Clock Strip, and Floating Timer Pill.

pub mod checklist;
pub mod css;
pub mod timer;
pub mod world_clock;

use std::path::Path;

use gtk4::Application;
use gtk4::gdk;
use gtk4::prelude::*;

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatingKind {
    Checklist,
    WorldClock,
    Timer,
}

impl FloatingKind {
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "checklist" | "quick-checklist" => Some(Self::Checklist),
            "clock" | "world-clock" | "worldclock" => Some(Self::WorldClock),
            "timer" | "floating-timer" | "stopwatch" => Some(Self::Timer),
            _ => None,
        }
    }
}

/// Opens a small floating utility window as a normal window.
pub fn open(app: &Application, data_dir: &Path, kind: FloatingKind) {
    let res = match kind {
        FloatingKind::Checklist => {
            checklist::build_window(app, data_dir, None, false, None).map(|st| st.window.present())
        }
        FloatingKind::WorldClock => {
            world_clock::build_window(app, None, false, None).map(|st| st.window.present())
        }
        FloatingKind::Timer => timer::build_window(app, None, false).map(|st| st.window.present()),
    };
    if let Err(e) = res {
        eprintln!("flash-linux: failed to open floating window: {e}");
    }
}

/// Opens a small floating utility window inside a layer-shell host on `monitor_name` for checks.
pub fn run_host(
    app: &Application,
    data_dir: &Path,
    kind: FloatingKind,
    monitor_name: &str,
    dark_override: Option<bool>,
) -> Result<(), String> {
    if let Some(display) = gdk::Display::default() {
        let dark = dark_override
            .unwrap_or_else(|| crate::settings::portal::query_prefer_dark().unwrap_or(true));
        let blurred = theme::has_background_blur(&display);
        theme::install(&display, dark, blurred);
    }
    match kind {
        FloatingKind::Checklist => {
            let sample = vec![
                checklist::ChecklistItem {
                    id: "1".to_owned(),
                    text: "Review Linux notes and tasks PR".to_owned(),
                    done: true,
                },
                checklist::ChecklistItem {
                    id: "2".to_owned(),
                    text: "Verify D-Bus keyring tests on private bus".to_owned(),
                    done: true,
                },
                checklist::ChecklistItem {
                    id: "3".to_owned(),
                    text: "Measure calendar grid padding".to_owned(),
                    done: false,
                },
                checklist::ChecklistItem {
                    id: "4".to_owned(),
                    text: "Ship floating timer pill".to_owned(),
                    done: false,
                },
            ];
            let st =
                checklist::build_window(app, data_dir, Some(monitor_name), true, Some(sample))?;
            st.window.present();
            std::mem::forget(st);
        }
        FloatingKind::WorldClock => {
            let st = world_clock::build_window(app, Some(monitor_name), true, Some(1_796_985_720))?;
            st.window.present();
            std::mem::forget(st);
        }
        FloatingKind::Timer => {
            let st = timer::build_window(app, Some(monitor_name), true)?;
            st.window.present();
            std::mem::forget(st);
        }
    }
    Ok(())
}
