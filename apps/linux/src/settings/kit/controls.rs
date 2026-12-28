//! Interactive Stitch-style controls for the Settings kit.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, EventControllerKey, Image, Label, MenuButton, Orientation,
    Popover, Scale, ScrolledWindow, TextView, Widget,
};

use crate::settings::{css, icons, lists};
use crate::theme::{self, AccentChoice, ThemeChoice};
use crate::tokens;

/// Monochrome/accent pill toggle (`StitchToggle`, 40x24 with 20px knob).
pub fn switch(initial: bool, on_toggle: impl Fn(bool) + 'static) -> Button {
    let active = Rc::new(Cell::new(initial));
    let btn = Button::builder()
        .can_focus(true)
        .valign(Align::Center)
        .halign(Align::End)
        .css_classes(if initial {
            vec!["flash-settings-switch", "on"]
        } else {
            vec!["flash-settings-switch"]
        })
        .build();
    let track = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .hexpand(false)
        .vexpand(false)
        .halign(Align::Fill)
        .valign(Align::Center)
        .build();
    // Fixed-size circle inside an expanding alignment box so the knob never stretches.
    let holder = GtkBox::builder()
        .width_request(css::TOGGLE_KNOB as i32)
        .height_request(css::TOGGLE_KNOB as i32)
        .hexpand(false)
        .vexpand(false)
        .css_classes(["flash-settings-switch-knob"])
        .build();
    let align_box = GtkBox::builder()
        .hexpand(true)
        .halign(if initial { Align::End } else { Align::Start })
        .valign(Align::Center)
        .build();
    align_box.append(&holder);
    track.append(&align_box);
    btn.set_child(Some(&track));

    let btn_cb = btn.clone();
    let knob_cb = align_box;
    let active_cb = active.clone();
    btn.connect_clicked(move |_| {
        let next = !active_cb.get();
        active_cb.set(next);
        if next {
            btn_cb.add_css_class("on");
            knob_cb.set_halign(Align::End);
        } else {
            btn_cb.remove_css_class("on");
            knob_cb.set_halign(Align::Start);
        }
        on_toggle(next);
    });
    btn
}

/// Segmented pill selector (`StitchSegmentedControl`).
pub fn segmented_control(
    options: &[(&str, &str)],
    selected: &str,
    on_select: impl Fn(String) + 'static,
) -> GtkBox {
    let container = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SEGMENTED_PAD as i32)
        .valign(Align::Center)
        .css_classes(["flash-settings-segmented"])
        .build();

    let buttons: Rc<RefCell<Vec<(String, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    let cb = Rc::new(on_select);

    for &(value, label) in options {
        let is_active = value == selected;
        let btn = Button::builder()
            .label(label)
            .css_classes(if is_active {
                vec!["flash-settings-seg-btn", "active"]
            } else {
                vec!["flash-settings-seg-btn"]
            })
            .build();
        let val_owned = value.to_owned();
        let buttons_cb = buttons.clone();
        let cb_clone = cb.clone();
        btn.connect_clicked(move |_| {
            for (v, b) in buttons_cb.borrow().iter() {
                if v == &val_owned {
                    b.add_css_class("active");
                } else {
                    b.remove_css_class("active");
                }
            }
            cb_clone(val_owned.clone());
        });
        buttons.borrow_mut().push((value.to_owned(), btn.clone()));
        container.append(&btn);
    }
    container
}

/// Secondary pill button (`StitchPillButton`).
pub fn button(label: &str, on_click: impl Fn() + 'static) -> Button {
    let btn = Button::builder()
        .label(label)
        .valign(Align::Center)
        .css_classes(["flash-settings-btn"])
        .build();
    btn.connect_clicked(move |_| on_click());
    btn
}

/// Inverted high-contrast primary pill button (`StitchPrimaryButtonStyle`).
pub fn primary_button(label: &str, on_click: impl Fn() + 'static) -> Button {
    let btn = Button::builder()
        .label(label)
        .valign(Align::Center)
        .css_classes(["flash-settings-btn", "primary"])
        .build();
    btn.connect_clicked(move |_| on_click());
    btn
}

