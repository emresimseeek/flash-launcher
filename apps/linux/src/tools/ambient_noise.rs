//! Ambient Focus Noise Mixer (`AmbientNoiseModel.swift`, `AmbientNoiseOverlay.swift`).
//! Synthesizes brown, pink, rain, and white noise in pure Rust (zero external audio files) and
//! streams raw s16le stereo 44.1 kHz PCM through `pw-cat`. Zero processes run when stopped.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Label, Orientation, Scale,
    Window,
};

use crate::tools::helpers::{build_tool_window, find_program, missing_program_message};

/// `AmbientNoiseMetrics.swift`.
const PANEL_W: i32 = 348;
const PANEL_H: i32 = 308;
const PADDING: i32 = 14;
const ROW_GAP: i32 = 10;
const ITEM_GAP: i32 = 8;
const LABEL_W: i32 = 62;
const VALUE_W: i32 = 38;
const DEFAULT_MASTER: u32 = 45;
const SAMPLE_RATE: u32 = 44_100;
const CHANNELS: usize = 2;
const FRAMES_PER_CHUNK: usize = 1024;
const DEFAULT_SEED: u64 = 0x9E37_79B9_7F4A_7C15;
const UNIFORM_SCALE: f32 = 1.0 / (1u32 << 24) as f32;
const WHITE_GAIN: f32 = 0.24;
const BROWN_LEAK: f32 = 0.985;
const BROWN_STEP: f32 = 0.045;
const BROWN_CLAMP: f32 = 0.95;
const BROWN_GAIN: f32 = 2.4;
const PINK_GAIN: f32 = 0.09;
const RAIN_LP_ALPHA: f32 = 0.24;
const RAIN_HP_ALPHA: f32 = 0.04;
const RAIN_LFO_STEP: f32 = 0.00018;
const RAIN_BASE_MOD: f32 = 0.72;
const RAIN_DEPTH_MOD: f32 = 0.28;
const RAIN_GAIN: f32 = 0.95;
const SOFT_CLIP_DRIVE: f32 = 1.15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmbientPreset {
    DeepFocus,
    RainyStudy,
    CabinRumble,
}

impl AmbientPreset {
    pub fn title(self) -> &'static str {
        match self {
            Self::DeepFocus => "Deep Focus",
            Self::RainyStudy => "Rainy Study",
            Self::CabinRumble => "Cabin Rumble",
        }
    }

    /// `(brown, pink, rain, white)` from `AmbientNoiseMetrics.swift`.
    pub fn levels(self) -> [u32; 4] {
        match self {
            Self::DeepFocus => [75, 35, 15, 0],
            Self::RainyStudy => [30, 20, 85, 5],
            Self::CabinRumble => [90, 25, 0, 10],
        }
    }
}

/// Pure Rust port of `AmbientDspEngine` (`xorshift64`, leaky brown, Paul Kellet pink, rain LFO).
pub struct AmbientDsp {
    rng: u64,
    brown: f32,
    pink: [f32; 7],
    rain_lp: f32,
    rain_hp: f32,
    rain_phase: f32,
}

impl AmbientDsp {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: if seed == 0 { DEFAULT_SEED } else { seed },
            brown: 0.0,
            pink: [0.0; 7],
            rain_lp: 0.0,
            rain_hp: 0.0,
            rain_phase: 0.0,
        }
    }

    fn next_uniform(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        let top24 = ((x >> 40) & 0x00FF_FFFF) as u32;
        (top24 as f32 * UNIFORM_SCALE) * 2.0 - 1.0
    }

    fn soft_clip(sample: f32) -> f32 {
        if !sample.is_finite() {
            return 0.0;
        }
        sample.tanh().clamp(-1.0, 1.0)
    }

    pub fn next_mixed(&mut self, master: f32, brown: f32, pink: f32, rain: f32, white: f32) -> f32 {
        let m = master.clamp(0.0, 1.0);
        if m <= 0.0 {
            return 0.0;
        }
        let mut sum = 0.0f32;
        if brown > 0.0 {
            let raw = self.next_uniform();
            self.brown =
                (self.brown * BROWN_LEAK + raw * BROWN_STEP).clamp(-BROWN_CLAMP, BROWN_CLAMP);
            sum += Self::soft_clip(self.brown * BROWN_GAIN) * brown.clamp(0.0, 1.0);
        }
        if pink > 0.0 {
            let w = self.next_uniform();
            self.pink[0] = 0.99886 * self.pink[0] + w * 0.0555179;
            self.pink[1] = 0.99332 * self.pink[1] + w * 0.0750759;
            self.pink[2] = 0.96900 * self.pink[2] + w * 0.153_852;
            self.pink[3] = 0.86650 * self.pink[3] + w * 0.3104856;
            self.pink[4] = 0.55000 * self.pink[4] + w * 0.5329522;
            self.pink[5] = -0.7616 * self.pink[5] - w * 0.0168980;
            let psum = self.pink[0]
                + self.pink[1]
                + self.pink[2]
                + self.pink[3]
                + self.pink[4]
                + self.pink[5]
                + self.pink[6]
                + w * 0.5362;
            self.pink[6] = w * 0.115926;
            sum += Self::soft_clip(psum * PINK_GAIN) * pink.clamp(0.0, 1.0);
        }
        if rain > 0.0 {
            let raw = self.next_uniform();
            self.rain_lp += RAIN_LP_ALPHA * (raw - self.rain_lp);
            self.rain_hp += RAIN_HP_ALPHA * (self.rain_lp - self.rain_hp);
            let band = self.rain_lp - self.rain_hp;
            self.rain_phase += RAIN_LFO_STEP;
            if self.rain_phase >= std::f32::consts::TAU {
                self.rain_phase -= std::f32::consts::TAU;
            }
            let mod_v = RAIN_BASE_MOD + RAIN_DEPTH_MOD * self.rain_phase.sin();
            sum += Self::soft_clip(band * mod_v * RAIN_GAIN) * rain.clamp(0.0, 1.0);
        }
        if white > 0.0 {
            sum += Self::soft_clip(self.next_uniform() * WHITE_GAIN) * white.clamp(0.0, 1.0);
        }
        Self::soft_clip(sum * m * SOFT_CLIP_DRIVE)
    }
}

