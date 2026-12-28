//! Floating Bluetooth Audio Quick-Connect & Battery HUD (`BluetoothHudOverlay.swift` / `BluetoothHudMetrics`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use flash_core::plugins::bluetooth::classify_device;
use gtk4::gdk;
use gtk4::glib;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, Label, Orientation, PolicyType, ScrolledWindow,
    Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use super::bluetooth::{BluetoothDevice, BluetoothService, BluetoothSnapshot};
use crate::monitor;

/// `BluetoothHudMetrics`: panelWidth 380, panelHeight 352, screenMargin 20.
pub const PANEL_WIDTH: i32 = 380;
pub const PANEL_HEIGHT: i32 = 352;
pub const SCREEN_MARGIN: i32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BluetoothHudFilter {
    All,
    Connected,
    Audio,
}

#[derive(Clone)]
pub struct BluetoothHudOverlay {
    service: BluetoothService,
    filter: Rc<Cell<BluetoothHudFilter>>,
    snapshot: Rc<RefCell<BluetoothSnapshot>>,
    title_lbl: Label,
    tab_all: Button,
    tab_conn: Button,
    tab_audio: Button,
    list_box: GtkBox,
    demo_mode: bool,
}

thread_local! {
    static ACTIVE_BT_HUD: RefCell<Option<BluetoothHudOverlay>> = const { RefCell::new(None) };
}

fn with_active_bt_hud(f: impl FnOnce(&BluetoothHudOverlay) + 'static) {
    ACTIVE_BT_HUD.with(|slot| {
        if let Some(h) = slot.borrow().clone() {
            f(&h);
        }
    });
}

fn refresh_bt_hud_from_worker() {
    glib::MainContext::default().invoke(|| {
        with_active_bt_hud(|h| h.refresh());
    });
}

impl BluetoothHudOverlay {
    pub fn show(
        app: &Application,
        monitor_override: Option<&str>,
        demo_mode: bool,
    ) -> Result<Self, String> {
        let window = Window::builder()
            .application(app)
            .title("Bluetooth HUD")
            .decorated(false)
            .resizable(false)
            .default_width(PANEL_WIDTH)
            .default_height(PANEL_HEIGHT)
            .css_classes(["flash-bthud-window"])
            .build();

        if let Some(mon_name) = monitor_override {
            window.init_layer_shell();
            window.set_layer(Layer::Overlay);
            window.set_namespace(Some("flash-bluetooth-hud"));
            window.set_keyboard_mode(KeyboardMode::None);
            window.set_anchor(Edge::Top, true);
            window.set_anchor(Edge::Right, true);
            window.set_margin(Edge::Top, SCREEN_MARGIN);
            window.set_margin(Edge::Right, SCREEN_MARGIN);
            window.set_exclusive_zone(-1);
            if let Some(display) = gdk::Display::default() {
                let info = monitor::resolve_monitor(&display, Some(mon_name))?;
                window.set_monitor(Some(&info.monitor));
            }
        }

        let card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8) // BluetoothHudMetrics.rowGap (8 pt)
            .width_request(PANEL_WIDTH)
            .height_request(PANEL_HEIGHT)
            .css_classes(["flash-bthud-card"])
            .build();