/// Danger-tinted plain text button (used for Clear Learned History).
pub fn danger_text_button(label: &str, on_click: impl Fn() + 'static) -> Button {
    let btn = Button::builder()
        .label(label)
        .valign(Align::Center)
        .css_classes(["flash-settings-text-btn", "danger"])
        .build();
    btn.connect_clicked(move |_| on_click());
    btn
}

/// Borderless popover dropdown (`StitchMenuPicker` / `StitchMenuPillLabel`).
pub fn dropdown(
    options: &[(String, String)],
    selected: &str,
    on_select: impl Fn(String) + 'static,
) -> MenuButton {
    let current_label = options
        .iter()
        .find(|(v, _)| v == selected)
        .map_or(selected, |(_, l)| l.as_str())
        .to_owned();

    let palette = theme::current_palette();
    let label_w = Label::builder()
        .label(&current_label)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .valign(Align::Center)
        .build();
    let chevron = Image::builder()
        .pixel_size(11)
        .width_request(11)
        .height_request(11)
        .valign(Align::Center)
        .build();
    if let Some(tex) = icons::ui_glyph_texture("chevron-down", palette.text_secondary, 1.0, 11) {
        chevron.set_paintable(Some(&tex));
    }

    let inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::TINY_GAP as i32)
        .valign(Align::Center)
        .build();
    inner.append(&label_w);
    inner.append(&chevron);

    let popover = Popover::builder()
        .has_arrow(false)
        .css_classes(["flash-settings-popover"])
        .build();
    let list = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(2)
        .width_request(180)
        .build();

    let menu_btn = MenuButton::builder()
        .valign(Align::Center)
        .popover(&popover)
        .css_classes(["flash-settings-dropdown-btn"])
        .build();
    menu_btn.set_child(Some(&inner));

    let cb = Rc::new(on_select);
    for (val, text) in options {
        let item = Button::builder()
            .css_classes(if val == selected {
                vec!["flash-settings-menu-item", "selected"]
            } else {
                vec!["flash-settings-menu-item"]
            })
            .build();
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .hexpand(true)
            .build();
        let lbl = Label::builder()
            .label(text)
            .xalign(0.0)
            .hexpand(true)
            .build();
        row.append(&lbl);
        if val == selected {
            let chk = Image::builder()
                .pixel_size(12)
                .width_request(12)
                .height_request(12)
                .build();
            if let Some(tex) = icons::ui_glyph_texture("check", palette.accent_fill, 1.0, 12) {
                chk.set_paintable(Some(&tex));
            }
            row.append(&chk);
        }
        item.set_child(Some(&row));

        let pop_cb = popover.clone();
        let val_owned = val.clone();
        let lbl_owned = text.clone();
        let label_target = label_w.clone();
        let cb_clone = cb.clone();
        item.connect_clicked(move |_| {
            label_target.set_label(&lbl_owned);
            pop_cb.popdown();
            cb_clone(val_owned.clone());
        });
        list.append(&item);
    }
    popover.set_child(Some(&list));
    menu_btn
}

