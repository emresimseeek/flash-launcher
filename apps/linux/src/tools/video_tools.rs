//! Video Tools HUD (`VideoToolsOverlay.swift`, `VideoToolsModel.swift`).
//! Offline `ffmpeg` compress, trim, and audio extraction with real-time progress and cancel.
//! Never logs file paths or filenames.

use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, Entry, EventControllerKey, FileDialog, Label,
    Orientation, Window,
};

use crate::files_hub;
use crate::panel::spawn_worker;
use crate::tools::helpers::{
    build_tool_window, find_program, format_bytes, missing_program_message, run_command_bounded,
};

/// `VideoToolsMetrics.swift`.
const PANEL_W: i32 = 396;
const PANEL_H: i32 = 328;
const PADDING: i32 = 12;
const ROW_GAP: i32 = 9;
const ITEM_GAP: i32 = 6;
const MAX_COLLISION: u32 = 999;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoMode {
    Compress,
    Trim,
    ExtractAudio,
}

impl VideoMode {
    fn suffix(self) -> &'static str {
        match self {
            Self::Compress => "_compressed",
            Self::Trim => "_trimmed",
            Self::ExtractAudio => "_audio",
        }
    }

    fn ext(self) -> &'static str {
        match self {
            Self::Compress | Self::Trim => "mp4",
            Self::ExtractAudio => "m4a",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressPreset {
    Hd720Medium,
    Fhd1080High,
    CompactShare,
}

/// Plans a non-overwriting sibling output path next to `source`.
pub fn plan_output_path(source: &Path, mode: VideoMode) -> PathBuf {
    let parent = source.parent().unwrap_or_else(|| Path::new("."));
    let stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let base = format!("{stem}{}", mode.suffix());
    let ext = mode.ext();
    let first = parent.join(format!("{base}.{ext}"));
    if !first.exists() {
        return first;
    }
    for i in 2..=MAX_COLLISION {
        let candidate = parent.join(format!("{base}_{i}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{base}_out.{ext}"))
}

/// Parses `out_time_us=<micros>` lines emitted by `ffmpeg -progress pipe:1`.
pub fn parse_progress_fraction(line: &str, total_secs: f64) -> Option<f64> {
    if total_secs <= 0.0 {
        return None;
    }
    let val = line.trim().strip_prefix("out_time_us=")?;
    let us = val.parse::<f64>().ok()?;
    Some((us / 1_000_000.0 / total_secs).clamp(0.0, 1.0))
}

fn probe_duration_secs(path: &Path) -> Option<f64> {
    let mut cmd = Command::new("ffprobe");
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ])
    .arg(path);
    let out = run_command_bounded(&mut cmd, Duration::from_secs(5), 4096).ok()?;
    String::from_utf8_lossy(&out).trim().parse::<f64>().ok()
}

pub struct VideoToolsWindow {
    window: Window,
    source_label: Label,
    status_label: Label,
    progress_fill: GtkBox,
    progress_track: GtkBox,
    start_entry: Entry,
    end_entry: Entry,
    trim_row: GtkBox,
    preset_row: GtkBox,
    export_btn: Button,
    cancel_btn: Button,
    reveal_btn: Button,
    mode: Cell<VideoMode>,
    preset: Cell<CompressPreset>,
    source: RefCell<Option<(PathBuf, f64)>>,
    last_output: RefCell<Option<PathBuf>>,
    cancel_flag: RefCell<Option<Arc<AtomicBool>>>,
    exporting: Cell<bool>,
}

impl VideoToolsWindow {
    pub fn open(app: &Application) -> Rc<Self> {
        let window = build_tool_window(app, "Video Tools", PANEL_W, PANEL_H);
        let shell = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(ROW_GAP)
            .width_request(PANEL_W)
            .height_request(PANEL_H)
            .css_classes(["flash-tool-shell", "compact"])
            .build();
        shell.set_margin_top(PADDING);
        shell.set_margin_bottom(PADDING);
        shell.set_margin_start(PADDING);
        shell.set_margin_end(PADDING);

        let header = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .valign(Align::Center)
            .build();
        header.append(
            &Label::builder()
                .label("Video Tools")
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["flash-tool-title"])
                .build(),
        );
        let close_btn = Button::builder()
            .label("\u{2715}")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        header.append(&close_btn);
        shell.append(&header);

        let pick_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .valign(Align::Center)
            .build();
        let pick_btn = Button::builder()
            .label("Choose Video")
            .css_classes(["flash-tool-btn"])
            .build();
        let source_label = Label::builder()
            .label("No video selected")
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .css_classes(["flash-tool-mono"])
            .build();
        pick_row.append(&pick_btn);
        pick_row.append(&source_label);
        shell.append(&pick_row);

