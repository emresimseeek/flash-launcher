//! Standalone QR code overlay matching `apps/mac/Flash/Sources/FlashKit/Launcher/QRCodeView.swift`
//! and `QRRenderer` (`Clipboard/QRTools.swift`).

use std::cell::RefCell;
use std::rc::Rc;

use flash_core::qr::{self, QrCode};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, DrawingArea, Label, Orientation};

use crate::qr_media;
use crate::tokens;

/// `StitchClipArgsMetrics.standaloneQRSide` (188 pt), `standaloneCardWidth` (340 pt).
const STANDALONE_QR_SIDE: i32 = 188;
const STANDALONE_CARD_WIDTH: i32 = 340;

#[derive(Clone)]
pub struct QrCallbacks {
    pub on_copy_png: Rc<dyn Fn(glib::Bytes)>,
    pub on_copy_text: Rc<dyn Fn(String)>,
    pub on_close: Rc<dyn Fn()>,
}

/// Overlay widget displaying an encoded QR code with Copy Image, Save Image…, and Copy Text actions.
pub struct QrView {
    pub root: GtkBox,
    image: DrawingArea,
    draw_code: Rc<RefCell<Option<QrCode>>>,
    version_label: Label,
    caption_label: Label,
    copy_png_btn: Button,
    save_btn: Button,
    copy_text_btn: Button,
    state: Rc<RefCell<QrState>>,
    pub is_open: bool,
}

#[derive(Default)]
struct QrState {
    text: String,
    png: Option<glib::Bytes>,
}

impl QrView {
    pub fn new(callbacks: QrCallbacks) -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .halign(Align::Fill)
            .valign(Align::Fill)
            .visible(false)
            .css_classes(["flash-overlay-scrim"])
            .build();

        let center = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .halign(Align::Center)
            .valign(Align::Center)
            .vexpand(true)
            .build();

        let card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .width_request(STANDALONE_CARD_WIDTH)
            .spacing(tokens::space::M as i32)
            .css_classes(["flash-qr-card"])
            .build();

        let header = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .hexpand(true)
            .build();
        let eyebrow = Label::builder()
            .label("QR CODE")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-qr-eyebrow"])
            .build();
        let version_label = Label::builder()
            .label("")
            .xalign(1.0)
            .css_classes(["flash-qr-version"])
            .build();
        header.append(&eyebrow);
        header.append(&version_label);

        let plate = GtkBox::builder()
            .halign(Align::Center)
            .valign(Align::Center)
            .width_request(STANDALONE_QR_SIDE)
            .height_request(STANDALONE_QR_SIDE)
            .hexpand(false)
            .vexpand(false)
            .css_classes(["flash-qr-plate"])
            .build();
        let qr_inner = STANDALONE_QR_SIDE - 2 * 10; // StitchClipArgsMetrics.qrPlatePad = 10
        let draw_code: Rc<RefCell<Option<QrCode>>> = Rc::new(RefCell::new(None));
        let image = DrawingArea::builder()
            .content_width(qr_inner)
            .content_height(qr_inner)
            .halign(Align::Center)
            .valign(Align::Center)
            .hexpand(false)
            .vexpand(false)
            .build();
        let code_for_draw = draw_code.clone();
        image.set_draw_func(move |_, cr, width, height| {
            let guard = code_for_draw.borrow();
            let Some(code) = guard.as_ref() else {
                return;
            };
            let size = code.size as usize;
            let modules = code.modules.as_bytes();
            if size == 0 || modules.len() != size * size {
                return;
            }
            let total = (size + 2 * qr_media::QR_QUIET_MODULES) as f64;
            let side = f64::from(width.min(height));
            let cell = side / total;
            let ox = (f64::from(width) - side) * 0.5;
            let oy = (f64::from(height) - side) * 0.5;
            let fg = tokens::color::qr::MODULE.rgb(true);
            cr.set_source_rgb(
                f64::from((fg >> 16) & 0xFF) / 255.0,
                f64::from((fg >> 8) & 0xFF) / 255.0,
                f64::from(fg & 0xFF) / 255.0,
            );
            for row in 0..size {
                for col in 0..size {
                    if modules[row * size + col] != b'1' {
                        continue;
                    }
                    let x = ox + (col + qr_media::QR_QUIET_MODULES) as f64 * cell;
                    let y = oy + (row + qr_media::QR_QUIET_MODULES) as f64 * cell;
                    cr.rectangle(x, y, cell + 0.2, cell + 0.2);
                }
            }
            let _ = cr.fill();
        });
        plate.append(&image);