/// Theme picker dropdown with swatch discs and grouped "Dark Themes" / "Light Themes" sections (`ThemePicker.swift`).
pub fn theme_dropdown(
    current: ThemeChoice,
    system_dark: bool,
    on_select: impl Fn(ThemeChoice) + 'static,
) -> MenuButton {
    let palette = theme::current_palette();
    let (bg, acc, stroke) = current.preview_colors(system_dark);
    let swatch = Image::builder()
        .pixel_size(14)
        .width_request(14)
        .height_request(14)
        .valign(Align::Center)
        .build();
    if let Some(tex) = icons::theme_swatch_texture(bg, acc, stroke, 14) {
        swatch.set_paintable(Some(&tex));
    }
    let label_w = Label::builder()
        .label(current.display_name())
        .valign(Align::Center)
        .build();
    let chevron = Image::builder()
        .pixel_size(10)
        .width_request(10)
        .height_request(10)
        .valign(Align::Center)
        .build();
    if let Some(tex) = icons::ui_glyph_texture("chevron-down", palette.text_secondary, 1.0, 10) {
        chevron.set_paintable(Some(&tex));
    }

    let inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SMALL_GAP as i32)
        .valign(Align::Center)
        .build();
    inner.append(&swatch);
    inner.append(&label_w);
    inner.append(&chevron);

    let popover = Popover::builder()
        .has_arrow(false)
        .css_classes(["flash-settings-popover"])
        .build();
    let menu = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(0)
        .width_request(css::THEME_MENU_WIDTH as i32)
        .build();

    let cb = Rc::new(on_select);
    let add_item = |target: &GtkBox, mode: ThemeChoice| {
        let is_sel = mode == current;
        let item = Button::builder()
            .css_classes(if is_sel {
                vec!["flash-settings-menu-item", "selected"]
            } else {
                vec!["flash-settings-menu-item"]
            })
            .build();
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SIDEBAR_ICON_LABEL_GAP as i32)
            .hexpand(true)
            .build();
        let (mbg, macc, mstroke) = mode.preview_colors(system_dark);
        let sw = Image::builder()
            .pixel_size(14)
            .width_request(14)
            .height_request(14)
            .build();
        if let Some(tex) = icons::theme_swatch_texture(mbg, macc, mstroke, 14) {
            sw.set_paintable(Some(&tex));
        }
        row.append(&sw);
        row.append(
            &Label::builder()
                .label(mode.display_name())
                .xalign(0.0)
                .hexpand(true)
                .build(),
        );
        if is_sel {
            let chk = Image::builder()
                .pixel_size(12)
                .width_request(12)
                .height_request(12)
                .build();
            if let Some(tex) = icons::ui_glyph_texture("check", palette.accent_fill, 1.0, 12) {
                chk.set_paintable(Some(&tex));
            }
            row.append(&chk);
        }
        item.set_child(Some(&row));

        let pop_cb = popover.clone();
        let cb_clone = cb.clone();
        item.connect_clicked(move |_| {
            pop_cb.popdown();
            cb_clone(mode);
        });
        target.append(&item);
    };

    // System choice at top
    add_item(&menu, ThemeChoice::System);
    let sep0 = GtkBox::builder()
        .height_request(1)
        .margin_top(css::THEME_MENU_PAD as i32)
        .margin_bottom(css::THEME_MENU_PAD as i32)
        .css_classes(["flash-settings-divider"])
        .build();
    menu.append(&sep0);

    menu.append(
        &Label::builder()
            .label("Dark Themes")
            .xalign(0.0)
            .css_classes(["flash-settings-menu-section"])
            .build(),
    );
    for &mode in ThemeChoice::DARK_THEMES {
        add_item(&menu, mode);
    }

    let sep1 = GtkBox::builder()
        .height_request(1)
        .margin_top(css::THEME_MENU_PAD as i32)
        .margin_bottom(css::THEME_MENU_PAD as i32)
        .css_classes(["flash-settings-divider"])
        .build();
    menu.append(&sep1);

    menu.append(
        &Label::builder()
            .label("Light Themes")
            .xalign(0.0)
            .css_classes(["flash-settings-menu-section"])
            .build(),
    );
    for &mode in ThemeChoice::LIGHT_THEMES {
        add_item(&menu, mode);
    }

    popover.set_child(Some(&menu));
    let btn = MenuButton::builder()
        .valign(Align::Center)
        .popover(&popover)
        .css_classes(["flash-settings-dropdown-btn", "pill"])
        .build();
    btn.set_child(Some(&inner));
    btn
}

/// Colour swatch dots (`AccentSwatchRow`).
pub fn accent_dots(current: AccentChoice, on_select: impl Fn(AccentChoice) + 'static) -> GtkBox {
    let palette = theme::current_palette();
    let colors: Vec<(String, String, u32)> = AccentChoice::ALL
        .iter()
        .map(|choice| {
            (
                choice.as_setting().to_owned(),
                choice.display_name().to_owned(),
                choice.swatch_rgb(palette.theme_default_accent, palette.dark),
            )
        })
        .collect();
    color_dots(&colors, current.as_setting(), move |raw| {
        on_select(AccentChoice::from_setting(&raw));
    })
}