        let mode_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .homogeneous(true)
            .build();
        let mode_btns = [
            (
                VideoMode::Compress,
                Button::builder()
                    .label("Compress")
                    .css_classes(["flash-tool-btn", "active"])
                    .build(),
            ),
            (
                VideoMode::Trim,
                Button::builder()
                    .label("Trim")
                    .css_classes(["flash-tool-btn"])
                    .build(),
            ),
            (
                VideoMode::ExtractAudio,
                Button::builder()
                    .label("Audio .m4a")
                    .css_classes(["flash-tool-btn"])
                    .build(),
            ),
        ];
        for (_, b) in &mode_btns {
            mode_row.append(b);
        }
        shell.append(&mode_row);

        let preset_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .homogeneous(true)
            .build();
        let preset_btns = [
            (
                CompressPreset::Hd720Medium,
                Button::builder()
                    .label("720p Medium")
                    .css_classes(["flash-tool-btn", "active"])
                    .build(),
            ),
            (
                CompressPreset::Fhd1080High,
                Button::builder()
                    .label("1080p High")
                    .css_classes(["flash-tool-btn"])
                    .build(),
            ),
            (
                CompressPreset::CompactShare,
                Button::builder()
                    .label("Compact Share")
                    .css_classes(["flash-tool-btn"])
                    .build(),
            ),
        ];
        for (_, b) in &preset_btns {
            preset_row.append(b);
        }
        shell.append(&preset_row);

        let trim_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .valign(Align::Center)
            .visible(false)
            .build();
        trim_row.append(
            &Label::builder()
                .label("Start (s)")
                .css_classes(["flash-tool-subtitle"])
                .build(),
        );
        let start_entry = Entry::builder()
            .text("0")
            .hexpand(true)
            .css_classes(["flash-tool-input"])
            .build();
        trim_row.append(&start_entry);
        trim_row.append(
            &Label::builder()
                .label("End (s)")
                .css_classes(["flash-tool-subtitle"])
                .build(),
        );
        let end_entry = Entry::builder()
            .text("30")
            .hexpand(true)
            .css_classes(["flash-tool-input"])
            .build();
        trim_row.append(&end_entry);
        shell.append(&trim_row);

        let progress_track = GtkBox::builder()
            .height_request(6) // VideoToolsMetrics.progressHeight
            .hexpand(true)
            .css_classes(["flash-tool-progress-track"])
            .build();
        let progress_fill = GtkBox::builder()
            .width_request(0)
            .height_request(6)
            .halign(Align::Start)
            .css_classes(["flash-tool-progress-fill"])
            .build();
        progress_track.append(&progress_fill);
        shell.append(&progress_track);

        let status_label = Label::builder()
            .label(if find_program("ffmpeg").is_some() {
                "Ready · ffmpeg offline processing"
            } else {
                "Video Tools requires ffmpeg, which is not installed."
            })
            .xalign(0.0)
            .wrap(true)
            .vexpand(true)
            .valign(Align::End)
            .css_classes(["flash-tool-subtitle"])
            .build();
        shell.append(&status_label);

        let actions = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .homogeneous(true)
            .build();
        let export_btn = Button::builder()
            .label("Export")
            .css_classes(["flash-tool-btn", "solid"])
            .build();
        let cancel_btn = Button::builder()
            .label("Cancel")
            .sensitive(false)
            .css_classes(["flash-tool-btn", "danger"])
            .build();
        let reveal_btn = Button::builder()
            .label("Reveal")
            .sensitive(false)
            .css_classes(["flash-tool-btn"])
            .build();
        actions.append(&export_btn);
        actions.append(&cancel_btn);
        actions.append(&reveal_btn);
        shell.append(&actions);
        window.set_child(Some(&shell));

        let st = Rc::new(Self {
            window: window.clone(),
            source_label,
            status_label,
            progress_fill,
            progress_track,
            start_entry,
            end_entry,
            trim_row,
            preset_row,
            export_btn,
            cancel_btn,
            reveal_btn,
            mode: Cell::new(VideoMode::Compress),
            preset: Cell::new(CompressPreset::Hd720Medium),
            source: RefCell::new(None),
            last_output: RefCell::new(None),
            cancel_flag: RefCell::new(None),
            exporting: Cell::new(false),
        });

