//! Screen capture entry points (`capture.area|copy|window|screen|text`), `grim` runner,
//! Quick Capture overlay lifecycle, OCR, screenshots sync, and `PanelApp::handle_capture_outcome`.

pub mod draw;
pub mod model;
pub mod ocr;
pub mod overlay;
mod overlay_render;
pub mod screenshots;

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;

use crate::actions::ActionOutcome;
use crate::hypr_windows;
use crate::hyprland;
use crate::monitor;
use crate::overlays::color_loupe::ColorLoupeHandle;
use crate::overlays::pin_overlay::PinOverlayManager;
use crate::overlays::screen_draw::ScreenDrawHandle;
use crate::overlays::screen_ruler::ScreenRulerHandle;
use crate::panel::{PanelApp, show_status_from_worker, spawn_worker, with_app_state};
use crate::recorder::RecorderHandle;

const GRIM_TIMEOUT: Duration = Duration::from_secs(10);
const GRIM_MAX_BYTES: usize = 64 * 1024 * 1024;
const GRIM_POLL_INTERVAL: Duration = Duration::from_millis(20);
const HIDE_SETTLE_DELAY: Duration = Duration::from_millis(120);

/// Mode of an interactive screen capture session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    Area,
    Copy,
    Window,
    Screen,
    Text,
}

impl CaptureMode {
    pub fn from_program_key(key: &str) -> Option<Self> {
        match key {
            "capture:area" => Some(Self::Area),
            "capture:copy" => Some(Self::Copy),
            "capture:window" => Some(Self::Window),
            "capture:screen" => Some(Self::Screen),
            "capture:text" => Some(Self::Text),
            _ => None,
        }
    }
}

/// Holds live capture/overlay/recorder handles on `PanelApp` so app shutdown cleans up everything.
pub struct CaptureState {
    pub active_overlay: Option<overlay::QuickCaptureHandleGuard>,
    pub screen_draw: Option<ScreenDrawHandle>,
    pub screen_ruler: Option<ScreenRulerHandle>,
    pub color_loupe: Option<ColorLoupeHandle>,
    pub color_picker: Option<crate::overlays::color_loupe::ColorPickerHandle>,
    pub pins: PinOverlayManager,
    pub recorder: Option<RecorderHandle>,
}

impl CaptureState {
    pub fn new() -> Self {
        Self {
            active_overlay: None,
            screen_draw: None,
            screen_ruler: None,
            color_loupe: None,
            color_picker: None,
            pins: PinOverlayManager::new(),
            recorder: None,
        }
    }

    /// Stops any active recorder pipeline and closes all live overlay windows.
    pub fn shutdown(&mut self) {
        if let Some(ov) = self.active_overlay.take() {
            ov.close();
        }
        if let Some(draw) = self.screen_draw.take() {
            draw.close();
        }
        if let Some(ruler) = self.screen_ruler.take() {
            ruler.close();
        }
        if let Some(loupe) = self.color_loupe.take() {
            loupe.close();
        }
        if let Some(picker) = self.color_picker.take() {
            picker.close();
        }
        self.pins.close_all();
        if let Some(rec) = self.recorder.take() {
            rec.shutdown();
        }
    }
}

/// Captures PNG bytes for a single Wayland output (or full desktop if `output` is `None`).
pub fn capture_output_png(output: Option<&str>) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("grim");
    if let Some(name) = output
        && !name.is_empty()
    {
        cmd.args(["-o", name]);
    }
    cmd.args(["-t", "png", "-"]);
    run_grim_bounded(&mut cmd)
}

fn run_grim_bounded(cmd: &mut Command) -> Result<Vec<u8>, String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "Install grim to capture the screen on Wayland.".to_owned()
            } else {
                format!("Could not start grim: {e}")
            }
        })?;
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || -> Result<Vec<u8>, String> {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stdout {
            let mut chunk = [0u8; 32 * 1024];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        if buf.len().saturating_add(n) > GRIM_MAX_BYTES {
                            return Err("Screenshot exceeded the 64 MiB limit.".to_owned());
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(format!("Could not read grim output: {e}")),
                }
            }
        }
        Ok(buf)
    });

    let deadline = Instant::now() + GRIM_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = reader.join();
                    return Err("grim timed out while capturing the screen.".to_owned());
                }
                std::thread::sleep(GRIM_POLL_INTERVAL);
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(format!("grim wait failed: {e}"));
            }
        }
    };
    let bytes = reader
        .join()
        .map_err(|_| "grim reader thread failed.".to_owned())??;
    if !status.success() || bytes.is_empty() {
        return Err("grim failed to capture the screen.".to_owned());
    }
    Ok(bytes)
}