/// Generic colour dot picker row.
pub fn color_dots(
    items: &[(String, String, u32)],
    selected: &str,
    on_select: impl Fn(String) + 'static,
) -> GtkBox {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(tokens::space::S as i32)
        .valign(Align::Center)
        .build();
    let buttons: Rc<RefCell<Vec<(String, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    let cb = Rc::new(on_select);
    let swatch_px = tokens::settings::SWATCH_SIZE as i32;

    // Individual dot fills are applied via tiny per-dot CSS provider keyed by widget name?
    // Even cleaner: Cairo circle texture inside each button, so zero inline CSS injection is needed!
    for (id, tooltip, rgb) in items {
        let btn = Button::builder()
            .tooltip_text(tooltip.as_str())
            .width_request(swatch_px)
            .height_request(swatch_px)
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(if id == selected {
                vec!["flash-settings-swatch", "selected"]
            } else {
                vec!["flash-settings-swatch"]
            })
            .build();
        let dot_px = swatch_px - 4;
        if let Some(tex) = icons::theme_swatch_texture(*rgb, *rgb, *rgb, dot_px) {
            let img = Image::builder()
                .paintable(&tex)
                .pixel_size(dot_px)
                .width_request(dot_px)
                .height_request(dot_px)
                .halign(Align::Center)
                .valign(Align::Center)
                .build();
            btn.set_child(Some(&img));
        }

        let id_owned = id.clone();
        let btns_cb = buttons.clone();
        let cb_clone = cb.clone();
        btn.connect_clicked(move |_| {
            for (item_id, b) in btns_cb.borrow().iter() {
                if item_id == &id_owned {
                    b.add_css_class("selected");
                } else {
                    b.remove_css_class("selected");
                }
            }
            cb_clone(id_owned.clone());
        });
        buttons.borrow_mut().push((id.clone(), btn.clone()));
        row.append(&btn);
    }
    row
}

/// Numeric stepper (`StitchStepperRow`: `−` value `+`).
pub fn stepper_row(value: i64, min: i64, max: i64, on_change: impl Fn(i64) + 'static) -> GtkBox {
    let current = Rc::new(Cell::new(value.clamp(min, max)));
    let wrap = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SMALL_GAP as i32)
        .valign(Align::Center)
        .css_classes(["flash-settings-stepper"])
        .build();

    let minus = Button::builder()
        .label("\u{2212}")
        .sensitive(current.get() > min)
        .css_classes(["flash-settings-stepper-btn"])
        .build();
    let val_lbl = Label::builder()
        .label(current.get().to_string())
        .halign(Align::Center)
        .css_classes(["flash-settings-stepper-val"])
        .build();
    let plus = Button::builder()
        .label("+")
        .sensitive(current.get() < max)
        .css_classes(["flash-settings-stepper-btn"])
        .build();

    let cb = Rc::new(on_change);
    {
        let cur = current.clone();
        let lbl = val_lbl.clone();
        let minus_b = minus.clone();
        let plus_b = plus.clone();
        let cb_c = cb.clone();
        minus.connect_clicked(move |_| {
            let next = (cur.get() - 1).max(min);
            if next != cur.get() {
                cur.set(next);
                lbl.set_label(&next.to_string());
                minus_b.set_sensitive(next > min);
                plus_b.set_sensitive(next < max);
                cb_c(next);
            }
        });
    }
    {
        let cur = current.clone();
        let lbl = val_lbl.clone();
        let minus_b = minus.clone();
        let plus_b = plus.clone();
        let cb_c = cb.clone();
        plus.connect_clicked(move |_| {
            let next = (cur.get() + 1).min(max);
            if next != cur.get() {
                cur.set(next);
                lbl.set_label(&next.to_string());
                minus_b.set_sensitive(next > min);
                plus_b.set_sensitive(next < max);
                cb_c(next);
            }
        });
    }

    wrap.append(&minus);
    wrap.append(&val_lbl);
    wrap.append(&plus);
    wrap
}