        let st_pick = st.clone();
        pick_btn.connect_clicked(move |_| {
            let dlg = FileDialog::builder().title("Select Video").build();
            let win = st_pick.window.clone();
            let weak = Rc::downgrade(&st_pick);
            dlg.open(Some(&win), gtk4::gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res
                    && let Some(path) = file.path()
                    && let Some(st) = weak.upgrade()
                {
                    st.load_source(path);
                }
            });
        });

        for (mode, btn) in &mode_btns {
            let mode_c = *mode;
            let st_c = st.clone();
            let all: Vec<Button> = mode_btns.iter().map(|(_, b)| b.clone()).collect();
            let me = btn.clone();
            btn.connect_clicked(move |_| {
                for b in &all {
                    b.remove_css_class("active");
                }
                me.add_css_class("active");
                st_c.mode.set(mode_c);
                st_c.trim_row.set_visible(mode_c == VideoMode::Trim);
                st_c.preset_row.set_visible(mode_c == VideoMode::Compress);
            });
        }

        for (preset, btn) in &preset_btns {
            let p_c = *preset;
            let st_c = st.clone();
            let all: Vec<Button> = preset_btns.iter().map(|(_, b)| b.clone()).collect();
            let me = btn.clone();
            btn.connect_clicked(move |_| {
                for b in &all {
                    b.remove_css_class("active");
                }
                me.add_css_class("active");
                st_c.preset.set(p_c);
            });
        }

        let st_exp = st.clone();
        st.export_btn
            .connect_clicked(move |_| st_exp.start_export());
        let st_can = st.clone();
        st.cancel_btn.connect_clicked(move |_| st_can.cancel());
        let st_rev = st.clone();
        st.reveal_btn.connect_clicked(move |_| {
            if let Some(p) = st_rev.last_output.borrow().as_ref() {
                let _ = files_hub::reveal_in_file_manager(&p.to_string_lossy());
            }
        });
        let st_close = st.clone();
        close_btn.connect_clicked(move |_| st_close.close());

        let st_key = st.clone();
        let key = EventControllerKey::new();
        key.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                st_key.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        let st_req = st.clone();
        window.connect_close_request(move |_| {
            st_req.cancel();
            glib::Propagation::Proceed
        });

        window.present();
        st
    }

    fn load_source(self: &Rc<Self>, path: PathBuf) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "mp4" | "mov" | "m4v" | "mkv" | "webm") {
            self.status_label
                .set_text("Select a .mp4, .mov, .m4v, .mkv, or .webm file.");
            return;
        }
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let p_c = path.clone();
        spawn_worker("flash-video-probe", move || {
            let dur = probe_duration_secs(&p_c).unwrap_or(0.0);
            glib::MainContext::default().invoke(move || {
                crate::panel::with_app_state(move |app_st| {
                    if let Some(st) = app_st.tools.video_tools.as_ref() {
                        let meta = if dur > 0.0 {
                            format!("{ext} · {dur:.1}s · {}", format_bytes(size))
                        } else {
                            format!("{ext} · {}", format_bytes(size))
                        };
                        st.source_label.set_text(&meta);
                        if dur > 0.0 {
                            st.end_entry.set_text(&format!("{dur:.1}"));
                        }
                        *st.source.borrow_mut() = Some((p_c, dur));
                        st.status_label.set_text("Ready to export.");
                    }
                });
            });
        });
    }

    fn start_export(self: &Rc<Self>) {
        if self.exporting.get() {
            return;
        }
        if find_program("ffmpeg").is_none() {
            self.status_label
                .set_text(&missing_program_message("Video Tools", "ffmpeg"));
            return;
        }
        let Some((src, dur)) = self.source.borrow().clone() else {
            self.status_label.set_text("Choose a video file first.");
            return;
        };
        let mode = self.mode.get();
        let preset = self.preset.get();
        let trim = if mode == VideoMode::Trim {
            let s = self
                .start_entry
                .text()
                .parse::<f64>()
                .unwrap_or(0.0)
                .max(0.0);
            let e = self.end_entry.text().parse::<f64>().unwrap_or(dur);
            if !(s < e && (dur <= 0.0 || e <= dur + 0.5)) {
                self.status_label
                    .set_text("Trim start must be less than end within the video duration.");
                return;
            }
            Some((s, e))
        } else {
            None
        };

        let out = plan_output_path(&src, mode);
        let total_secs = trim.map_or(dur, |(s, e)| (e - s).max(0.1));
        let flag = Arc::new(AtomicBool::new(false));
        *self.cancel_flag.borrow_mut() = Some(Arc::clone(&flag));
        self.exporting.set(true);
        self.export_btn.set_sensitive(false);
        self.cancel_btn.set_sensitive(true);
        self.reveal_btn.set_sensitive(false);
        self.progress_fill.remove_css_class("success");
        self.progress_fill.set_width_request(0);
        self.status_label.set_text("Exporting… 0%");

        let out_c = out.clone();
        spawn_worker("flash-video-export", move || {
            let mut cmd = Command::new("ffmpeg");
            cmd.args([
                "-y",
                "-loglevel",
                "error",
                "-progress",
                "pipe:1",
                "-nostats",
            ]);
            if let Some((s, e)) = trim {
                cmd.args(["-ss", &format!("{s:.2}"), "-to", &format!("{e:.2}")]);
            }
            cmd.arg("-i").arg(&src);
            match mode {
                VideoMode::Compress => {
                    let (scale, crf) = match preset {
                        CompressPreset::Hd720Medium => ("scale=-2:min(720\\,ih)", "26"),
                        CompressPreset::Fhd1080High => ("scale=-2:min(1080\\,ih)", "22"),
                        CompressPreset::CompactShare => ("scale=-2:min(480\\,ih)", "30"),
                    };
                    cmd.args([
                        "-vf", scale, "-c:v", "libx264", "-crf", crf, "-preset", "veryfast",
                        "-c:a", "aac", "-b:a", "128k",
                    ]);
                }
                VideoMode::Trim => {
                    cmd.args(["-c", "copy"]);
                }
                VideoMode::ExtractAudio => {
                    cmd.args(["-vn", "-c:a", "aac", "-b:a", "192k"]);
                }
            }
            cmd.arg(&out_c)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());

            let result = run_ffmpeg(cmd, total_secs, &flag);
            glib::MainContext::default().invoke(move || {
                crate::panel::with_app_state(move |app_st| {
                    let Some(st) = app_st.tools.video_tools.as_ref() else {
                        if result.is_err() {
                            let _ = std::fs::remove_file(&out_c);
                        }
                        return;
                    };
                    st.exporting.set(false);
                    st.export_btn.set_sensitive(true);
                    st.cancel_btn.set_sensitive(false);
                    *st.cancel_flag.borrow_mut() = None;
                    match result {
                        Ok(()) => {
                            let w = st.progress_track.width().max(320);
                            st.progress_fill.set_width_request(w);
                            st.progress_fill.add_css_class("success");
                            *st.last_output.borrow_mut() = Some(out_c);
                            st.reveal_btn.set_sensitive(true);
                            st.status_label.set_text("Export completed.");
                        }
                        Err(msg) => {
                            let _ = std::fs::remove_file(&out_c);
                            st.status_label.set_text(&msg);
                        }
                    }
                });
            });
        });
    }

    pub fn cancel(&self) {
        if let Some(flag) = self.cancel_flag.borrow().as_ref() {
            flag.store(true, Ordering::Release);
        }
    }

    pub fn close(&self) {
        self.cancel();
        self.window.close();
    }
}