        let caption_label = Label::builder()
            .label("Scan with a phone camera or copy PNG")
            .halign(Align::Center)
            .css_classes(["flash-qr-caption"])
            .build();

        let buttons = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .halign(Align::Center)
            .spacing(tokens::space::S as i32)
            .build();
        let copy_png_btn = Button::builder()
            .label("Copy Image")
            .css_classes(["flash-pill-btn", "primary"])
            .build();
        let save_btn = Button::builder()
            .label("Save Image\u{2026}")
            .css_classes(["flash-pill-btn"])
            .build();
        let copy_text_btn = Button::builder()
            .label("Copy Text")
            .css_classes(["flash-pill-btn"])
            .build();
        buttons.append(&copy_png_btn);
        buttons.append(&save_btn);
        buttons.append(&copy_text_btn);

        card.append(&header);
        card.append(&plate);
        card.append(&caption_label);
        card.append(&buttons);
        center.append(&card);
        root.append(&center);

        let state = Rc::new(RefCell::new(QrState::default()));

        let st_copy = state.clone();
        let cb_copy = callbacks.on_copy_png.clone();
        copy_png_btn.connect_clicked(move |_| {
            let png = st_copy.borrow().png.clone();
            if let Some(bytes) = png {
                cb_copy(bytes);
            }
        });

        let st_text = state.clone();
        let cb_text = callbacks.on_copy_text.clone();
        copy_text_btn.connect_clicked(move |_| {
            let text = st_text.borrow().text.clone();
            if !text.is_empty() {
                cb_text(text);
            }
        });

        let st_save = state.clone();
        let root_for_dialog = root.clone();
        save_btn.connect_clicked(move |_| {
            let Some(bytes) = st_save.borrow().png.clone() else {
                return;
            };
            if let Some(parent) = root_for_dialog
                .root()
                .and_then(|r| r.downcast::<gtk4::Window>().ok())
            {
                qr_media::prompt_save_png(&parent, bytes.to_vec());
            }
        });

        let click_bg = gtk4::GestureClick::new();
        let cb_close = callbacks.on_close.clone();
        click_bg.connect_pressed(move |_, _, _, _| {
            let cb = cb_close.clone();
            glib::idle_add_local_once(move || cb());
        });
        root.add_controller(click_bg);

        let card_click = gtk4::GestureClick::new();
        card_click.set_propagation_phase(gtk4::PropagationPhase::Bubble);
        card_click.connect_pressed(|g, _, _, _| {
            g.set_state(gtk4::EventSequenceState::Claimed);
        });
        card.add_controller(card_click);

        Self {
            root,
            image,
            draw_code,
            version_label,
            caption_label,
            copy_png_btn,
            save_btn,
            copy_text_btn,
            state,
            is_open: false,
        }
    }

    pub fn show(&mut self, text: &str) -> Result<(), String> {
        let code = qr::encode(text).map_err(|e| format!("Could not encode QR code: {e}"))?;
        let png = glib::Bytes::from_owned(qr_media::render_qr_png(&code, 512));
        *self.draw_code.borrow_mut() = Some(code.clone());
        self.image.queue_draw();
        self.version_label.set_label(&format!(
            "v{} \u{00b7} {}\u{00d7}{}",
            code.version, code.size, code.size
        ));
        self.caption_label
            .set_label("Scan with a phone camera or copy PNG");
        {
            let mut st = self.state.borrow_mut();
            st.text = text.to_owned();
            st.png = Some(png);
        }
        self.copy_png_btn.set_sensitive(true);
        self.save_btn.set_sensitive(true);
        self.copy_text_btn.set_sensitive(!text.is_empty());
        self.root.set_visible(true);
        self.is_open = true;
        Ok(())
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.root.set_visible(false);
        *self.draw_code.borrow_mut() = None;
        self.image.queue_draw();
        let mut st = self.state.borrow_mut();
        st.text.clear();
        st.png = None;
    }

    pub fn current_png(&self) -> Option<glib::Bytes> {
        self.state.borrow().png.clone()
    }

    #[expect(dead_code, reason = "kept for copy/keyboard callers")]
    pub fn current_text(&self) -> String {
        self.state.borrow().text.clone()
    }
}