struct GainBridge {
    master: AtomicU32,
    layers: [AtomicU32; 4],
    stop: AtomicBool,
}

impl GainBridge {
    fn new() -> Self {
        let [b, p, r, w] = AmbientPreset::DeepFocus.levels();
        Self {
            master: AtomicU32::new(DEFAULT_MASTER),
            layers: [
                AtomicU32::new(b),
                AtomicU32::new(p),
                AtomicU32::new(r),
                AtomicU32::new(w),
            ],
            stop: AtomicBool::new(false),
        }
    }
}

struct ActiveStream {
    bridge: Arc<GainBridge>,
    thread: Option<JoinHandle<()>>,
}

impl ActiveStream {
    fn stop(&mut self) {
        self.bridge.stop.store(true, Ordering::Release);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

pub struct AmbientNoiseWindow {
    window: Window,
    play_btn: Button,
    status_label: Label,
    sliders: [Scale; 5],
    val_labels: [Label; 5],
    bridge: Arc<GainBridge>,
    stream: RefCell<Option<ActiveStream>>,
    sleep_deadline: RefCell<Option<Instant>>,
    sleep_timer: RefCell<Option<glib::SourceId>>,
    sleep_secs: Cell<u64>,
}

impl AmbientNoiseWindow {
    pub fn open(app: &Application) -> Rc<Self> {
        let window = build_tool_window(app, "Ambient Focus Noise", PANEL_W, PANEL_H);
        let shell = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(ROW_GAP)
            .width_request(PANEL_W)
            .height_request(PANEL_H)
            .css_classes(["flash-tool-shell"])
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
                .label("Ambient Focus Noise")
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["flash-tool-title"])
                .build(),
        );
        let play_btn = Button::builder()
            .label("Play")
            .width_request(64) // AmbientNoiseMetrics.playButtonWidth
            .css_classes(["flash-tool-btn", "accent"])
            .build();
        let close_btn = Button::builder()
            .label("\u{2715}")
            .tooltip_text("Close (Esc)")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        header.append(&play_btn);
        header.append(&close_btn);
        shell.append(&header);

        let preset_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .homogeneous(true)
            .build();
        let preset_btns = [
            (
                AmbientPreset::DeepFocus,
                Button::builder()
                    .label("Deep Focus")
                    .css_classes(["flash-tool-btn", "active"])
                    .build(),
            ),
            (
                AmbientPreset::RainyStudy,
                Button::builder()
                    .label("Rainy Study")
                    .css_classes(["flash-tool-btn"])
                    .build(),
            ),
            (
                AmbientPreset::CabinRumble,
                Button::builder()
                    .label("Cabin Rumble")
                    .css_classes(["flash-tool-btn"])
                    .build(),
            ),
        ];
        for (_, b) in &preset_btns {
            preset_row.append(b);
        }
        shell.append(&preset_row);

        let bridge = Arc::new(GainBridge::new());
        let names = ["Master", "Brown", "Pink", "Rain", "White"];
        let init_vals = [
            DEFAULT_MASTER,
            AmbientPreset::DeepFocus.levels()[0],
            AmbientPreset::DeepFocus.levels()[1],
            AmbientPreset::DeepFocus.levels()[2],
            AmbientPreset::DeepFocus.levels()[3],
        ];
        let mut sliders_vec = Vec::with_capacity(5);
        let mut vals_vec = Vec::with_capacity(5);
        for (idx, name) in names.iter().enumerate() {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(ITEM_GAP)
                .valign(Align::Center)
                .build();
            row.append(
                &Label::builder()
                    .label(*name)
                    .width_request(LABEL_W)
                    .xalign(0.0)
                    .css_classes(["flash-tool-subtitle"])
                    .build(),
            );
            let sc = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 1.0);
            sc.set_hexpand(true);
            sc.set_draw_value(false);
            sc.set_value(f64::from(init_vals[idx]));
            let vl = Label::builder()
                .label(format!("{}%", init_vals[idx]))
                .width_request(VALUE_W)
                .xalign(1.0)
                .css_classes(["flash-tool-mono"])
                .build();
            let b_c = Arc::clone(&bridge);
            let vl_c = vl.clone();
            sc.connect_value_changed(move |s| {
                let v = s.value().round().clamp(0.0, 100.0) as u32;
                vl_c.set_text(&format!("{v}%"));
                if idx == 0 {
                    b_c.master.store(v, Ordering::Release);
                } else {
                    b_c.layers[idx - 1].store(v, Ordering::Release);
                }
            });
            row.append(&sc);
            row.append(&vl);
            shell.append(&row);
            sliders_vec.push(sc);
            vals_vec.push(vl);
        }

