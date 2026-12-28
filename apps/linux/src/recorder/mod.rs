//! Screen Recorder HUD window and state machine using `org.freedesktop.portal.ScreenCast`
//! + `gst-launch-1.0` + `ffmpeg`. Constants match `ScreenRecorderMetrics.swift`.

pub mod pipeline;
pub mod portal;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation, Window};

use self::pipeline::{ActivePipeline, RecorderFormat, RecorderRegion};
use crate::panel::{spawn_worker, with_app_state};

/// `ScreenRecorderMetrics.swift`: panel dimensions and countdown.
pub const PANEL_WIDTH: i32 = 556;
pub const PANEL_HEIGHT: i32 = 464;
pub const COUNTDOWN_SECONDS: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecorderState {
    Idle,
    Countdown(u32),
    Starting,
    Recording(u32),
    Encoding,
    Saved,
    Error,
}

struct RecorderUi {
    window: Window,
    state: RecorderState,
    format: RecorderFormat,
    region: RecorderRegion,
    fps: u32,
    max_duration_secs: u64,
    countdown_enabled: bool,
    saved_path: Option<PathBuf>,
    saved_bytes: u64,
    status_text: String,
    active: Option<ActivePipeline>,
    timer: Option<glib::SourceId>,
    state_pill: Label,
    format_btns: Vec<(RecorderFormat, Button)>,
    region_btns: Vec<(RecorderRegion, Button)>,
    fps_btns: Vec<(u32, Button)>,
    dur_btns: Vec<(u64, Button)>,
    countdown_btn: Button,
    primary_btn: Button,
    reveal_btn: Button,
    copy_btn: Button,
    footer_label: Label,
}

impl RecorderUi {
    fn render(&self) {
        self.state_pill.remove_css_class("recording");
        self.state_pill.remove_css_class("warn");
        self.state_pill.remove_css_class("saved");
        match self.state {
            RecorderState::Idle => self.state_pill.set_text("Ready"),
            RecorderState::Countdown(s) => {
                self.state_pill.set_text(&format!("In {s}s"));
                self.state_pill.add_css_class("warn");
            }
            RecorderState::Starting => {
                self.state_pill.set_text("Waiting\u{2026}");
                self.state_pill.add_css_class("warn");
            }
            RecorderState::Recording(secs) => {
                self.state_pill
                    .set_text(&format!("REC {:02}:{:02}", secs / 60, secs % 60));
                self.state_pill.add_css_class("recording");
            }
            RecorderState::Encoding => {
                self.state_pill.set_text("Encoding");
                self.state_pill.add_css_class("warn");
            }
            RecorderState::Saved => {
                self.state_pill.set_text("Saved");
                self.state_pill.add_css_class("saved");
            }
            RecorderState::Error => {
                self.state_pill.set_text("Error");
                self.state_pill.add_css_class("recording");
            }
        }

        let busy = matches!(
            self.state,
            RecorderState::Countdown(_)
                | RecorderState::Starting
                | RecorderState::Recording(_)
                | RecorderState::Encoding
        );
        for (fmt, btn) in &self.format_btns {
            btn.set_sensitive(!busy);
            toggle_active(btn, *fmt == self.format);
        }
        for (reg, btn) in &self.region_btns {
            btn.set_sensitive(!busy);
            toggle_active(btn, *reg == self.region);
        }
        for (fps, btn) in &self.fps_btns {
            btn.set_sensitive(!busy);
            toggle_active(btn, *fps == self.fps);
        }
        for (dur, btn) in &self.dur_btns {
            btn.set_sensitive(!busy);
            toggle_active(btn, *dur == self.max_duration_secs);
        }
        self.countdown_btn.set_sensitive(!busy);
        self.countdown_btn.set_label(if self.countdown_enabled {
            "3s Countdown: On"
        } else {
            "3s Countdown: Off"
        });

        let was_waiting = !self.primary_btn.is_sensitive();
        self.primary_btn.remove_css_class("recording");
        self.primary_btn.remove_css_class("primary");
        match self.state {
            RecorderState::Recording(_) => {
                self.primary_btn.set_label("Stop Recording");
                self.primary_btn.set_sensitive(true);
                self.primary_btn.add_css_class("recording");
            }
            RecorderState::Countdown(_) => {
                self.primary_btn.set_label("Cancel Countdown");
                self.primary_btn.set_sensitive(true);
                self.primary_btn.add_css_class("recording");
            }
            RecorderState::Starting => {
                self.primary_btn.set_label("Starting Portal\u{2026}");
                self.primary_btn.set_sensitive(false);
            }
            RecorderState::Encoding => {
                self.primary_btn.set_label("Finalizing File\u{2026}");
                self.primary_btn.set_sensitive(false);
            }
            _ => {
                self.primary_btn.set_label("Start Recording");
                self.primary_btn.set_sensitive(true);
                self.primary_btn.add_css_class("primary");
            }
        }

        // GTK drops the focus of a button that turns insensitive; the keyboard needs it to stop.
        if was_waiting && self.primary_btn.is_sensitive() {
            self.primary_btn.grab_focus();
        }

        let has_saved = self.saved_path.is_some();
        self.reveal_btn.set_sensitive(has_saved && !busy);
        self.copy_btn.set_sensitive(has_saved && !busy);
        self.footer_label.set_text(&self.status_text);
    }