/// Resolved target monitor and its global Hyprland origin for mapping `j/clients`.
pub struct TargetMonitor {
    pub monitor: gdk::Monitor,
    pub connector: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Resolves the target monitor and its Hyprland global origin `(x, y)` for mapping `j/clients`.
pub fn resolve_target_monitor(
    override_connector: Option<&str>,
    policy: monitor::ShowOnPolicy,
) -> Result<TargetMonitor, String> {
    let display = gdk::Display::default().ok_or_else(|| "No display available.".to_owned())?;
    let info = monitor::resolve_monitor_with_policy(&display, override_connector, policy)?;
    let connector = info.monitor.connector().map(|s| s.to_string());
    let (ox, oy) = connector
        .as_deref()
        .and_then(|name| {
            hyprland::query_monitors()
                .into_iter()
                .find(|m| m.name == name)
        })
        .map_or((0, 0), |m| (m.x, m.y));
    Ok(TargetMonitor {
        monitor: info.monitor,
        connector,
        x: ox,
        y: oy,
        width: info.out_width,
        height: info.out_height,
    })
}

/// Collects mapped Hyprland window rectangles translated into monitor-local coordinates.
pub fn monitor_local_window_rects(
    mon_x: i32,
    mon_y: i32,
    mon_w: i32,
    mon_h: i32,
) -> Vec<draw::Rect> {
    let clients = hypr_windows::query_clients();
    let canvas = draw::Rect::new(0.0, 0.0, f64::from(mon_w), f64::from(mon_h));
    clients
        .into_iter()
        .filter(|c| c.mapped && !c.hidden && c.width > 0 && c.height > 0)
        .filter_map(|c| {
            let local = draw::Rect::new(
                f64::from(c.x - mon_x),
                f64::from(c.y - mon_y),
                f64::from(c.width),
                f64::from(c.height),
            );
            local.intersection(canvas)
        })
        .collect()
}

/// Opens a native GTK4 Save dialog for PNG bytes.
pub fn prompt_save_png(png: Vec<u8>) {
    let dialog = gtk4::FileDialog::builder()
        .title("Save Screenshot")
        .initial_name("flash-capture.png")
        .modal(true)
        .build();
    let filter = gtk4::FileFilter::new();
    filter.add_mime_type("image/png");
    filter.set_name(Some("PNG Image"));
    let filters = gio::ListStore::new::<gtk4::FileFilter>();
    filters.append(&filter);
    dialog.set_filters(Some(&filters));
    dialog.save(
        Option::<&gtk4::Window>::None,
        gio::Cancellable::NONE,
        move |res| {
            if let Ok(file) = res
                && let Some(path) = file.path()
            {
                match std::fs::write(&path, &png) {
                    Ok(()) => with_app_state(|st| st.set_status("Screenshot saved.")),
                    Err(e) => {
                        let msg = format!("Could not save screenshot: {e}");
                        with_app_state(move |st| st.set_status(&msg));
                    }
                }
            }
        },
    );
}

/// Copies PNG bytes from disk to the Wayland clipboard and optionally pastes them.
fn copy_image_file(path: &str, paste_after: bool) {
    let path_owned = path.to_owned();
    spawn_worker("flash-shot-read", move || {
        let bytes = match std::fs::read(&path_owned) {
            Ok(b) if !b.is_empty() => b,
            Ok(_) => {
                show_status_from_worker("Image file is empty.".to_owned());
                return;
            }
            Err(e) => {
                show_status_from_worker(format!("Could not read image: {e}"));
                return;
            }
        };
        glib::MainContext::default().invoke(move || {
            with_app_state(move |st| {
                st.copy_png_own(glib::Bytes::from_owned(bytes));
                if paste_after {
                    st.paste_into_previous_window();
                } else {
                    st.set_status("Screenshot copied to clipboard.");
                }
            });
        });
    });
}

impl PanelApp {
    /// Routes capture, OCR, color picker/loupe, screen draw, ruler, pin, and recorder outcomes.
    /// Returns `Some(outcome)` when not handled here.
    pub(crate) fn handle_capture_outcome(
        &mut self,
        outcome: ActionOutcome,
    ) -> Option<ActionOutcome> {
        match outcome {
            ActionOutcome::Capture(mode) => {
                self.start_capture_mode(mode);
                None
            }
            ActionOutcome::ScreenOcr => {
                self.start_capture_mode(CaptureMode::Text);
                None
            }
            ActionOutcome::LatestScreenshot(arg) => {
                let core = self.core.clone();
                let paste_after = arg == "paste";
                self.hide();
                spawn_worker(
                    "flash-shot-latest",
                    move || match screenshots::resolve_latest(&core, &arg) {
                        Ok(flash_core::Action::PasteImage(payload)) => {
                            let path = screenshots::path_from_image_payload(&payload);
                            copy_image_file(path, true);
                        }
                        Ok(flash_core::Action::CopyImage(payload)) => {
                            let path = screenshots::path_from_image_payload(&payload);
                            copy_image_file(path, paste_after);
                        }
                        Ok(flash_core::Action::ShowMessage(msg)) => show_status_from_worker(msg),
                        Ok(_) => show_status_from_worker("No screenshots found.".to_owned()),
                        Err(e) => show_status_from_worker(e),
                    },
                );
                None
            }
            ActionOutcome::PasteImage(payload) => {
                let path = screenshots::path_from_image_payload(&payload);
                copy_image_file(path, true);
                None
            }
            ActionOutcome::CopyImage(payload) => {
                let path = screenshots::path_from_image_payload(&payload);
                copy_image_file(path, false);
                None
            }
            ActionOutcome::PickColor => {
                self.start_color_picker(None);
                None
            }
            ActionOutcome::ColorLoupe => {
                self.hide();
                self.open_color_loupe();
                None
            }
            ActionOutcome::ScreenDraw => {
                self.hide();
                self.open_screen_draw();
                None
            }
            ActionOutcome::ScreenRuler => {
                self.hide();
                self.open_screen_ruler();
                None
            }
            ActionOutcome::PinOverlay => {
                self.hide();
                self.pin_clipboard_image();
                None
            }
            ActionOutcome::ScreenRecorder => {
                self.hide();
                self.open_screen_recorder();
                None
            }
            other => Some(other),
        }
    }