        let sleep_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .homogeneous(true)
            .build();
        let sleep_opts = [(0u64, "Off"), (900, "15m"), (1800, "30m"), (3600, "60m")];
        let mut sleep_btns = Vec::new();
        for (secs, label) in sleep_opts {
            let b = Button::builder()
                .label(label)
                .css_classes(if secs == 0 {
                    vec!["flash-tool-btn", "active"]
                } else {
                    vec!["flash-tool-btn"]
                })
                .build();
            sleep_row.append(&b);
            sleep_btns.push((secs, b));
        }
        shell.append(&sleep_row);

        let status_label = Label::builder()
            .label("Stopped · PipeWire PCM synthesizer")
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .css_classes(["flash-tool-muted"])
            .build();
        shell.append(&status_label);
        window.set_child(Some(&shell));

        let st = Rc::new(Self {
            window: window.clone(),
            play_btn,
            status_label,
            sliders: sliders_vec.try_into().expect("5 sliders"),
            val_labels: vals_vec.try_into().expect("5 labels"),
            bridge,
            stream: RefCell::new(None),
            sleep_deadline: RefCell::new(None),
            sleep_timer: RefCell::new(None),
            sleep_secs: Cell::new(0),
        });

        let st_p = st.clone();
        st.play_btn.connect_clicked(move |_| st_p.toggle_play());

        for (preset, btn) in &preset_btns {
            let preset_c = *preset;
            let st_c = st.clone();
            let all_btns: Vec<Button> = preset_btns.iter().map(|(_, b)| b.clone()).collect();
            let me = btn.clone();
            btn.connect_clicked(move |_| {
                for b in &all_btns {
                    b.remove_css_class("active");
                }
                me.add_css_class("active");
                st_c.apply_preset(preset_c);
            });
        }