/// Horizontal slider with tabular value label.
#[allow(dead_code)]
pub fn slider_row(
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    on_change: impl Fn(f64) + 'static,
) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .build();
    let scale = Scale::with_range(Orientation::Horizontal, min, max, step);
    scale.set_value(value.clamp(min, max));
    scale.set_width_request(140);
    scale.add_css_class("flash-settings-slider");
    let lbl = Label::builder()
        .label(format!("{:.0}", scale.value()))
        .css_classes(["flash-settings-stepper-val"])
        .build();
    let lbl_cb = lbl.clone();
    scale.connect_value_changed(move |s| {
        let v = s.value();
        lbl_cb.set_label(&format!("{v:.0}"));
        on_change(v);
    });
    wrap.append(&scale);
    wrap.append(&lbl);
    wrap
}

/// Single-line text input (`StitchInputFieldStyle`).
pub fn entry(placeholder: &str, value: &str, width: i32) -> Entry {
    let e = Entry::builder()
        .placeholder_text(placeholder)
        .text(value)
        .has_frame(false)
        .css_classes(["flash-settings-entry"])
        .build();
    if width > 0 {
        e.set_width_request(width);
    }
    e
}

/// Inline search input (`StitchSearchField`).
pub fn search_field(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) + 'static,
) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .hexpand(true)
        .valign(Align::Center)
        .css_classes(["flash-settings-entry"])
        .build();
    let palette = theme::current_palette();
    let icon = Image::builder()
        .pixel_size(13)
        .width_request(13)
        .height_request(13)
        .build();
    if let Some(tex) = icons::ui_glyph_texture("search", palette.text_secondary, 1.0, 13) {
        icon.set_paintable(Some(&tex));
    }
    let e = Entry::builder()
        .placeholder_text(placeholder)
        .text(value)
        .has_frame(false)
        .hexpand(true)
        .build();
    e.connect_changed(move |ed| on_change(ed.text().to_string()));
    wrap.append(&icon);
    wrap.append(&e);
    wrap
}

/// Multi-line plain text editor inside a scrolled frame (`PlainSnippetTextEditor`).
pub fn multiline_entry(
    value: &str,
    min_height: i32,
    max_height: i32,
) -> (ScrolledWindow, TextView) {
    let tv = TextView::builder()
        .wrap_mode(gtk4::WrapMode::WordChar)
        .top_margin(8)
        .bottom_margin(8)
        .left_margin(10)
        .right_margin(10)
        .accepts_tab(false)
        .css_classes(["flash-settings-textview"])
        .build();
    tv.buffer().set_text(value);
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .min_content_height(min_height)
        .max_content_height(max_height)
        .propagate_natural_height(true)
        .css_classes(["flash-settings-textview"])
        .child(&tv)
        .build();
    (scroll, tv)
}

/// Monospace keycap badge (`StitchKeycapBadge`).
pub fn keycap_badge(text: &str) -> Label {
    Label::builder()
        .label(text)
        .halign(Align::Center)
        .valign(Align::Center)
        .css_classes(["flash-settings-keycap"])
        .build()
}

/// Scrollable list container with minimum height (`List` inside a settings card).
#[allow(dead_code)]
pub fn list_box(min_height: i32, content: &impl IsA<Widget>) -> ScrolledWindow {
    ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .min_content_height(min_height)
        .overlay_scrolling(true)
        .hexpand(true)
        .vexpand(true)
        .css_classes(["flash-settings-scroll"])
        .child(content)
        .build()
}