    pub(crate) fn start_capture_mode(&mut self, mode: CaptureMode) {
        self.hide();
        let override_conn = self.monitor_override.clone();
        let policy = self.show_on_policy();
        glib::timeout_add_local_once(HIDE_SETTLE_DELAY, move || {
            let Ok(target) = resolve_target_monitor(override_conn.as_deref(), policy) else {
                with_app_state(|st| st.set_status("No monitor available for capture."));
                return;
            };
            let window_rects = if mode == CaptureMode::Window {
                monitor_local_window_rects(target.x, target.y, target.width, target.height)
            } else {
                Vec::new()
            };
            let connector = target.connector;
            let conn_for_main = connector.clone();
            spawn_worker("flash-capture-grim", move || {
                match capture_output_png(connector.as_deref()) {
                    Ok(png) => {
                        glib::MainContext::default().invoke(move || {
                            let Ok(mon) = resolve_target_monitor(conn_for_main.as_deref(), policy)
                            else {
                                with_app_state(|st| st.set_status("Capture monitor disappeared."));
                                return;
                            };
                            match draw::decode_png_to_surface(&png) {
                                Ok((_, _, surface)) => {
                                    with_app_state(move |st| {
                                        if let Some(prev) = st.capture.active_overlay.take() {
                                            prev.close();
                                        }
                                        let guard = overlay::open_overlay(
                                            &st.app,
                                            &mon.monitor,
                                            mon.width,
                                            mon.height,
                                            mode,
                                            surface,
                                            window_rects,
                                        );
                                        st.capture.active_overlay = Some(guard);
                                    });
                                }
                                Err(e) => with_app_state(move |st| st.set_status(&e)),
                            }
                        });
                    }
                    Err(e) => show_status_from_worker(e),
                }
            });
        });
    }

