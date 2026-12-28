//! Audio Device & Per-App Stream Mixer HUD (`AudioMixerOverlay.swift` / `AudioMixerMetrics`).
//! Strictly uses resolved palette tokens so dark, light, and accent changes apply cleanly.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use flash_core::plugins::audio::AudioTransport;
use gtk4::gdk;
use gtk4::glib;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Label, Orientation, PolicyType,
    Scale, ScrolledWindow, Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use super::backend::{
    self, AudioAppStream, AudioDevice, AudioService, AudioSnapshot, AudioWatcher,
};
use crate::monitor;

/// `AudioMixerMetrics`: panelWidth 568, panelHeight 476.
pub const PANEL_WIDTH: i32 = 568;
pub const PANEL_HEIGHT: i32 = 476;
const QUICK_LEVELS: &[(u32, &str)] = &[
    (0, "Mute"),
    (25, "25%"),
    (50, "50%"),
    (75, "75%"),
    (100, "100%"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMixerTab {
    Outputs,
    Inputs,
    Apps,
}

impl AudioMixerTab {
    fn next(self) -> Self {
        match self {
            Self::Outputs => Self::Inputs,
            Self::Inputs => Self::Apps,
            Self::Apps => Self::Outputs,
        }
    }
}

/// Interactive floating Audio Mixer window (normal window or layer-shell host on a named monitor).
#[derive(Clone)]
pub struct AudioMixerWindow {
    pub window: Window,
    active_tab: Rc<Cell<AudioMixerTab>>,
    selected_idx: Rc<Cell<usize>>,
    snapshot: Rc<RefCell<AudioSnapshot>>,
    tab_out: Button,
    tab_in: Button,
    tab_apps: Button,
    list_box: GtkBox,
    footer_lbl: Label,
    watcher: AudioWatcher,
    demo_mode: bool,
}

thread_local! {
    static ACTIVE_MIXER: RefCell<Option<AudioMixerWindow>> = const { RefCell::new(None) };
}

fn with_active_mixer(f: impl FnOnce(&AudioMixerWindow) + 'static) {
    ACTIVE_MIXER.with(|slot| {
        if let Some(m) = slot.borrow().clone() {
            f(&m);
        }
    });
}

fn refresh_mixer_from_worker() {
    glib::MainContext::default().invoke(|| {
        with_active_mixer(|m| m.refresh());
    });
}

fn set_mixer_footer_from_worker(msg: String) {
    glib::MainContext::default().invoke(move || {
        with_active_mixer(move |m| m.footer_lbl.set_text(&msg));
    });
}

impl AudioMixerWindow {
    pub fn open(
        app: &Application,
        monitor_override: Option<&str>,
        demo_mode: bool,
    ) -> Result<Self, String> {
        let window = Window::builder()
            .application(app)
            .title("Audio Mixer")
            .decorated(false)
            .resizable(false)
            .default_width(PANEL_WIDTH)
            .default_height(PANEL_HEIGHT)
            .css_classes(["flash-mixer-window"])
            .build();

        if let Some(mon_name) = monitor_override {
            window.init_layer_shell();
            window.set_layer(Layer::Overlay);
            window.set_namespace(Some("flash-audio-mixer"));
            window.set_keyboard_mode(if demo_mode {
                KeyboardMode::None
            } else {
                KeyboardMode::OnDemand
            });
            window.set_anchor(Edge::Top, true);
            window.set_anchor(Edge::Bottom, true);
            window.set_anchor(Edge::Left, true);
            window.set_anchor(Edge::Right, true);
            window.set_exclusive_zone(-1);
            if let Some(display) = gdk::Display::default() {
                let info = monitor::resolve_monitor(&display, Some(mon_name))?;
                window.set_monitor(Some(&info.monitor));
                window.set_default_size(info.out_width, info.out_height);
            }
        }

        let card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(12) // AudioMixerMetrics.sectionGap (12 pt)
            .width_request(PANEL_WIDTH)
            .height_request(PANEL_HEIGHT)
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-mixer-card"])
            .build();

        // Header
        let header = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .height_request(26) // AudioMixerMetrics.headerHeight (26 pt)
            .valign(Align::Center)
            .build();
        let title = Label::builder()
            .label("Audio Device Mixer")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-mixer-header"])
            .build();
        let close_btn = Button::builder()
            .label("\u{00D7}")
            .width_request(22) // AudioMixerMetrics.closeButtonSize (22 pt)
            .height_request(22)
            .can_focus(false)
            .css_classes(["flash-mixer-close"])
            .build();
        header.append(&title);
        header.append(&close_btn);

        // Segmented tabs: Outputs / Inputs / Apps
        let tab_track = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(3) // AudioMixerMetrics.tabInset (3 pt)
            .homogeneous(true)
            .height_request(32) // AudioMixerMetrics.tabBarHeight (32 pt)
            .css_classes(["flash-mixer-tabs"])
            .build();
        let tab_out = Button::builder()
            .label("Outputs (0)")
            .can_focus(false)
            .css_classes(["flash-mixer-tab", "active"])
            .build();
        let tab_in = Button::builder()
            .label("Inputs (0)")
            .can_focus(false)
            .css_classes(["flash-mixer-tab"])
            .build();
        let tab_apps = Button::builder()
            .label("Apps (0)")
            .can_focus(false)
            .css_classes(["flash-mixer-tab"])
            .build();
        tab_track.append(&tab_out);
        tab_track.append(&tab_in);
        tab_track.append(&tab_apps);

        // Quick level preset bar
        let preset_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8) // AudioMixerMetrics.itemGap (8 pt)
            .height_request(26) // AudioMixerMetrics.presetBarHeight (26 pt)
            .valign(Align::Center)
            .build();
        let preset_lbl = Label::builder()
            .label("Quick Level:")
            .width_request(94) // AudioMixerMetrics.presetLabelWidth (94 pt)
            .xalign(0.0)
            .css_classes(["flash-mixer-btn-text"])
            .build();
        preset_row.append(&preset_lbl);

        let list_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8) // AudioMixerMetrics.rowGap (8 pt)
            .hexpand(true)
            .build();
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .vexpand(true)
            .hexpand(true)
            .child(&list_box)
            .build();

        let footer_lbl = Label::builder()
            .label("Tab Switch \u{00B7} \u{2191}\u{2193} Select \u{00B7} \u{2190}\u{2192} Volume \u{00B7} M Mute \u{00B7} Enter Default \u{00B7} Esc Close")
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .height_request(20) // AudioMixerMetrics.footerHeight (20 pt)
            .css_classes(["flash-mixer-footer"])
            .build();

        card.append(&header);
        card.append(&tab_track);
        card.append(&preset_row);
        card.append(&scroll);
        card.append(&footer_lbl);

        if monitor_override.is_some() {
            let wrap = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .hexpand(true)
                .vexpand(true)
                .halign(Align::Center)
                .valign(Align::Center)
                .build();
            wrap.append(&card);
            window.set_child(Some(&wrap));
        } else {
            window.set_child(Some(&card));
        }

        let me = Self {
            window: window.clone(),
            active_tab: Rc::new(Cell::new(AudioMixerTab::Outputs)),
            selected_idx: Rc::new(Cell::new(0)),
            snapshot: Rc::new(RefCell::new(AudioSnapshot::default())),
            tab_out: tab_out.clone(),
            tab_in: tab_in.clone(),
            tab_apps: tab_apps.clone(),
            list_box,
            footer_lbl,
            watcher: AudioWatcher::stopped(),
            demo_mode,
        };

        for &(pct, lbl) in QUICK_LEVELS {
            let b = Button::builder()
                .label(lbl)
                .width_request(52) // AudioMixerMetrics.presetButtonWidth (52 pt)
                .height_request(24) // AudioMixerMetrics.actionButtonHeight (24 pt)
                .can_focus(false)
                .css_classes(["flash-mixer-btn"])
                .build();
            let this = me.clone();
            b.connect_clicked(move |_| this.apply_quick_level(pct));
            preset_row.append(&b);
        }

        {
            let this = me.clone();
            tab_out.connect_clicked(move |_| this.switch_tab(AudioMixerTab::Outputs));
        }
        {
            let this = me.clone();
            tab_in.connect_clicked(move |_| this.switch_tab(AudioMixerTab::Inputs));
        }
        {
            let this = me.clone();
            tab_apps.connect_clicked(move |_| this.switch_tab(AudioMixerTab::Apps));
        }
        {
            let w = window.clone();
            close_btn.connect_clicked(move |_| w.close());
        }

        let key_ctrl = EventControllerKey::new();
        {
            let this = me.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, mods| this.handle_key(key, mods));
        }
        window.add_controller(key_ctrl);

        let watcher = me.watcher.clone();
        window.connect_close_request(move |_| {
            watcher.stop();
            ACTIVE_MIXER.with(|slot| {
                slot.borrow_mut().take();
            });
            glib::Propagation::Proceed
        });

        ACTIVE_MIXER.with(|slot| {
            *slot.borrow_mut() = Some(me.clone());
        });

        if demo_mode {
            me.seed_demo();
        } else {
            me.refresh();
            me.watcher.start(refresh_mixer_from_worker);
        }
        window.present();
        Ok(me)
    }

    pub fn seed_demo(&self) {
        let snap = AudioSnapshot {
            outputs: vec![
                AudioDevice {
                    index: 1,
                    name: "demo.speakers".to_owned(),
                    description: "Studio Desk Speakers".to_owned(),
                    is_output: true,
                    is_default: true,
                    volume_percent: 68,
                    muted: false,
                    transport: AudioTransport::Usb,
                },
                AudioDevice {
                    index: 2,
                    name: "demo.headphones".to_owned(),
                    description: "Reference Headphones".to_owned(),
                    is_output: true,
                    is_default: false,
                    volume_percent: 45,
                    muted: false,
                    transport: AudioTransport::Bluetooth,
                },
                AudioDevice {
                    index: 3,
                    name: "demo.hdmi".to_owned(),
                    description: "External Display HDMI".to_owned(),
                    is_output: true,
                    is_default: false,
                    volume_percent: 40,
                    muted: true,
                    transport: AudioTransport::Display,
                },
            ],
            inputs: vec![AudioDevice {
                index: 10,
                name: "demo.mic".to_owned(),
                description: "USB Condenser Microphone".to_owned(),
                is_output: false,
                is_default: true,
                volume_percent: 82,
                muted: false,
                transport: AudioTransport::Usb,
            }],
            streams: vec![
                AudioAppStream {
                    index: 100,
                    app_name: "Music Player".to_owned(),
                    media_name: "Midnight Signal".to_owned(),
                    sink_index: 1,
                    volume_percent: 72,
                    muted: false,
                },
                AudioAppStream {
                    index: 101,
                    app_name: "Web Browser".to_owned(),
                    media_name: "Conference Audio".to_owned(),
                    sink_index: 1,
                    volume_percent: 55,
                    muted: false,
                },
            ],
            default_sink_muted: false,
            default_source_muted: false,
        };
        *self.snapshot.borrow_mut() = snap;
        self.render();
    }

    pub fn refresh(&self) {
        if self.demo_mode {
            return;
        }
        crate::panel::spawn_worker("flash-audio-refresh", move || {
            let res = AudioService::read_snapshot();
            glib::MainContext::default().invoke(move || {
                with_active_mixer(move |m| match res {
                    Ok(snap) => {
                        *m.snapshot.borrow_mut() = snap;
                        m.render();
                    }
                    Err(msg) => {
                        m.footer_lbl.set_text(&msg);
                    }
                });
            });
        });
    }

    fn switch_tab(&self, tab: AudioMixerTab) {
        self.active_tab.set(tab);
        self.selected_idx.set(0);
        self.render();
    }

    fn handle_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        let fine = mods.contains(gdk::ModifierType::SHIFT_MASK);
        let step = if fine { 1 } else { 5 }; // AudioMixerMetrics.volumeFineStepPercent / volumeStepPercent
        match key {
            gdk::Key::Escape => {
                self.window.close();
                glib::Propagation::Stop
            }
            gdk::Key::Tab => {
                self.switch_tab(self.active_tab.get().next());
                glib::Propagation::Stop
            }
            gdk::Key::Down | gdk::Key::KP_Down => {
                let len = self.active_len();
                if len > 0 {
                    self.selected_idx.set((self.selected_idx.get() + 1) % len);
                    self.render();
                }
                glib::Propagation::Stop
            }
            gdk::Key::Up | gdk::Key::KP_Up => {
                let len = self.active_len();
                if len > 0 {
                    self.selected_idx
                        .set((self.selected_idx.get() + len - 1) % len);
                    self.render();
                }
                glib::Propagation::Stop
            }
            gdk::Key::Left | gdk::Key::KP_Left => {
                self.step_selected(-step);
                glib::Propagation::Stop
            }
            gdk::Key::Right | gdk::Key::KP_Right => {
                self.step_selected(step);
                glib::Propagation::Stop
            }
            gdk::Key::m | gdk::Key::M => {
                self.toggle_selected_mute();
                glib::Propagation::Stop
            }
            gdk::Key::Return | gdk::Key::KP_Enter => {
                self.set_selected_default();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    }

    fn active_len(&self) -> usize {
        let snap = self.snapshot.borrow();
        match self.active_tab.get() {
            AudioMixerTab::Outputs => snap.outputs.len(),
            AudioMixerTab::Inputs => snap.inputs.len(),
            AudioMixerTab::Apps => snap.streams.len(),
        }
    }

    fn apply_quick_level(&self, pct: u32) {
        if self.demo_mode {
            return;
        }
        let tab = self.active_tab.get();
        let idx = self.selected_idx.get();
        let snap = self.snapshot.borrow().clone();
        crate::panel::spawn_worker("flash-audio-level", move || {
            let res = match tab {
                AudioMixerTab::Outputs => snap
                    .outputs
                    .get(idx)
                    .map(|d| {
                        if pct == 0 {
                            backend::set_device_mute(true, &d.name, true)
                        } else {
                            backend::set_device_volume(true, &d.name, pct)
                        }
                    })
                    .unwrap_or(Ok(())),
                AudioMixerTab::Inputs => snap
                    .inputs
                    .get(idx)
                    .map(|d| {
                        if pct == 0 {
                            backend::set_device_mute(false, &d.name, true)
                        } else {
                            backend::set_device_volume(false, &d.name, pct)
                        }
                    })
                    .unwrap_or(Ok(())),
                AudioMixerTab::Apps => snap
                    .streams
                    .get(idx)
                    .map(|s| {
                        if pct == 0 {
                            backend::set_stream_mute(s.index, true)
                        } else {
                            backend::set_stream_volume(s.index, pct)
                        }
                    })
                    .unwrap_or(Ok(())),
            };
            match res {
                Err(e) => set_mixer_footer_from_worker(e),
                Ok(()) => refresh_mixer_from_worker(),
            }
        });
    }

    fn step_selected(&self, delta: i32) {
        let tab = self.active_tab.get();
        let idx = self.selected_idx.get();
        let cur = {
            let snap = self.snapshot.borrow();
            match tab {
                AudioMixerTab::Outputs => snap.outputs.get(idx).map(|d| d.volume_percent),
                AudioMixerTab::Inputs => snap.inputs.get(idx).map(|d| d.volume_percent),
                AudioMixerTab::Apps => snap.streams.get(idx).map(|s| s.volume_percent),
            }
        };
        if let Some(v) = cur {
            let next = (v as i32 + delta).clamp(0, 100) as u32;
            self.apply_quick_level(next.max(1));
        }
    }

    fn toggle_selected_mute(&self) {
        if self.demo_mode {
            return;
        }
        let tab = self.active_tab.get();
        let idx = self.selected_idx.get();
        let snap = self.snapshot.borrow().clone();
        crate::panel::spawn_worker("flash-audio-mute", move || {
            let res = match tab {
                AudioMixerTab::Outputs => snap
                    .outputs
                    .get(idx)
                    .map(|d| backend::set_device_mute(true, &d.name, !d.muted))
                    .unwrap_or(Ok(())),
                AudioMixerTab::Inputs => snap
                    .inputs
                    .get(idx)
                    .map(|d| backend::set_device_mute(false, &d.name, !d.muted))
                    .unwrap_or(Ok(())),
                AudioMixerTab::Apps => snap
                    .streams
                    .get(idx)
                    .map(|s| backend::set_stream_mute(s.index, !s.muted))
                    .unwrap_or(Ok(())),
            };
            match res {
                Err(e) => set_mixer_footer_from_worker(e),
                Ok(()) => refresh_mixer_from_worker(),
            }
        });
    }

    fn set_selected_default(&self) {
        if self.demo_mode {
            return;
        }
        let tab = self.active_tab.get();
        let idx = self.selected_idx.get();
        let snap = self.snapshot.borrow().clone();
        let target = match tab {
            AudioMixerTab::Outputs => snap.outputs.get(idx).map(|d| (true, d.name.clone())),
            AudioMixerTab::Inputs => snap.inputs.get(idx).map(|d| (false, d.name.clone())),
            AudioMixerTab::Apps => None,
        };
        let Some((is_out, name)) = target else {
            return;
        };
        crate::panel::spawn_worker(
            "flash-audio-default",
            move || match backend::set_default_device(is_out, &name) {
                Err(e) => set_mixer_footer_from_worker(e),
                Ok(()) => refresh_mixer_from_worker(),
            },
        );
    }

    fn render(&self) {
        let snap = self.snapshot.borrow().clone();
        let tab = self.active_tab.get();
        let sel = self.selected_idx.get();

        self.tab_out
            .set_label(&format!("Outputs ({})", snap.outputs.len()));
        self.tab_in
            .set_label(&format!("Inputs ({})", snap.inputs.len()));
        self.tab_apps
            .set_label(&format!("Apps ({})", snap.streams.len()));
        for (btn, t) in [
            (&self.tab_out, AudioMixerTab::Outputs),
            (&self.tab_in, AudioMixerTab::Inputs),
            (&self.tab_apps, AudioMixerTab::Apps),
        ] {
            if t == tab {
                btn.add_css_class("active");
            } else {
                btn.remove_css_class("active");
            }
        }

        while let Some(c) = self.list_box.first_child() {
            self.list_box.remove(&c);
        }

        match tab {
            AudioMixerTab::Outputs => {
                if snap.outputs.is_empty() {
                    self.show_empty("No output devices available");
                } else {
                    for (i, d) in snap.outputs.iter().enumerate() {
                        self.list_box.append(&self.build_device_row(i, i == sel, d));
                    }
                }
            }
            AudioMixerTab::Inputs => {
                if snap.inputs.is_empty() {
                    self.show_empty("No input devices available");
                } else {
                    for (i, d) in snap.inputs.iter().enumerate() {
                        self.list_box.append(&self.build_device_row(i, i == sel, d));
                    }
                }
            }
            AudioMixerTab::Apps => {
                if snap.streams.is_empty() {
                    self.show_empty("No active application streams");
                } else {
                    for (i, s) in snap.streams.iter().enumerate() {
                        self.list_box.append(&self.build_stream_row(i, i == sel, s));
                    }
                }
            }
        }
    }

    fn show_empty(&self, text: &str) {
        self.list_box.append(
            &Label::builder()
                .label(text)
                .halign(Align::Center)
                .valign(Align::Center)
                .margin_top(48)
                .css_classes(["flash-mixer-empty"])
                .build(),
        );
    }

    fn build_device_row(&self, idx: usize, selected: bool, dev: &AudioDevice) -> GtkBox {
        let row = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .height_request(78) // AudioMixerMetrics.rowHeight (78 pt)
            .css_classes(if selected {
                vec!["flash-mixer-row", "selected"]
            } else {
                vec!["flash-mixer-row"]
            })
            .build();

        let top = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .valign(Align::Center)
            .build();
        let name = Label::builder()
            .label(&dev.description)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-mixer-row-title"])
            .build();
        top.append(&name);

        let transport_label = dev.transport.label();
        if !transport_label.is_empty() {
            top.append(
                &Label::builder()
                    .label(transport_label)
                    .css_classes(["flash-mixer-pill", "transport"])
                    .build(),
            );
        }
        if dev.is_default {
            top.append(
                &Label::builder()
                    .label("Default")
                    .css_classes(["flash-mixer-pill", "default"])
                    .build(),
            );
        } else {
            let use_btn = Button::builder()
                .label("Use")
                .width_request(50) // AudioMixerMetrics.useButtonWidth (50 pt)
                .height_request(24) // AudioMixerMetrics.actionButtonHeight (24 pt)
                .can_focus(false)
                .css_classes(["flash-mixer-btn"])
                .build();
            let this = self.clone();
            let is_out = dev.is_output;
            let dev_name = dev.name.clone();
            use_btn.connect_clicked(move |_| {
                this.selected_idx.set(idx);
                if this.demo_mode {
                    return;
                }
                let n = dev_name.clone();
                crate::panel::spawn_worker("flash-audio-use", move || {
                    let _ = backend::set_default_device(is_out, &n);
                    refresh_mixer_from_worker();
                });
            });
            top.append(&use_btn);
        }

        let bot = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .valign(Align::Center)
            .build();
        let slider = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 1.0);
        slider.set_value(f64::from(dev.volume_percent));
        slider.set_draw_value(false);
        slider.set_hexpand(true);
        slider.add_css_class("flash-mixer-slider");

        let vol_lbl = Label::builder()
            .label(format!("{}%", dev.volume_percent))
            .width_request(40) // AudioMixerMetrics.volumeLabelWidth (40 pt)
            .xalign(1.0)
            .css_classes(["flash-mixer-volume"])
            .build();
        let mute_btn = Button::builder()
            .label(if dev.muted { "Muted" } else { "Mute" })
            .width_request(60) // AudioMixerMetrics.muteButtonWidth (60 pt)
            .height_request(24)
            .can_focus(false)
            .css_classes(if dev.muted {
                vec!["flash-mixer-btn", "muted"]
            } else {
                vec!["flash-mixer-btn"]
            })
            .build();

        {
            let lbl = vol_lbl.clone();
            let is_out = dev.is_output;
            let dev_name = dev.name.clone();
            let demo = self.demo_mode;
            slider.connect_value_changed(move |s| {
                let pct = s.value().round().clamp(0.0, 100.0) as u32;
                lbl.set_text(&format!("{pct}%"));
                if demo {
                    return;
                }
                let n = dev_name.clone();
                crate::panel::spawn_worker("flash-audio-vol", move || {
                    let _ = backend::set_device_volume(is_out, &n, pct);
                });
            });
        }
        {
            let this = self.clone();
            let is_out = dev.is_output;
            let dev_name = dev.name.clone();
            let next_mute = !dev.muted;
            mute_btn.connect_clicked(move |_| {
                if this.demo_mode {
                    return;
                }
                let n = dev_name.clone();
                crate::panel::spawn_worker("flash-audio-mute", move || {
                    let _ = backend::set_device_mute(is_out, &n, next_mute);
                    refresh_mixer_from_worker();
                });
            });
        }

        bot.append(&slider);
        bot.append(&vol_lbl);
        bot.append(&mute_btn);
        row.append(&top);
        row.append(&bot);
        row
    }

    fn build_stream_row(&self, _idx: usize, selected: bool, stream: &AudioAppStream) -> GtkBox {
        let row = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .height_request(78)
            .css_classes(if selected {
                vec!["flash-mixer-row", "selected"]
            } else {
                vec!["flash-mixer-row"]
            })
            .build();

        let top = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .valign(Align::Center)
            .build();
        let title = if stream.media_name.is_empty() {
            stream.app_name.clone()
        } else {
            format!("{} \u{00B7} {}", stream.app_name, stream.media_name)
        };
        top.append(
            &Label::builder()
                .label(&title)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(pango::EllipsizeMode::End)
                .css_classes(["flash-mixer-row-title"])
                .build(),
        );
        top.append(
            &Label::builder()
                .label("App")
                .css_classes(["flash-mixer-pill", "transport"])
                .build(),
        );

        let bot = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .valign(Align::Center)
            .build();
        let slider = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 1.0);
        slider.set_value(f64::from(stream.volume_percent));
        slider.set_draw_value(false);
        slider.set_hexpand(true);
        slider.add_css_class("flash-mixer-slider");

        let vol_lbl = Label::builder()
            .label(format!("{}%", stream.volume_percent))
            .width_request(40)
            .xalign(1.0)
            .css_classes(["flash-mixer-volume"])
            .build();
        let mute_btn = Button::builder()
            .label(if stream.muted { "Muted" } else { "Mute" })
            .width_request(60)
            .height_request(24)
            .can_focus(false)
            .css_classes(if stream.muted {
                vec!["flash-mixer-btn", "muted"]
            } else {
                vec!["flash-mixer-btn"]
            })
            .build();

        {
            let lbl = vol_lbl.clone();
            let stream_id = stream.index;
            let demo = self.demo_mode;
            slider.connect_value_changed(move |s| {
                let pct = s.value().round().clamp(0.0, 100.0) as u32;
                lbl.set_text(&format!("{pct}%"));
                if demo {
                    return;
                }
                crate::panel::spawn_worker("flash-stream-vol", move || {
                    let _ = backend::set_stream_volume(stream_id, pct);
                });
            });
        }
        {
            let this = self.clone();
            let stream_id = stream.index;
            let next_mute = !stream.muted;
            mute_btn.connect_clicked(move |_| {
                if this.demo_mode {
                    return;
                }
                crate::panel::spawn_worker("flash-stream-mute", move || {
                    let _ = backend::set_stream_mute(stream_id, next_mute);
                    refresh_mixer_from_worker();
                });
            });
        }

        bot.append(&slider);
        bot.append(&vol_lbl);
        bot.append(&mute_btn);
        row.append(&top);
        row.append(&bot);
        row
    }
}
