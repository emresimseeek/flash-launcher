//! Shared Stitch-style GTK4 controls used exclusively by every Settings page.
//! Matches `apps/mac/Flash/Sources/FlashKit/Settings/StitchSettingsKit.swift` and `ThemePicker.swift`.

pub mod controls;

#[allow(unused_imports)]
pub use controls::{
    accent_dots, button, color_dots, danger_text_button, dropdown, entry, keycap_badge, list_box,
    multiline_entry, note_error, note_muted, primary_button, recorder_pill, search_field,
    segmented_control, slider_row, stepper_row, switch, theme_dropdown,
};

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation, PolicyType, ScrolledWindow, Widget};

use crate::settings::css;

/// Scrollable centered container matching `SettingsPageLayout` + `StitchGeneralTab` max-width framing.
pub fn page_scroll(max_width: i32, content: &impl IsA<Widget>) -> ScrolledWindow {
    let holder = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .hexpand(true)
        .halign(Align::Center)
        .build();
    holder.append(&capped_box(max_width, content));

    let pad = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .css_classes(["flash-settings-content"])
        .build();
    pad.append(&holder);

    ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .propagate_natural_width(false)
        .overlay_scrolling(true)
        .hexpand(true)
        .vexpand(true)
        .css_classes(["flash-settings-scroll"])
        .child(&pad)
        .build()
}

/// Returns a vertical container capped to `max_width` that shrinks cleanly on narrow windows.
pub fn capped_box(max_width: i32, child: &impl IsA<Widget>) -> gtk4::Box {
    let b = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::CARD_GAP as i32)
        .hexpand(true)
        .halign(Align::Fill)
        .build();
    b.set_layout_manager(Some(MaxWidthLayout::new(max_width)));
    b.append(child);
    b
}

/// A tiny `BoxLayout`-like GObject subclass isn't needed; `size_allocate` wrapper using `gtk4::DrawingArea`?
/// Instead, use `gtk4::glib::subclass` for a clean 30-line `MaxWidthBin`? Even simpler:
/// use a 1-child `BinLayout` subclass with `measure` capped to `max_width`!
mod max_width_imp {
    use std::cell::Cell;

    use gtk4::glib;
    use gtk4::prelude::*;
    use gtk4::subclass::prelude::*;

    #[derive(Default)]
    pub struct MaxWidthLayout {
        pub max_width: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MaxWidthLayout {
        const NAME: &'static str = "FlashMaxWidthLayout";
        type Type = super::MaxWidthLayout;
        type ParentType = gtk4::LayoutManager;
    }

    impl ObjectImpl for MaxWidthLayout {}

    impl LayoutManagerImpl for MaxWidthLayout {
        fn measure(
            &self,
            widget: &gtk4::Widget,
            orientation: gtk4::Orientation,
            for_size: i32,
        ) -> (i32, i32, i32, i32) {
            let max_w = self.max_width.get();
            let Some(child) = widget.first_child() else {
                return (0, 0, -1, -1);
            };
            if orientation == gtk4::Orientation::Horizontal {
                let (_min, _nat, min_b, nat_b) = child.measure(orientation, for_size);
                // Keep min width 0 so wide cards shrink cleanly inside narrow panes without pushing the window.
                (0, max_w, min_b, nat_b)
            } else {
                let effective = if for_size > 0 {
                    for_size.min(max_w)
                } else {
                    max_w
                };
                child.measure(orientation, effective)
            }
        }

        fn allocate(&self, widget: &gtk4::Widget, width: i32, height: i32, baseline: i32) {
            if let Some(child) = widget.first_child() {
                child.allocate(width, height, baseline, None);
            }
        }
    }
}

gtk4::glib::wrapper! {
    pub struct MaxWidthLayout(ObjectSubclass<max_width_imp::MaxWidthLayout>)
        @extends gtk4::LayoutManager;
}

impl MaxWidthLayout {
    pub fn new(max_width: i32) -> Self {
        use gtk4::subclass::prelude::ObjectSubclassIsExt;
        let obj: Self = gtk4::glib::Object::new();
        obj.imp().max_width.set(max_width);
        obj
    }
}

/// Bin layout manager that never propagates child min/natural sizes to the window,
/// keeping the Settings window width strictly owned by the shell across every page.
mod no_propagate_imp {
    use gtk4::glib;
    use gtk4::prelude::*;
    use gtk4::subclass::prelude::*;

    #[derive(Default)]
    pub struct NoPropagateLayout;

    #[glib::object_subclass]
    impl ObjectSubclass for NoPropagateLayout {
        const NAME: &'static str = "FlashNoPropagateLayout";
        type Type = super::NoPropagateLayout;
        type ParentType = gtk4::LayoutManager;
    }

    impl ObjectImpl for NoPropagateLayout {}

    impl LayoutManagerImpl for NoPropagateLayout {
        fn measure(
            &self,
            _widget: &gtk4::Widget,
            _orientation: gtk4::Orientation,
            _for_size: i32,
        ) -> (i32, i32, i32, i32) {
            (0, 0, -1, -1)
        }

        fn allocate(&self, widget: &gtk4::Widget, width: i32, height: i32, baseline: i32) {
            if let Some(child) = widget.first_child() {
                child.allocate(width, height, baseline, None);
            }
        }
    }
}

gtk4::glib::wrapper! {
    pub struct NoPropagateLayout(ObjectSubclass<no_propagate_imp::NoPropagateLayout>)
        @extends gtk4::LayoutManager;
}

impl NoPropagateLayout {
    pub fn new() -> Self {
        gtk4::glib::Object::new()
    }
}

/// Vertical stack for sections/cards on a settings page.
pub fn page_stack() -> GtkBox {
    GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::CARD_GAP as i32)
        .hexpand(true)
        .build()
}

