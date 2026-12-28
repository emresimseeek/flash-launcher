//! Selects the target monitor (Hyprland focused/pointer monitor) and computes responsive
//! panel geometry matching `PanelFrame.swift` and `ResponsiveWindowMetrics.swift`.

use gtk4::gdk;
use gtk4::prelude::*;

use crate::hyprland;
use crate::tokens;

/// `ResponsiveWindowMetrics.swift`: base responsive share and clamps of visible work area.
const BASE_WIDTH_RATIO: f64 = 0.42;
const BASE_MIN_WIDTH: f64 = 700.0;
const BASE_MAX_WIDTH: f64 = 960.0;
const BASE_HEIGHT_RATIO: f64 = 0.48;
const BASE_MIN_HEIGHT: f64 = 450.0;
const BASE_MAX_HEIGHT: f64 = 600.0;

/// `ResponsiveWindowMetrics.swift`: `[ui] window_size` multipliers.
const COMPACT_SCALE: f64 = 0.88;
const DEFAULT_SCALE: f64 = 1.0;
const LARGE_SCALE: f64 = 1.15;

/// `ResponsiveWindowMetrics.swift`: maximum share of visible work area any preset may occupy.
const MAX_WORK_AREA_FRACTION: f64 = 0.90;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSizePreset {
    Compact,
    Default,
    Large,
}

impl WindowSizePreset {
    /// Parses `[ui] window_size` (`FlashLauncherSize.resolve`), stripping TOML quotes if present.
    pub fn from_setting(raw: &str) -> Self {
        match raw.trim().trim_matches('"') {
            "compact" => Self::Compact,
            "large" => Self::Large,
            _ => Self::Default,
        }
    }