        let header = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6) // BluetoothHudMetrics.itemGap (6 pt)
            .height_request(22) // BluetoothHudMetrics.headerHeight (22 pt)
            .valign(Align::Center)
            .build();
        let title_lbl = Label::builder()
            .label("Bluetooth HUD")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-bthud-title"])
            .build();
        let refresh_btn = Button::builder()
            .label("\u{21BB}")
            .width_request(22) // BluetoothHudMetrics.iconButtonWidth (22 pt)
            .height_request(22)
            .can_focus(false)
            .css_classes(["flash-bthud-btn"])
            .build();
        let close_btn = Button::builder()
            .label("\u{00D7}")
            .width_request(22)
            .height_request(22)
            .can_focus(false)
            .css_classes(["flash-bthud-btn"])
            .build();
        header.append(&title_lbl);
        header.append(&refresh_btn);
        header.append(&close_btn);

        let filters = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .homogeneous(true)
            .height_request(24) // BluetoothHudMetrics.filterHeight (24 pt)
            .build();
        let tab_all = Button::builder()
            .label("All")
            .can_focus(false)
            .css_classes(["flash-bthud-tab", "active"])
            .build();
        let tab_conn = Button::builder()
            .label("Connected")
            .can_focus(false)
            .css_classes(["flash-bthud-tab"])
            .build();
        let tab_audio = Button::builder()
            .label("Audio")
            .can_focus(false)
            .css_classes(["flash-bthud-tab"])
            .build();
        filters.append(&tab_all);
        filters.append(&tab_conn);
        filters.append(&tab_audio);

        let list_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .hexpand(true)
            .build();
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .vexpand(true)
            .child(&list_box)
            .build();

        card.append(&header);
        card.append(&filters);
        card.append(&scroll);
        window.set_child(Some(&card));

        let me = Self {
            service: BluetoothService::new(),
            filter: Rc::new(Cell::new(BluetoothHudFilter::All)),
            snapshot: Rc::new(RefCell::new(BluetoothSnapshot::default())),
            title_lbl,
            tab_all: tab_all.clone(),
            tab_conn: tab_conn.clone(),
            tab_audio: tab_audio.clone(),
            list_box,
            demo_mode,
        };

        for (btn, flt) in [
            (tab_all, BluetoothHudFilter::All),
            (tab_conn, BluetoothHudFilter::Connected),
            (tab_audio, BluetoothHudFilter::Audio),
        ] {
            let this = me.clone();
            btn.connect_clicked(move |_| {
                this.filter.set(flt);
                this.render();
            });
        }
        {
            let this = me.clone();
            refresh_btn.connect_clicked(move |_| this.refresh());
        }
        {
            let w = window.clone();
            close_btn.connect_clicked(move |_| w.close());
        }

        window.connect_close_request(|_| {
            ACTIVE_BT_HUD.with(|slot| {
                slot.borrow_mut().take();
            });
            glib::Propagation::Proceed
        });
        ACTIVE_BT_HUD.with(|slot| {
            *slot.borrow_mut() = Some(me.clone());
        });

        if demo_mode {
            me.seed_demo();
        } else {
            me.refresh();
        }
        window.present();
        Ok(me)
    }

    pub fn seed_demo(&self) {
        let snap = BluetoothSnapshot {
            status: flash_core::abi_monitor::RadioStatus {
                power: flash_core::abi_monitor::RadioPower::On,
                access: flash_core::abi_monitor::RadioAccess::Allowed,
            },
            devices: vec![
                BluetoothDevice {
                    object_path: "/demo/1".to_owned(),
                    address: "AA:BB:CC:11:22:01".to_owned(),
                    name: "Studio Headphones".to_owned(),
                    connected: true,
                    class_major: 0x04,
                    class_minor: 0x06,
                    battery_percent: Some(84),
                },
                BluetoothDevice {
                    object_path: "/demo/2".to_owned(),
                    address: "AA:BB:CC:11:22:02".to_owned(),
                    name: "Travel Mouse".to_owned(),
                    connected: true,
                    class_major: 0x05,
                    class_minor: 0x20,
                    battery_percent: Some(15),
                },
                BluetoothDevice {
                    object_path: "/demo/3".to_owned(),
                    address: "AA:BB:CC:11:22:03".to_owned(),
                    name: "Compact Keyboard".to_owned(),
                    connected: false,
                    class_major: 0x05,
                    class_minor: 0x10,
                    battery_percent: Some(62),
                },
            ],
            error: None,
        };
        *self.snapshot.borrow_mut() = snap;
        self.render();
    }

    pub fn refresh(&self) {
        if self.demo_mode {
            return;
        }
        let svc = self.service.clone();
        crate::panel::spawn_worker("flash-bt-hud", move || {
            let snap = svc.read_snapshot();
            glib::MainContext::default().invoke(move || {
                with_active_bt_hud(move |h| {
                    *h.snapshot.borrow_mut() = snap;
                    h.render();
                });
            });
        });
    }

    fn render(&self) {
        let snap = self.snapshot.borrow().clone();
        let active_filter = self.filter.get();

        let conn_count = snap.devices.iter().filter(|d| d.connected).count();
        self.title_lbl.set_text(&format!(
            "Bluetooth HUD \u{00B7} {conn_count}/{}",
            snap.devices.len()
        ));

        for (btn, f) in [
            (&self.tab_all, BluetoothHudFilter::All),
            (&self.tab_conn, BluetoothHudFilter::Connected),
            (&self.tab_audio, BluetoothHudFilter::Audio),
        ] {
            if f == active_filter {
                btn.add_css_class("active");
            } else {
                btn.remove_css_class("active");
            }
        }

        while let Some(c) = self.list_box.first_child() {
            self.list_box.remove(&c);
        }

        let visible: Vec<&BluetoothDevice> = snap
            .devices
            .iter()
            .filter(|d| match active_filter {
                BluetoothHudFilter::All => true,
                BluetoothHudFilter::Connected => d.connected,
                BluetoothHudFilter::Audio => d.is_audio(),
            })
            .collect();

        if visible.is_empty() {
            let msg = snap
                .error
                .as_deref()
                .unwrap_or("No matching Bluetooth devices");
            self.list_box.append(
                &Label::builder()
                    .label(msg)
                    .halign(Align::Center)
                    .margin_top(48)
                    .css_classes(["flash-bthud-meta"])
                    .build(),
            );
            return;
        }

        for dev in visible {
            self.list_box.append(&self.build_row(dev));
        }
    }

    fn build_row(&self, dev: &BluetoothDevice) -> GtkBox {
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6) // BluetoothHudMetrics.itemGap (6 pt)
            .height_request(46) // BluetoothHudMetrics.rowHeight (46 pt)
            .valign(Align::Center)
            .css_classes(["flash-bthud-row"])
            .build();

        let text_col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(1)
            .hexpand(true)
            .valign(Align::Center)
            .build();
        text_col.append(
            &Label::builder()
                .label(&dev.name)
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .css_classes(["flash-bthud-row-title"])
                .build(),
        );
        let (kind_word, _) = classify_device(dev.class_major, dev.class_minor);
        let state_word = if dev.connected { "Connected" } else { "Paired" };
        let meta = if kind_word.is_empty() {
            state_word.to_owned()
        } else {
            format!("{state_word} \u{00B7} {kind_word}")
        };
        text_col.append(
            &Label::builder()
                .label(&meta)
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .css_classes(if dev.connected {
                    vec!["flash-bthud-meta", "connected"]
                } else {
                    vec!["flash-bthud-meta"]
                })
                .build(),
        );
        row.append(&text_col);

        if let Some(pct) = dev.battery_percent {
            row.append(
                &Label::builder()
                    .label(format!("{pct}%"))
                    .width_request(64) // BluetoothHudMetrics.batteryBadgeWidth (64 pt)
                    .height_request(20) // BluetoothHudMetrics.batteryBadgeHeight (20 pt)
                    .xalign(0.5)
                    .valign(Align::Center)
                    .css_classes(if dev.is_low_battery() {
                        vec!["flash-bthud-badge", "low"]
                    } else {
                        vec!["flash-bthud-badge", "ok"]
                    })
                    .build(),
            );
        }

        let action_btn = Button::builder()
            .label(if dev.connected {
                "Disconnect"
            } else {
                "Connect"
            })
            .width_request(80) // BluetoothHudMetrics.actionButtonWidth (80 pt)
            .height_request(24) // BluetoothHudMetrics.buttonHeight (24 pt)
            .can_focus(false)
            .css_classes(if dev.connected {
                vec!["flash-bthud-btn"]
            } else {
                vec!["flash-bthud-btn", "connect"]
            })
            .build();
        let this = self.clone();
        let addr = dev.address.clone();
        let next_conn = !dev.connected;
        action_btn.connect_clicked(move |_| {
            if this.demo_mode {
                return;
            }
            let svc = this.service.clone();
            let a = addr.clone();
            crate::panel::spawn_worker("flash-bt-toggle", move || {
                let _ = svc.set_connection(&a, next_conn);
                refresh_bt_hud_from_worker();
            });
        });
        row.append(&action_btn);
        row
    }
}