/// Grouped glass card (`StitchGlassCard`).
pub fn card() -> GtkBox {
    GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(0)
        .hexpand(true)
        .css_classes(["flash-settings-card"])
        .build()
}

/// Appends a horizontal hairline divider to a card (`StitchDivider`).
pub fn add_divider(card_box: &GtkBox) {
    let div = GtkBox::builder()
        .hexpand(true)
        .height_request(1)
        .css_classes(["flash-settings-divider"])
        .build();
    card_box.append(&div);
}

/// Titled section above one card (`StitchSettingsSection`).
pub fn section(title: &str) -> (GtkBox, GtkBox) {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .hexpand(true)
        .build();
    let label = Label::builder()
        .label(title)
        .xalign(0.0)
        .css_classes(["flash-settings-section-title"])
        .build();
    let card_box = card();
    wrap.append(&label);
    wrap.append(&card_box);
    (wrap, card_box)
}

/// Standard settings row: title + optional description on the left, trailing control on the right.
pub fn row(
    title: &str,
    description: Option<&str>,
    compact: bool,
    control: &impl IsA<Widget>,
) -> GtkBox {
    let row_box = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SHEET_SPACING as i32)
        .valign(Align::Center)
        .hexpand(true)
        .css_classes(if compact {
            vec!["flash-settings-row", "compact"]
        } else {
            vec!["flash-settings-row"]
        })
        .build();

    let text_col = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::TINY_GAP as i32)
        .hexpand(true)
        .valign(Align::Center)
        .build();

    let title_lbl = Label::builder()
        .label(title)
        .xalign(0.0)
        .wrap(true)
        .css_classes(["flash-settings-row-title"])
        .build();
    text_col.append(&title_lbl);

    if let Some(desc) = description
        && !desc.is_empty()
    {
        let desc_lbl = Label::builder()
            .label(desc)
            .xalign(0.0)
            .wrap(true)
            .css_classes(["flash-settings-row-desc"])
            .build();
        text_col.append(&desc_lbl);
    }

    row_box.append(&text_col);
    control.as_ref().set_valign(Align::Center);
    row_box.append(control);
    row_box
}

/// Convenience helper: appends a row to a card, adding a hairline divider before it if non-empty.
pub fn card_row(
    card_box: &GtkBox,
    title: &str,
    description: Option<&str>,
    compact: bool,
    control: &impl IsA<Widget>,
) {
    if card_box.first_child().is_some() {
        add_divider(card_box);
    }
    card_box.append(&row(title, description, compact, control));
}

/// Shows a modal-like sheet centered inside an `Overlay` host, matching macOS `.sheet`.
pub struct SheetHost {
    overlay: gtk4::Overlay,
    active_scrim: std::cell::RefCell<Option<gtk4::Widget>>,
}

impl SheetHost {
    pub fn new(overlay: gtk4::Overlay) -> std::rc::Rc<Self> {
        std::rc::Rc::new(Self {
            overlay,
            active_scrim: std::cell::RefCell::new(None),
        })
    }

    pub fn dismiss(&self) {
        if let Some(old) = self.active_scrim.borrow_mut().take() {
            self.overlay.remove_overlay(&old);
        }
    }

    pub fn is_open(&self) -> bool {
        self.active_scrim.borrow().is_some()
    }

    pub fn show(&self, title: &str, body: &impl IsA<Widget>) {
        self.dismiss();
        let scrim = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .halign(Align::Fill)
            .valign(Align::Fill)
            .css_classes(["flash-settings-sheet-backdrop"])
            .build();

        let dialog = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::SHEET_SPACING as i32)
            .width_request(css::SHEET_WIDTH)
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-settings-sheet"])
            .build();

        let title_lbl = Label::builder()
            .label(title)
            .xalign(0.0)
            .css_classes(["flash-settings-sheet-title"])
            .build();
        dialog.append(&title_lbl);
        dialog.append(body);

        let center_wrap = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .vexpand(true)
            .valign(Align::Center)
            .halign(Align::Center)
            .build();
        center_wrap.append(&dialog);
        scrim.append(&center_wrap);

        // Stop clicks on the scrim from reaching underlying rows.
        let click = gtk4::GestureClick::new();
        click.connect_pressed(|gesture, _, _, _| {
            gesture.set_state(gtk4::EventSequenceState::Claimed);
        });
        scrim.add_controller(click);

        self.overlay.add_overlay(&scrim);
        self.overlay.set_measure_overlay(&scrim, false);
        *self.active_scrim.borrow_mut() = Some(scrim.upcast());
    }
}

/// Extension module header card (`StitchExtensionsTab` top card).
pub fn module_header_card(
    icon_widget: &impl IsA<Widget>,
    title: &str,
    description: &str,
) -> GtkBox {
    let c = card();
    let inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::CARD_PAD_V as i32)
        .valign(Align::Center)
        .css_classes(["flash-settings-row"])
        .build();
    icon_widget.as_ref().set_valign(Align::Center);
    inner.append(icon_widget);

    let text = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::TINY_GAP as i32)
        .hexpand(true)
        .valign(Align::Center)
        .build();

    let title_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .build();
    title_row.append(
        &Label::builder()
            .label(title)
            .xalign(0.0)
            .css_classes(["flash-settings-module-title"])
            .build(),
    );
    title_row.append(
        &Label::builder()
            .label("Built-in")
            .css_classes(["flash-settings-badge"])
            .build(),
    );
    text.append(&title_row);
    text.append(
        &Label::builder()
            .label(description)
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .css_classes(["flash-settings-row-desc"])
            .build(),
    );
    inner.append(&text);
    c.append(&inner);
    c
}