    pub fn scale_factor(self) -> f64 {
        match self {
            Self::Compact => COMPACT_SCALE,
            Self::Default => DEFAULT_SCALE,
            Self::Large => LARGE_SCALE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelGeometry {
    pub width: i32,
    pub height: i32,
    /// Output-local left offset from edge 0, centering within the usable work area.
    pub left: i32,
    /// Output-local top offset from edge 0, including top reserved bar inset.
    pub top: i32,
}

/// Ports `PanelFrame.swift` `responsiveBaseSize` + `responsivePresetSize` (`.default`) +
/// `responsivePanelFrame` using output-local coordinates (never global desktop coordinates).
pub fn panel_placement(
    out_width: i32,
    out_height: i32,
    reserved: [i32; 4],
    preset: WindowSizePreset,
) -> PanelGeometry {
    let [res_l, res_t, res_r, res_b] = reserved;
    let work_w = (out_width - res_l - res_r).max(1);
    let work_h = (out_height - res_t - res_b).max(1);
    let vw = f64::from(work_w);
    let vh = f64::from(work_h);
    let raw_w = (vw * BASE_WIDTH_RATIO).round();
    let raw_h = (vh * BASE_HEIGHT_RATIO).round();
    let clamped_w = raw_w.clamp(BASE_MIN_WIDTH, BASE_MAX_WIDTH);
    let clamped_h = raw_h.clamp(BASE_MIN_HEIGHT, BASE_MAX_HEIGHT);
    let scale = preset.scale_factor();
    let target_w = (clamped_w * scale).round();
    let target_h = (clamped_h * scale).round();

    let cap_w = (vw * MAX_WORK_AREA_FRACTION)
        .floor()
        .min((vw - 2.0 * tokens::space::L).max(0.0));
    let cap_h = (vh * MAX_WORK_AREA_FRACTION).floor();

    let width = target_w.min(cap_w).max(1.0) as i32;
    let height = target_h.min(cap_h).min(vh).floor().max(1.0) as i32;

    // Match AppKit y-up rounding in `PanelFrame.swift`:
    //   let top = (visible.maxY - visible.height * topOffsetShare).rounded()
    //   let bottom = max(top - tall, visible.minY)
    let top_from_bottom = (vh - vh * tokens::launcher::TOP_FRACTION).round() as i32;
    let bottom_in_work = (top_from_bottom - height).max(0);
    let top_in_work = (work_h - (bottom_in_work + height)).max(0);
    let top = (res_t + top_in_work).clamp(res_t, (out_height - res_b - height).max(res_t));

    // Match `PanelFrame.swift`: `let x = (visible.midX - effective.width / 2).rounded()`
    let mid_x = f64::from(res_l) + vw / 2.0;
    let left_raw = (mid_x - f64::from(width) / 2.0).round() as i32;
    let left = left_raw.clamp(res_l, (out_width - res_r - width).max(res_l));

    PanelGeometry {
        width,
        height,
        left,
        top,
    }
}

/// Computes panel size and usable-area-local top offset with zero reserved insets.
pub fn responsive_panel_geometry(
    work_width: i32,
    work_height: i32,
    preset: WindowSizePreset,
) -> PanelGeometry {
    panel_placement(work_width, work_height, [0, 0, 0, 0], preset)
}

#[derive(Debug, Clone)]
pub struct MonitorInfo {
    pub monitor: gdk::Monitor,
    pub out_width: i32,
    pub out_height: i32,
    pub reserved: [i32; 4],
    pub work_width: i32,
    pub work_height: i32,
}

/// `launcher.show_on` placement policy matching macOS `ShowOnPolicy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowOnPolicy {
    Mouse,
    ActiveWindow,
    Primary,
}

impl ShowOnPolicy {
    pub fn from_setting(raw: &str) -> Self {
        match raw.trim().trim_matches('"') {
            "active_window" => Self::ActiveWindow,
            "primary" => Self::Primary,
            _ => Self::Mouse,
        }
    }
}

/// Returns the requested monitor connector (error if unknown), or else the monitor selected by
/// `policy` in Hyprland, falling back to the focused or first GDK monitor.
pub fn resolve_monitor(
    display: &gdk::Display,
    override_connector: Option<&str>,
) -> Result<MonitorInfo, String> {
    resolve_monitor_with_policy(display, override_connector, ShowOnPolicy::Mouse)
}

pub fn resolve_monitor_with_policy(
    display: &gdk::Display,
    override_connector: Option<&str>,
    policy: ShowOnPolicy,
) -> Result<MonitorInfo, String> {
    let reserved = hyprland_reserved_map();
    let list = display.monitors();
    let count = list.n_items();

    if let Some(target) = override_connector {
        for i in 0..count {
            let Some(obj) = list.item(i) else {
                continue;
            };
            let Ok(monitor) = obj.downcast::<gdk::Monitor>() else {
                continue;
            };
            if monitor.connector().as_deref() == Some(target) {
                return Ok(build_monitor_info(&monitor, reserved.get(target)));
            }
        }
        return Err(format!("unknown monitor connector: {target}"));
    }

    let preferred = hyprland_connector_for_policy(policy);
    let mut first: Option<MonitorInfo> = None;
    for i in 0..count {
        let Some(obj) = list.item(i) else {
            continue;
        };
        let Ok(monitor) = obj.downcast::<gdk::Monitor>() else {
            continue;
        };
        let conn = monitor.connector();
        let info = build_monitor_info(&monitor, conn.as_deref().and_then(|c| reserved.get(c)));
        if let Some(ref name) = preferred
            && conn.as_deref() == Some(name.as_str())
        {
            return Ok(info);
        }
        if first.is_none() {
            first = Some(info);
        }
    }
    first.ok_or_else(|| "no monitors available".to_owned())
}

fn build_monitor_info(monitor: &gdk::Monitor, reserved: Option<&[i32; 4]>) -> MonitorInfo {
    let geom = monitor.geometry();
    let out_width = geom.width().max(1);
    let out_height = geom.height().max(1);
    let res = reserved.copied().unwrap_or([0, 0, 0, 0]);
    let work_width = (out_width - res[0] - res[2]).max(1);
    let work_height = (out_height - res[1] - res[3]).max(1);
    MonitorInfo {
        monitor: monitor.clone(),
        out_width,
        out_height,
        reserved: res,
        work_width,
        work_height,
    }
}

fn hyprland_reserved_map() -> std::collections::HashMap<String, [i32; 4]> {
    hyprland::query_monitors()
        .into_iter()
        .map(|m| (m.name, m.reserved))
        .collect()
}

fn hyprland_connector_for_policy(policy: ShowOnPolicy) -> Option<String> {
    let monitors = hyprland::query_monitors();
    if monitors.is_empty() {
        return None;
    }
    match policy {
        ShowOnPolicy::Mouse => {
            if let Some(pos) = hyprland::query_cursor_pos()
                && let Some(m) = monitors.iter().find(|m| {
                    let lw = m.width / m.scale.max(1);
                    let lh = m.height / m.scale.max(1);
                    pos.x >= m.x && pos.x < m.x + lw && pos.y >= m.y && pos.y < m.y + lh
                })
            {
                return Some(m.name.clone());
            }
        }
        ShowOnPolicy::ActiveWindow => {
            if let Some(win) = hyprland::query_active_window()
                && let Some(mon_id) = win.monitor
                && let Some(m) = monitors.iter().find(|m| m.id == mon_id)
            {
                return Some(m.name.clone());
            }
        }
        ShowOnPolicy::Primary => {
            if let Some(m) = monitors.iter().min_by_key(|m| m.id) {
                return Some(m.name.clone());
            }
        }
    }
    monitors.into_iter().find(|m| m.focused).map(|m| m.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_macos_responsive_geometry_on_both_monitors() {
        // Zero-reserved reference cases.
        assert_eq!(
            responsive_panel_geometry(2560, 1440, WindowSizePreset::Default),
            PanelGeometry {
                width: 960,
                height: 600,
                left: 800,
                top: 360,
            }
        );
        assert_eq!(
            responsive_panel_geometry(1920, 1080, WindowSizePreset::Default),
            PanelGeometry {
                width: 806,
                height: 518,
                left: 557,
                top: 270,
            }
        );
        assert_eq!(
            responsive_panel_geometry(1920, 997, WindowSizePreset::Default),
            PanelGeometry {
                width: 806,
                height: 479,
                left: 557,
                top: 249,
            }
        );
        assert_eq!(
            responsive_panel_geometry(2560, 1440, WindowSizePreset::Compact),
            PanelGeometry {
                width: 845,
                height: 528,
                left: 858,
                top: 360,
            }
        );
        assert_eq!(
            responsive_panel_geometry(2560, 1440, WindowSizePreset::Large),
            PanelGeometry {
                width: 1104,
                height: 690,
                left: 728,
                top: 360,
            }
        );

        // Real HDMI-A-1 layout (1920x1080, reserved [0, 28, 0, 55] -> usable 1920x997 from y=28).
        let hdmi = panel_placement(1920, 1080, [0, 28, 0, 55], WindowSizePreset::Default);
        assert_eq!(
            hdmi,
            PanelGeometry {
                width: 806,
                height: 479,
                left: 557,
                top: 277,
            }
        );
        assert_eq!(1920 - hdmi.left - hdmi.width, 557);

        // Real DP-1 layout (2560x1440, reserved [0, 28, 0, 63] -> usable 2560x1349 from y=28).
        let dp = panel_placement(2560, 1440, [0, 28, 0, 63], WindowSizePreset::Default);
        assert_eq!(
            dp,
            PanelGeometry {
                width: 960,
                height: 600,
                left: 800,
                top: 365,
            }
        );
        assert_eq!(2560 - dp.left - dp.width, 800);

        // Simulated monitor switch: DP-1 then HDMI-A-1 carries no state from DP-1.
        let after_switch = panel_placement(1920, 1080, [0, 28, 0, 55], WindowSizePreset::Default);
        assert_eq!(after_switch, hdmi);

        // Asymmetric left/right reserved areas: centered on usable width (1780), not output (1920).
        // mid_x = 120 + 1780 / 2 = 1010; width = round(1780 * 0.42) = 748; left = 1010 - 374 = 636.
        // usable height = 1080 - 40 - 60 = 980; height = round(980 * 0.48) = 470.
        // top_in_work = 980 - round(980 - 245) = 245; top = 40 + 245 = 285.
        let asym = panel_placement(1920, 1080, [120, 40, 20, 60], WindowSizePreset::Default);
        assert_eq!(
            asym,
            PanelGeometry {
                width: 748,
                height: 470,
                left: 636,
                top: 285,
            }
        );
        let usable_left_gap = asym.left - 120;
        let usable_right_gap = (1920 - 20) - (asym.left + asym.width);
        assert_eq!(usable_left_gap, usable_right_gap);
        assert_ne!(asym.left, 1920 - asym.left - asym.width);
    }
}
