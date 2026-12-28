//! Quick Camera Mirror Pre-Meeting HUD (`CameraMirrorOverlay.swift`, `CameraMirrorModel.swift`).
//! Uses `ffmpeg -f v4l2` piped as raw RGBA frames into `gdk::MemoryTexture` — zero `unsafe`,
//! zero extra Rust dependencies, immediate process cleanup on close/quit.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Label, Orientation, Overlay,
    Picture, Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::panel::with_app_state;
use crate::tools::helpers::{find_program, missing_program_message};

/// `CameraMirrorMetrics.swift`.
const COMPACT_SIDE: i32 = 240;
const MEDIUM_SIDE: i32 = 320;
const WIDE_W: i32 = 400;
const WIDE_H: i32 = 260;
const SCREEN_MARGIN: i32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorSize {
    Compact,
    Medium,
    Wide,
}

impl MirrorSize {
    fn dims(self, circle: bool) -> (i32, i32) {
        let (w, h) = match self {
            Self::Compact => (COMPACT_SIDE, COMPACT_SIDE),
            Self::Medium => (MEDIUM_SIDE, MEDIUM_SIDE),
            Self::Wide => (WIDE_W, WIDE_H),
        };
        if circle {
            let s = w.min(h);
            (s, s)
        } else {
            (w, h)
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Compact => Self::Medium,
            Self::Medium => Self::Wide,
            Self::Wide => Self::Compact,
        }
    }
}

fn find_camera_device() -> Option<PathBuf> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir("/dev")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|s| s.starts_with("video"))
        })
        .collect();
    entries.sort();
    entries.into_iter().next()
}

struct CaptureHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

pub struct CameraMirrorWindow {
    window: Window,
    frame: GtkBox,
    picture: Picture,
    status_box: GtkBox,
    status_title: Label,
    status_sub: Label,
    mirrored: Arc<AtomicBool>,
    circle: Cell<bool>,
    ring_light: Cell<bool>,
    size: Cell<MirrorSize>,
    capture: RefCell<Option<CaptureHandle>>,
}

impl CameraMirrorWindow {
    pub fn open(app: &Application) -> Rc<Self> {
        let window = Window::builder()
            .application(app)
            .title("Camera Mirror")
            .decorated(false)
            .resizable(false)
            .css_classes(["flash-tool-window"])
            .build();
        window.init_layer_shell();
        window.set_layer(Layer::Top);
        window.set_namespace(Some("flash-camera-mirror"));
        window.set_keyboard_mode(KeyboardMode::OnDemand);
        window.set_anchor(Edge::Top, true);
        window.set_margin(Edge::Top, SCREEN_MARGIN);
        window.set_exclusive_zone(0);

        let overlay = Overlay::new();
        let frame = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .width_request(MEDIUM_SIDE)
            .height_request(MEDIUM_SIDE)
            .overflow(gtk4::Overflow::Hidden)
            .css_classes(["flash-tool-cam-frame"])
            .build();
        let picture = Picture::builder()
            .hexpand(true)
            .vexpand(true)
            .can_shrink(true)
            .build();
        let status_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8) // CameraMirrorMetrics.statusGap
            .halign(Align::Center)
            .valign(Align::Center)
            .margin_start(20)
            .margin_end(20)
            .build();
        let status_title = Label::builder()
            .label("No Camera Found")
            .css_classes(["flash-tool-title"])
            .build();
        let status_sub = Label::builder()
            .label("Connect a V4L2 webcam (/dev/video*) to preview locally.")
            .wrap(true)
            .justify(gtk4::Justification::Center)
            .css_classes(["flash-tool-subtitle"])
            .build();
        status_box.append(&status_title);
        status_box.append(&status_sub);

        let content_ov = Overlay::builder().hexpand(true).vexpand(true).build();
        content_ov.set_child(Some(&picture));
        content_ov.add_overlay(&status_box);
        frame.append(&content_ov);
        overlay.set_child(Some(&frame));