    fn cancel_timer(&mut self) {
        if let Some(id) = self.timer.take() {
            id.remove();
        }
    }
}

fn toggle_active(btn: &Button, active: bool) {
    if active {
        btn.add_css_class("active");
    } else {
        btn.remove_css_class("active");
    }
}

#[derive(Clone)]
pub struct RecorderHandle {
    ui: Rc<RefCell<RecorderUi>>,
}

impl RecorderHandle {
    pub fn present(&self) {
        self.ui.borrow().window.present();
    }

    pub fn shutdown(&self) {
        let active = {
            let mut ui = self.ui.borrow_mut();
            ui.cancel_timer();
            ui.window.close();
            ui.active.take()
        };
        if let Some(pipe) = active {
            pipe.stop_and_wait();
        }
    }
}

/// Opens the floating Space Black Matte Screen Recorder window.
pub fn open(app: &gtk4::Application) -> RecorderHandle {
    let window = Window::builder()
        .application(app)
        .title("Screen Recorder")
        .default_width(PANEL_WIDTH)
        .default_height(PANEL_HEIGHT)
        .resizable(false)
        .css_classes(["flash-loupe-window"])
        .build();

    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(12)
        .css_classes(["flash-recorder-panel"])
        .build();

    // Header
    let header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .build();
    let title = Label::builder()
        .label("Screen Recorder")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-recorder-title"])
        .build();
    let state_pill = Label::builder()
        .label("Ready")
        .css_classes(["flash-recorder-pill"])
        .build();
    let close_btn = Button::builder()
        .label("\u{2715}")
        .css_classes(["flash-draw-btn"])
        .build();
    header.append(&title);
    header.append(&state_pill);
    header.append(&close_btn);
    root.append(&header);

    // Format
    root.append(&section_label("Output Format"));
    let fmt_row = option_row();
    let mut format_btns = Vec::new();
    for fmt in [RecorderFormat::Mp4, RecorderFormat::Gif] {
        let btn = Button::builder()
            .label(fmt.label())
            .css_classes(["flash-draw-btn"])
            .build();
        fmt_row.append(&btn);
        format_btns.push((fmt, btn));
    }
    root.append(&fmt_row);

    // Region
    root.append(&section_label("Capture Region"));
    let reg_row = option_row();
    let mut region_btns = Vec::new();
    for reg in [
        RecorderRegion::FullStream,
        RecorderRegion::Center960x540,
        RecorderRegion::Center640x480,
    ] {
        let btn = Button::builder()
            .label(reg.title())
            .css_classes(["flash-draw-btn"])
            .build();
        reg_row.append(&btn);
        region_btns.push((reg, btn));
    }
    root.append(&reg_row);

    // FPS
    root.append(&section_label("Frame Rate"));
    let fps_row = option_row();
    let mut fps_btns = Vec::new();
    for fps in [5u32, 10, 15, 30] {
        let btn = Button::builder()
            .label(format!("{fps} fps"))
            .css_classes(["flash-draw-btn"])
            .build();
        fps_row.append(&btn);
        fps_btns.push((fps, btn));
    }
    root.append(&fps_row);

    // Duration
    root.append(&section_label("Max Duration"));
    let dur_row = option_row();
    let mut dur_btns = Vec::new();
    for dur in [15u64, 30, 60] {
        let btn = Button::builder()
            .label(format!("{dur}s"))
            .css_classes(["flash-draw-btn"])
            .build();
        dur_row.append(&btn);
        dur_btns.push((dur, btn));
    }
    root.append(&dur_row);

    let countdown_btn = Button::builder()
        .label("3s Countdown: On")
        .halign(Align::Start)
        .css_classes(["flash-draw-btn"])
        .build();
    root.append(&countdown_btn);

    let primary_btn = Button::builder()
        .label("Start Recording")
        .hexpand(true)
        .css_classes(["flash-draw-btn", "primary"])
        .build();
    root.append(&primary_btn);

    let post_row = option_row();
    let reveal_btn = Button::builder()
        .label("Reveal File")
        .css_classes(["flash-draw-btn"])
        .build();
    let copy_btn = Button::builder()
        .label("Copy Path")
        .css_classes(["flash-draw-btn"])
        .build();
    post_row.append(&reveal_btn);
    post_row.append(&copy_btn);
    root.append(&post_row);

    let footer_label = Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(["flash-recorder-footer"])
        .build();
    root.append(&footer_label);

    window.set_child(Some(&root));

    let ui = Rc::new(RefCell::new(RecorderUi {
        window: window.clone(),
        state: RecorderState::Idle,
        format: RecorderFormat::Mp4,
        region: RecorderRegion::FullStream,
        fps: 15,
        max_duration_secs: 30,
        countdown_enabled: true,
        saved_path: None,
        saved_bytes: 0,
        status_text: "Uses the Wayland ScreenCast portal with GStreamer and ffmpeg.".to_owned(),
        active: None,
        timer: None,
        state_pill,
        format_btns: format_btns.clone(),
        region_btns: region_btns.clone(),
        fps_btns: fps_btns.clone(),
        dur_btns: dur_btns.clone(),
        countdown_btn: countdown_btn.clone(),
        primary_btn: primary_btn.clone(),
        reveal_btn: reveal_btn.clone(),
        copy_btn: copy_btn.clone(),
        footer_label,
    }));

    for (fmt, btn) in format_btns {
        let u = Rc::clone(&ui);
        btn.connect_clicked(move |_| {
            let mut st = u.borrow_mut();
            st.format = fmt;
            st.render();
        });
    }
    for (reg, btn) in region_btns {
        let u = Rc::clone(&ui);
        btn.connect_clicked(move |_| {
            let mut st = u.borrow_mut();
            st.region = reg;
            st.render();
        });
    }
    for (fps, btn) in fps_btns {
        let u = Rc::clone(&ui);
        btn.connect_clicked(move |_| {
            let mut st = u.borrow_mut();
            st.fps = fps;
            st.render();
        });
    }
    for (dur, btn) in dur_btns {
        let u = Rc::clone(&ui);
        btn.connect_clicked(move |_| {
            let mut st = u.borrow_mut();
            st.max_duration_secs = dur;
            st.render();
        });
    }
    {
        let u = Rc::clone(&ui);
        countdown_btn.connect_clicked(move |_| {
            let mut st = u.borrow_mut();
            st.countdown_enabled = !st.countdown_enabled;
            st.render();
        });
    }
    {
        let u = Rc::clone(&ui);
        primary_btn.connect_clicked(move |_| on_primary_clicked(&u));
    }
    {
        let u = Rc::clone(&ui);
        reveal_btn.connect_clicked(move |_| {
            if let Some(ref path) = u.borrow().saved_path {
                let _ = crate::files_hub::reveal_in_file_manager(&path.to_string_lossy());
            }
        });
    }
    {
        let u = Rc::clone(&ui);
        copy_btn.connect_clicked(move |_| {
            if let Some(ref path) = u.borrow().saved_path {
                let text = path.to_string_lossy().into_owned();
                with_app_state(move |app| {
                    app.copy_text_own(&text);
                    app.set_status("Copied recording path.");
                });
            }
        });
    }
    {
        let win = window.clone();
        close_btn.connect_clicked(move |_| win.close());
    }

    {
        let u = Rc::clone(&ui);
        window.connect_close_request(move |_| {
            let active = {
                let mut st = u.borrow_mut();
                st.cancel_timer();
                st.active.take()
            };
            if let Some(pipe) = active {
                spawn_worker("flash-rec-stop", move || pipe.stop_and_wait());
            }
            with_app_state(|app| {
                app.capture.recorder = None;
            });
            glib::Propagation::Proceed
        });
    }

    ui.borrow().render();
    window.present();
    RecorderHandle { ui }
}