    pub(crate) fn start_color_picker(
        &mut self,
        target: Option<crate::overlays::color_loupe::PickTarget>,
    ) {
        self.hide();
        let override_conn = self.monitor_override.clone();
        let policy = self.show_on_policy();
        glib::timeout_add_local_once(HIDE_SETTLE_DELAY, move || {
            let Ok(mon) = resolve_target_monitor(override_conn.as_deref(), policy) else {
                with_app_state(|st| st.set_status("No monitor available for color picking."));
                return;
            };
            let connector = mon.connector;
            let conn_for_main = connector.clone();
            spawn_worker("flash-color-grim", move || {
                match capture_output_png(connector.as_deref()) {
                    Ok(png) => {
                        glib::MainContext::default().invoke(move || {
                            let Ok(mon) = resolve_target_monitor(conn_for_main.as_deref(), policy)
                            else {
                                with_app_state(|st| st.set_status("Picker monitor disappeared."));
                                return;
                            };
                            match draw::decode_png_to_surface(&png) {
                                Ok((_, _, surface)) => {
                                    with_app_state(move |st| {
                                        if let Some(prev) = st.capture.color_picker.take() {
                                            prev.close();
                                        }
                                        let handle = crate::overlays::color_loupe::open_picker(
                                            &st.app,
                                            &mon.monitor,
                                            mon.width,
                                            mon.height,
                                            surface,
                                            target,
                                        );
                                        st.capture.color_picker = Some(handle);
                                    });
                                }
                                Err(e) => with_app_state(move |st| st.set_status(&e)),
                            }
                        });
                    }
                    Err(e) => show_status_from_worker(e),
                }
            });
        });
    }

    pub(crate) fn open_screen_draw(&mut self) {
        let override_conn = self.monitor_override.clone();
        let policy = self.show_on_policy();
        let Ok(mon) = resolve_target_monitor(override_conn.as_deref(), policy) else {
            self.set_status("No monitor available for Screen Draw.");
            return;
        };
        if let Some(prev) = self.capture.screen_draw.take() {
            prev.close();
        }
        self.capture.screen_draw = Some(crate::overlays::screen_draw::open(
            &self.app,
            &mon.monitor,
            mon.width,
            mon.height,
        ));
    }

    pub(crate) fn open_screen_ruler(&mut self) {
        let override_conn = self.monitor_override.clone();
        let policy = self.show_on_policy();
        let Ok(mon) = resolve_target_monitor(override_conn.as_deref(), policy) else {
            self.set_status("No monitor available for Screen Ruler.");
            return;
        };
        if let Some(prev) = self.capture.screen_ruler.take() {
            prev.close();
        }
        self.capture.screen_ruler = Some(crate::overlays::screen_ruler::open(
            &self.app,
            &mon.monitor,
            mon.width,
            mon.height,
        ));
    }

    pub(crate) fn open_color_loupe(&mut self) {
        if let Some(ref handle) = self.capture.color_loupe {
            handle.present();
            return;
        }
        self.capture.color_loupe = Some(crate::overlays::color_loupe::open_loupe(&self.app));
    }

    pub(crate) fn pin_clipboard_image(&mut self) {
        let Some(display) = gdk::Display::default() else {
            self.set_status("No display available.");
            return;
        };
        let app = self.app.clone();
        display
            .clipboard()
            .read_texture_async(gio::Cancellable::NONE, move |res| match res {
                Ok(Some(tex)) => match draw::texture_to_surface(&tex) {
                    Ok((_, _, surface)) => match draw::encode_surface_png(&surface) {
                        Ok(png) => {
                            with_app_state(move |st| {
                                if let Err(e) = st.capture.pins.pin_png_bytes(&app, &png) {
                                    st.set_status(&e);
                                } else {
                                    st.set_status("Pinned clipboard image to screen.");
                                }
                            });
                        }
                        Err(err) => show_status_from_worker(err),
                    },
                    Err(e) => show_status_from_worker(e),
                },
                _ => show_status_from_worker("Copy an image to the clipboard first.".to_owned()),
            });
    }

    pub(crate) fn open_screen_recorder(&mut self) {
        if let Some(ref handle) = self.capture.recorder {
            handle.present();
            return;
        }
        self.capture.recorder = Some(crate::recorder::open(&self.app));
    }
}