        let toolbar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6) // CameraMirrorMetrics.buttonGap
            .halign(Align::Center)
            .valign(Align::End)
            .margin_bottom(12) // CameraMirrorMetrics.toolbarMarginBottom
            .css_classes(["flash-tool-cam-toolbar", "flash-tool-shell"])
            .build();
        let mirror_btn = Button::builder()
            .label("\u{21C4}")
            .tooltip_text("Toggle Mirror")
            .css_classes(["flash-tool-btn", "icon", "active"])
            .build();
        let shape_btn = Button::builder()
            .label("\u{25EF}")
            .tooltip_text("Toggle Circle / Rounded")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        let size_btn = Button::builder()
            .label("\u{2922}")
            .tooltip_text("Cycle Size")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        let ring_btn = Button::builder()
            .label("\u{2600}")
            .tooltip_text("Toggle Ring Light")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        let close_btn = Button::builder()
            .label("\u{2715}")
            .tooltip_text("Close (Esc)")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        for b in [&mirror_btn, &shape_btn, &size_btn, &ring_btn, &close_btn] {
            toolbar.append(b);
        }
        overlay.add_overlay(&toolbar);
        window.set_child(Some(&overlay));

        let mirrored = Arc::new(AtomicBool::new(true));
        let st = Rc::new(Self {
            window: window.clone(),
            frame,
            picture,
            status_box,
            status_title,
            status_sub,
            mirrored,
            circle: Cell::new(false),
            ring_light: Cell::new(false),
            size: Cell::new(MirrorSize::Medium),
            capture: RefCell::new(None),
        });

        let m_btn = mirror_btn.clone();
        mirror_btn.connect_clicked(move |_| {
            let m_c = m_btn.clone();
            with_app_state(move |app_st| {
                if let Some(w) = app_st.tools.camera_mirror.as_ref() {
                    let next = !w.mirrored.load(Ordering::Acquire);
                    w.mirrored.store(next, Ordering::Release);
                    if next {
                        m_c.add_css_class("active");
                    } else {
                        m_c.remove_css_class("active");
                    }
                }
            });
        });

        shape_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.camera_mirror.as_ref() {
                    let next = !w.circle.get();
                    w.circle.set(next);
                    if next {
                        w.frame.add_css_class("circle");
                    } else {
                        w.frame.remove_css_class("circle");
                    }
                    w.apply_size();
                }
            });
        });

        size_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.camera_mirror.as_ref() {
                    w.size.set(w.size.get().next());
                    w.apply_size();
                }
            });
        });

        let r_btn = ring_btn.clone();
        ring_btn.connect_clicked(move |_| {
            let r_c = r_btn.clone();
            with_app_state(move |app_st| {
                if let Some(w) = app_st.tools.camera_mirror.as_ref() {
                    let next = !w.ring_light.get();
                    w.ring_light.set(next);
                    if next {
                        w.frame.add_css_class("ring-light");
                        r_c.add_css_class("active");
                    } else {
                        w.frame.remove_css_class("ring-light");
                        r_c.remove_css_class("active");
                    }
                }
            });
        });

        close_btn.connect_clicked(|_| {
            with_app_state(|app_st| app_st.tools.close_camera_mirror());
        });

        let key = EventControllerKey::new();
        key.connect_key_pressed(|_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                with_app_state(|app_st| app_st.tools.close_camera_mirror());
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        window.connect_close_request(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.camera_mirror.take() {
                    w.stop_capture();
                }
            });
            glib::Propagation::Proceed
        });

        window.present();
        st.start_capture();
        st
    }

    fn apply_size(&self) {
        let (w, h) = self.size.get().dims(self.circle.get());
        self.frame.set_width_request(w);
        self.frame.set_height_request(h);
        self.start_capture();
    }

    fn stop_capture(&self) {
        if let Some(mut c) = self.capture.borrow_mut().take() {
            c.stop();
        }
    }

    fn start_capture(&self) {
        self.stop_capture();
        let Some(dev) = find_camera_device() else {
            self.picture.set_paintable(Option::<&gdk::Paintable>::None);
            self.status_title.set_text("No Camera Found");
            self.status_sub
                .set_text("Connect a V4L2 webcam (/dev/video*) to preview locally.");
            self.status_box.set_visible(true);
            return;
        };
        if find_program("ffmpeg").is_none() {
            self.status_title.set_text("Camera Preview Unavailable");
            self.status_sub
                .set_text(&missing_program_message("Camera Mirror", "ffmpeg"));
            self.status_box.set_visible(true);
            return;
        }
        let (w, h) = self.size.get().dims(self.circle.get());
        self.status_box.set_visible(false);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let mirror_bg = Arc::clone(&self.mirrored);
        let thread = std::thread::Builder::new()
            .name("flash-cam-mirror".to_owned())
            .spawn(move || run_v4l2_stream(&dev, w, h, &stop_bg, &mirror_bg))
            .ok();
        *self.capture.borrow_mut() = Some(CaptureHandle { stop, thread });
    }

    pub fn close(&self) {
        self.stop_capture();
        self.window.close();
    }
}

fn run_v4l2_stream(
    dev: &std::path::Path,
    width: i32,
    height: i32,
    stop: &Arc<AtomicBool>,
    mirrored: &Arc<AtomicBool>,
) {
    let vf = format!(
        "scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height}"
    );
    let mut child: Child = match Command::new("ffmpeg")
        .args(["-loglevel", "error", "-f", "v4l2", "-i"])
        .arg(dev)
        .args(["-vf", &vf, "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => {
            show_camera_error("Could not open camera stream.");
            return;
        }
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    let stride = (width as usize) * 4;
    let frame_bytes = stride * (height as usize);
    let mut buf = vec![0u8; frame_bytes];
    let mut flipped = vec![0u8; frame_bytes];
    while !stop.load(Ordering::Acquire) {
        if stdout.read_exact(&mut buf).is_err() {
            if !stop.load(Ordering::Acquire) {
                show_camera_error("Camera stream ended or device is busy.");
            }
            break;
        }
        let pixels = if mirrored.load(Ordering::Acquire) {
            for y in 0..(height as usize) {
                let row_off = y * stride;
                for x in 0..(width as usize) {
                    let src = row_off + x * 4;
                    let dst = row_off + (width as usize - 1 - x) * 4;
                    flipped[dst..dst + 4].copy_from_slice(&buf[src..src + 4]);
                }
            }
            glib::Bytes::from(&flipped)
        } else {
            glib::Bytes::from(&buf)
        };
        glib::MainContext::default().invoke(move || {
            with_app_state(move |app_st| {
                if let Some(win) = app_st.tools.camera_mirror.as_ref() {
                    let tex = gdk::MemoryTexture::new(
                        width,
                        height,
                        gdk::MemoryFormat::R8g8b8a8,
                        &pixels,
                        stride,
                    );
                    win.picture.set_paintable(Some(&tex));
                }
            });
        });
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn show_camera_error(msg: &'static str) {
    glib::MainContext::default().invoke(move || {
        with_app_state(move |app_st| {
            if let Some(win) = app_st.tools.camera_mirror.as_ref() {
                win.status_title.set_text("Camera Unavailable");
                win.status_sub.set_text(msg);
                win.status_box.set_visible(true);
            }
        });
    });
}