fn run_ffmpeg(mut cmd: Command, total_secs: f64, cancel: &Arc<AtomicBool>) -> Result<(), String> {
    let mut child: Child = cmd
        .spawn()
        .map_err(|e| format!("ffmpeg failed to start: {e}"))?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("ffmpeg output unavailable.".to_owned());
    };
    let reader = BufReader::new(stdout);
    let mut last_pct = -1i32;
    for line in reader.lines().map_while(Result::ok) {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Export cancelled.".to_owned());
        }
        if let Some(frac) = parse_progress_fraction(&line, total_secs) {
            let pct = (frac * 100.0).round() as i32;
            if pct != last_pct {
                last_pct = pct;
                glib::MainContext::default().invoke(move || {
                    crate::panel::with_app_state(move |app_st| {
                        if let Some(st) = app_st.tools.video_tools.as_ref() {
                            let w = st.progress_track.width().max(320);
                            st.progress_fill
                                .set_width_request((f64::from(w) * frac).round() as i32);
                            st.status_label.set_text(&format!("Exporting… {pct}%"));
                        }
                    });
                });
            }
        }
    }
    let st = child
        .wait()
        .map_err(|e| format!("ffmpeg wait failed: {e}"))?;
    if cancel.load(Ordering::Acquire) {
        Err("Export cancelled.".to_owned())
    } else if st.success() {
        Ok(())
    } else {
        Err("Video export failed.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffmpeg_progress_fraction() {
        assert_eq!(
            parse_progress_fraction("out_time_us=5000000", 10.0),
            Some(0.5)
        );
        assert_eq!(
            parse_progress_fraction("out_time_us=20000000", 10.0),
            Some(1.0)
        );
        assert_eq!(parse_progress_fraction("frame=42", 10.0), None);
    }
}