fn on_primary_clicked(ui: &Rc<RefCell<RecorderUi>>) {
    let cur_state = ui.borrow().state;
    match cur_state {
        RecorderState::Countdown(_) => {
            let mut st = ui.borrow_mut();
            st.cancel_timer();
            st.state = RecorderState::Idle;
            st.status_text = "Recording cancelled.".to_owned();
            st.render();
        }
        RecorderState::Recording(_) => {
            let pipe_ref = {
                let mut st = ui.borrow_mut();
                st.cancel_timer();
                st.state = RecorderState::Encoding;
                st.status_text = "Finalizing recording file\u{2026}".to_owned();
                st.render();
                st.active.take()
            };
            if let Some(pipe) = pipe_ref {
                spawn_worker("flash-rec-finish", move || {
                    pipe.stop_and_wait();
                });
            }
        }
        RecorderState::Idle | RecorderState::Saved | RecorderState::Error => {
            if let Err(msg) = pipeline::check_dependencies() {
                let mut st = ui.borrow_mut();
                st.state = RecorderState::Error;
                st.status_text = msg;
                st.render();
                return;
            }
            let use_countdown = ui.borrow().countdown_enabled;
            if use_countdown {
                {
                    let mut st = ui.borrow_mut();
                    st.state = RecorderState::Countdown(COUNTDOWN_SECONDS);
                    st.status_text = "Get ready\u{2026}".to_owned();
                    st.render();
                }
                let u = Rc::clone(ui);
                let id = glib::timeout_add_local(Duration::from_secs(1), move || {
                    let next = {
                        let mut st = u.borrow_mut();
                        match st.state {
                            RecorderState::Countdown(n) if n > 1 => {
                                st.state = RecorderState::Countdown(n - 1);
                                st.render();
                                None
                            }
                            RecorderState::Countdown(_) => {
                                st.timer = None;
                                Some(())
                            }
                            _ => {
                                st.timer = None;
                                return glib::ControlFlow::Break;
                            }
                        }
                    };
                    if next.is_some() {
                        begin_portal_capture(&u);
                        return glib::ControlFlow::Break;
                    }
                    glib::ControlFlow::Continue
                });
                ui.borrow_mut().timer = Some(id);
            } else {
                begin_portal_capture(ui);
            }
        }
        RecorderState::Starting | RecorderState::Encoding => {}
    }
}