/// Shortcut recorder pill (`StitchRecorderPill`). Stores combos via callback; `None` clears.
pub fn recorder_pill(
    combo: Option<&str>,
    allow_clear: bool,
    on_record: impl Fn(Option<String>) + 'static,
) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::TINY_GAP as i32)
        .valign(Align::Center)
        .css_classes(["flash-settings-recorder"])
        .build();

    let recording = Rc::new(Cell::new(false));
    let current: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(
        combo.filter(|s| !s.is_empty()).map(str::to_owned),
    ));
    let on_record = Rc::new(on_record);

    let main_btn = Button::builder()
        .can_focus(true)
        .css_classes(["flash-settings-recorder-btn"])
        .build();
    let content = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::TINY_GAP as i32)
        .valign(Align::Center)
        .build();
    main_btn.set_child(Some(&content));
    wrap.append(&main_btn);

    let clear_btn = Button::builder()
        .visible(allow_clear && current.borrow().is_some())
        .css_classes(["flash-settings-pin-btn"])
        .tooltip_text("Clear shortcut")
        .build();
    let pal = theme::current_palette();
    let x_img = Image::builder()
        .pixel_size(10)
        .width_request(10)
        .height_request(10)
        .build();
    if let Some(tex) = icons::ui_glyph_texture("x", pal.text_secondary, 1.0, 10) {
        x_img.set_paintable(Some(&tex));
    }
    clear_btn.set_child(Some(&x_img));
    if allow_clear {
        wrap.append(&clear_btn);
    }

    let render = {
        let content = content.clone();
        let wrap = wrap.clone();
        let recording = recording.clone();
        let current = current.clone();
        let clear_btn = clear_btn.clone();
        Rc::new(move || {
            while let Some(c) = content.first_child() {
                content.remove(&c);
            }
            if recording.get() {
                wrap.add_css_class("recording");
                content.append(&Label::builder().label("Press keys\u{2026}").build());
                clear_btn.set_visible(false);
            } else {
                wrap.remove_css_class("recording");
                let cur = current.borrow();
                if let Some(ref c) = *cur {
                    for tok in lists::combo_tokens(c) {
                        content.append(&keycap_badge(&tok));
                    }
                    clear_btn.set_visible(allow_clear);
                } else {
                    content.append(
                        &Label::builder()
                            .label("Record")
                            .css_classes(["flash-settings-row-desc"])
                            .build(),
                    );
                    clear_btn.set_visible(false);
                }
            }
        })
    };
    render();

    {
        let rec = recording.clone();
        let render = render.clone();
        let btn_focus = main_btn.clone();
        main_btn.connect_clicked(move |_| {
            let next = !rec.get();
            rec.set(next);
            render();
            if next {
                btn_focus.grab_focus();
            }
        });
    }

    {
        let rec = recording.clone();
        let cur = current.clone();
        let render = render.clone();
        let on_rec = on_record.clone();
        clear_btn.connect_clicked(move |_| {
            rec.set(false);
            *cur.borrow_mut() = None;
            render();
            on_rec(None);
        });
    }

    let key_ctrl = EventControllerKey::new();
    key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
    {
        let rec = recording.clone();
        let cur = current.clone();
        let render = render.clone();
        let on_rec = on_record.clone();
        key_ctrl.connect_key_pressed(move |_, keyval, _, mods| {
            if !rec.get() {
                return glib::Propagation::Proceed;
            }
            if keyval == gtk4::gdk::Key::Escape {
                rec.set(false);
                render();
                return glib::Propagation::Stop;
            }
            if keyval == gtk4::gdk::Key::BackSpace || keyval == gtk4::gdk::Key::Delete {
                rec.set(false);
                if allow_clear {
                    *cur.borrow_mut() = None;
                    render();
                    on_rec(None);
                } else {
                    render();
                }
                return glib::Propagation::Stop;
            }
            if let Some(combo) = lists::key_event_to_combo(keyval, mods) {
                rec.set(false);
                if crate::hotkeys::check_live_conflict(&combo).is_some() {
                    render();
                    on_rec(Some(combo));
                    return glib::Propagation::Stop;
                }
                *cur.borrow_mut() = Some(combo.clone());
                render();
                on_rec(Some(combo));
            }
            glib::Propagation::Stop
        });
    }
    main_btn.add_controller(key_ctrl);

    wrap
}

pub fn note_error(text: &str) -> Label {
    Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .css_classes(["flash-settings-note-error"])
        .build()
}

pub fn note_muted(text: &str) -> Label {
    Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .css_classes(["flash-settings-note-muted"])
        .build()
}