        for (secs, btn) in &sleep_btns {
            let secs_c = *secs;
            let st_c = st.clone();
            let all_btns: Vec<Button> = sleep_btns.iter().map(|(_, b)| b.clone()).collect();
            let me = btn.clone();
            btn.connect_clicked(move |_| {
                for b in &all_btns {
                    b.remove_css_class("active");
                }
                me.add_css_class("active");
                st_c.set_sleep(secs_c);
            });
        }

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
            st_req.stop_playback();
            glib::Propagation::Proceed
        });

        window.present();
        st
    }

    fn apply_preset(&self, preset: AmbientPreset) {
        let levels = preset.levels();
        for (i, v) in levels.iter().enumerate() {
            self.sliders[i + 1].set_value(f64::from(*v));
            self.val_labels[i + 1].set_text(&format!("{v}%"));
            self.bridge.layers[i].store(*v, Ordering::Release);
        }
        if self.stream.borrow().is_some() {
            self.status_label
                .set_text(&format!("Playing · {}", preset.title()));
        }
    }

    fn set_sleep(self: &Rc<Self>, secs: u64) {
        self.sleep_secs.set(secs);
        if let Some(id) = self.sleep_timer.borrow_mut().take() {
            id.remove();
        }
        if secs == 0 || self.stream.borrow().is_none() {
            *self.sleep_deadline.borrow_mut() = None;
            return;
        }
        *self.sleep_deadline.borrow_mut() = Some(Instant::now() + Duration::from_secs(secs));
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_local(Duration::from_millis(500), move || {
            let Some(st) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let expired = st
                .sleep_deadline
                .borrow()
                .is_some_and(|d| Instant::now() >= d);
            if expired {
                st.stop_playback();
                st.status_label.set_text("Sleep timer ended playback.");
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        *self.sleep_timer.borrow_mut() = Some(id);
    }

    fn toggle_play(self: &Rc<Self>) {
        if self.stream.borrow().is_some() {
            self.stop_playback();
            return;
        }
        if find_program("pw-cat").is_none() {
            self.status_label
                .set_text(&missing_program_message("Ambient Noise", "pipewire"));
            return;
        }
        self.bridge.stop.store(false, Ordering::Release);
        let bridge = Arc::clone(&self.bridge);
        let thread = std::thread::Builder::new()
            .name("flash-ambient-pcm".to_owned())
            .spawn(move || {
                if let Err(msg) = run_pw_cat(&bridge) {
                    glib::MainContext::default().invoke(move || {
                        crate::panel::with_app_state(move |app_st| {
                            if let Some(st) = app_st.tools.ambient_noise.as_ref() {
                                st.stop_playback();
                                st.status_label.set_text(&msg);
                            }
                        });
                    });
                }
            })
            .ok();
        if thread.is_none() {
            self.status_label
                .set_text("Could not start audio synthesis thread.");
            return;
        }
        *self.stream.borrow_mut() = Some(ActiveStream {
            bridge: Arc::clone(&self.bridge),
            thread,
        });
        self.play_btn.set_label("Stop");
        self.status_label.set_text("Playing · PipeWire PCM");
        let secs = self.sleep_secs.get();
        if secs > 0 {
            self.set_sleep(secs);
        }
    }

    pub fn stop_playback(&self) {
        if let Some(id) = self.sleep_timer.borrow_mut().take() {
            id.remove();
        }
        *self.sleep_deadline.borrow_mut() = None;
        if let Some(mut s) = self.stream.borrow_mut().take() {
            s.stop();
        }
        self.play_btn.set_label("Play");
        self.status_label.set_text("Stopped.");
    }

    pub fn close(&self) {
        self.stop_playback();
        self.window.close();
    }
}

fn run_pw_cat(bridge: &GainBridge) -> Result<(), String> {
    let mut child: Child = Command::new("pw-cat")
        .args([
            "--playback",
            "--raw",
            "--rate",
            &SAMPLE_RATE.to_string(),
            "--channels",
            &CHANNELS.to_string(),
            "--format",
            "s16",
            "--media-role",
            "Music",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("pw-cat failed to start: {e}"))?;

    let mut stdin = match child.stdin.take() {
        Some(s) => s,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("pw-cat stdin unavailable.".to_owned());
        }
    };

    let mut dsp_l = AmbientDsp::new(DEFAULT_SEED);
    let mut dsp_r = AmbientDsp::new(0xA3C5_9AC3_7B4E_2F19); // AmbientNoiseMetrics.secondarySeed
    let mut pcm = vec![0u8; FRAMES_PER_CHUNK * CHANNELS * 2];

    while !bridge.stop.load(Ordering::Acquire) {
        let m = bridge.master.load(Ordering::Acquire) as f32 / 100.0;
        let b = bridge.layers[0].load(Ordering::Acquire) as f32 / 100.0;
        let p = bridge.layers[1].load(Ordering::Acquire) as f32 / 100.0;
        let r = bridge.layers[2].load(Ordering::Acquire) as f32 / 100.0;
        let w = bridge.layers[3].load(Ordering::Acquire) as f32 / 100.0;
        for i in 0..FRAMES_PER_CHUNK {
            let sl = (dsp_l.next_mixed(m, b, p, r, w) * f32::from(i16::MAX)) as i16;
            let sr = (dsp_r.next_mixed(m, b, p, r, w) * f32::from(i16::MAX)) as i16;
            let off = i * 4;
            pcm[off..off + 2].copy_from_slice(&sl.to_le_bytes());
            pcm[off + 2..off + 4].copy_from_slice(&sr.to_le_bytes());
        }
        if stdin.write_all(&pcm).is_err() {
            break;
        }
    }
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsp_samples_are_finite_and_bounded() {
        let mut dsp = AmbientDsp::new(DEFAULT_SEED);
        for _ in 0..2000 {
            let s = dsp.next_mixed(1.0, 1.0, 1.0, 1.0, 1.0);
            assert!(s.is_finite() && (-1.0..=1.0).contains(&s));
        }
        assert_eq!(dsp.next_mixed(0.0, 1.0, 1.0, 1.0, 1.0), 0.0);
    }
}