fn begin_portal_capture(ui: &Rc<RefCell<RecorderUi>>) {
    let (format, region, fps, max_secs) = {
        let mut st = ui.borrow_mut();
        st.state = RecorderState::Starting;
        st.status_text = "Choose a screen or window in the portal dialog\u{2026}".to_owned();
        st.render();
        (st.format, st.region, st.fps, st.max_duration_secs)
    };
    spawn_worker("flash-rec-portal", move || {
        let output_path = match pipeline::allocate_output_path(format) {
            Ok(p) => p,
            Err(err) => {
                post_recorder_error(err);
                return;
            }
        };
        let stream = match portal::PortalStream::open() {
            Ok(s) => s,
            Err(err) => {
                post_recorder_error(err);
                return;
            }
        };
        let res = ActivePipeline::start(
            stream,
            output_path,
            format,
            region,
            fps,
            Duration::from_secs(max_secs),
            move |out| {
                glib::MainContext::default().invoke(move || {
                    with_app_state(move |app| {
                        let Some(rec) = app.capture.recorder.clone() else {
                            return;
                        };
                        let mut st = rec.ui.borrow_mut();
                        st.cancel_timer();
                        st.active = None;
                        match out {
                            Ok(saved) => {
                                let kb = (saved.bytes / 1024).max(1);
                                st.saved_path = Some(saved.path);
                                st.saved_bytes = saved.bytes;
                                st.state = RecorderState::Saved;
                                st.status_text = format!("Saved recording ({kb} KB).");
                            }
                            Err(msg) => {
                                st.state = RecorderState::Error;
                                st.status_text = msg;
                            }
                        }
                        st.render();
                    });
                });
            },
        );
        glib::MainContext::default().invoke(move || {
            let pipe = match res {
                Ok(p) => p,
                Err(err) => {
                    post_recorder_error(err);
                    return;
                }
            };
            with_app_state(move |app| {
                let Some(rec) = app.capture.recorder.clone() else {
                    spawn_worker("flash-rec-cleanup", move || pipe.stop_and_wait());
                    return;
                };
                let u_tick = Rc::clone(&rec.ui);
                let mut st = rec.ui.borrow_mut();
                st.active = Some(pipe);
                st.state = RecorderState::Recording(0);
                st.status_text = "Recording active.".to_owned();
                st.render();
                let id = glib::timeout_add_local(Duration::from_secs(1), move || {
                    let mut st = u_tick.borrow_mut();
                    if let RecorderState::Recording(s) = st.state {
                        st.state = RecorderState::Recording(s + 1);
                        st.render();
                        glib::ControlFlow::Continue
                    } else {
                        st.timer = None;
                        glib::ControlFlow::Break
                    }
                });
                st.timer = Some(id);
            });
        });
    });
}

fn post_recorder_error(err: String) {
    glib::MainContext::default().invoke(move || {
        with_app_state(move |app| {
            if let Some(rec) = app.capture.recorder.clone() {
                let mut st = rec.ui.borrow_mut();
                st.cancel_timer();
                st.state = RecorderState::Error;
                st.status_text = err;
                st.render();
            }
        });
    });
}

fn section_label(text: &str) -> Label {
    Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes(["flash-recorder-section"])
        .build()
}

fn option_row() -> GtkBox {
    GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .homogeneous(true)
        .build()
}
