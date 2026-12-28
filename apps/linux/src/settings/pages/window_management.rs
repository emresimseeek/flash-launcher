//! Window Management settings page matching `WindowManagementPage.swift` using `settings::kit`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use flash_core::plugins::windows::{
    WINDOW_COMMAND_FLAG_CUSTOM, WindowAnchor, WindowCommandEntry, WindowCommandSpec, WindowLength,
    WindowUnit,
};
use gtk4::cairo;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, DrawingArea, Image, Label, Orientation, Widget};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::icons;
use crate::settings::kit;
use crate::theme;
use crate::window_ops;

const MAX_GAP_PT: i64 = 64;

#[derive(Clone)]
struct CommandDraft {
    editing_id: Option<i64>,
    name: String,
    anchor: WindowAnchor,
    width_val: String,
    width_unit: WindowUnit,
    height_val: String,
    height_unit: WindowUnit,
    offset_x_val: String,
    offset_x_unit: WindowUnit,
    offset_y_val: String,
    offset_y_unit: WindowUnit,
}

impl CommandDraft {
    fn new() -> Self {
        Self {
            editing_id: None,
            name: String::new(),
            anchor: WindowAnchor::Left,
            width_val: "60".to_owned(),
            width_unit: WindowUnit::Percent,
            height_val: "100".to_owned(),
            height_unit: WindowUnit::Percent,
            offset_x_val: "0".to_owned(),
            offset_x_unit: WindowUnit::Percent,
            offset_y_val: "0".to_owned(),
            offset_y_unit: WindowUnit::Percent,
        }
    }

    fn from_entry(entry: &WindowCommandEntry, id: i64) -> Self {
        let fmt = |v: f64| {
            if v.fract() == 0.0 {
                format!("{}", v as i64)
            } else {
                format!("{v}")
            }
        };
        let mut d = Self::new();
        d.editing_id = Some(id);
        d.name = entry.title.clone();
        if let Some(g) = entry.geometry {
            d.anchor = g.anchor;
            d.width_val = fmt(g.width.value);
            d.width_unit = g.width.unit;
            d.height_val = fmt(g.height.value);
            d.height_unit = g.height.unit;
            d.offset_x_val = fmt(g.offset_x.value);
            d.offset_x_unit = g.offset_x.unit;
            d.offset_y_val = fmt(g.offset_y.value);
            d.offset_y_unit = g.offset_y.unit;
        }
        d
    }

    fn to_spec(&self) -> Result<WindowCommandSpec, String> {
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > 64 {
            return Err("Name must be 1 to 64 characters.".to_owned());
        }
        let parse_pos = |raw: &str, label: &str| -> Result<f64, String> {
            let v: f64 = raw
                .trim()
                .parse()
                .map_err(|_| format!("{label} must be a number."))?;
            if !v.is_finite() || v <= 0.0 {
                return Err(format!("{label} must be positive."));
            }
            Ok(v)
        };
        let parse_off = |raw: &str, label: &str| -> Result<f64, String> {
            let v: f64 = raw
                .trim()
                .parse()
                .map_err(|_| format!("{label} must be a number."))?;
            if !v.is_finite() {
                return Err(format!("{label} must be a finite number."));
            }
            Ok(v)
        };
        Ok(WindowCommandSpec {
            name: name.to_owned(),
            anchor: self.anchor,
            width: WindowLength {
                value: parse_pos(&self.width_val, "Width")?,
                unit: self.width_unit,
            },
            height: WindowLength {
                value: parse_pos(&self.height_val, "Height")?,
                unit: self.height_unit,
            },
            offset_x: WindowLength {
                value: parse_off(&self.offset_x_val, "Offset X")?,
                unit: self.offset_x_unit,
            },
            offset_y: WindowLength {
                value: parse_off(&self.offset_y_val, "Offset Y")?,
                unit: self.offset_y_unit,
            },
        })
    }
}

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let note_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(4)
        .build();
    let set_note = {
        let slot = note_slot.clone();
        Rc::new(move |msg: Option<(String, bool)>| {
            while let Some(c) = slot.first_child() {
                slot.remove(&c);
            }
            if let Some((text, is_err)) = msg {
                let lbl = if is_err {
                    kit::note_error(&text)
                } else {
                    kit::note_muted(&text)
                };
                slot.append(&lbl);
            }
        })
    };

    // Placement section (Stage Manager is macOS-only and omitted on Linux).
    let (place_sec, place_card) = kit::section("Placement");
    {
        let gap = ctx.store.get_int("windows.gap");
        let ctx_c = ctx.clone();
        let note_c = set_note.clone();
        let step = kit::stepper_row(gap, 0, MAX_GAP_PT, move |val| {
            if let Err(e) = ctx_c.store.set_int("windows.gap", val) {
                note_c(Some((e, true)));
            } else {
                note_c(None);
            }
        });
        kit::card_row(
            &place_card,
            "Gap",
            Some("Space between windows (px)"),
            false,
            &step,
        );
    }
    {
        let sgap = ctx.store.get_int("windows.screen_gap");
        let ctx_c = ctx.clone();
        let note_c = set_note.clone();
        let step = kit::stepper_row(sgap, 0, MAX_GAP_PT, move |val| {
            if let Err(e) = ctx_c.store.set_int("windows.screen_gap", val) {
                note_c(Some((e, true)));
            } else {
                note_c(None);
            }
        });
        kit::card_row(
            &place_card,
            "Screen Edge Gap",
            Some("Margin at screen edges; 0 uses Gap"),
            false,
            &step,
        );
    }
    {
        let repeat = ctx.store.get_string("windows.repeat");
        let opts = vec![
            ("none".to_owned(), "Don't cycle".to_owned()),
            ("sizes".to_owned(), "Cycle sizes".to_owned()),
            ("displays".to_owned(), "Move between displays".to_owned()),
        ];
        let ctx_c = ctx.clone();
        let note_c = set_note.clone();
        let dd = kit::dropdown(&opts, &repeat, move |val| {
            if let Err(e) = ctx_c.store.set_string("windows.repeat", &val) {
                note_c(Some((e, true)));
            } else {
                note_c(None);
            }
        });
        kit::card_row(
            &place_card,
            "Repeat Action",
            Some("What pressing a half or third shortcut again does"),
            false,
            &dd,
        );
    }
    {
        kit::add_divider(&place_card);
        let actions = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .css_classes(["flash-settings-row"])
            .build();
        let ctx_s = ctx.clone();
        let note_s = set_note.clone();
        let suggested = kit::button("Use Suggested Hotkeys", move || {
            let msg = window_ops::apply_suggested_hotkeys(&ctx_s.core);
            ctx_s.rebuild_current_page();
            note_s(Some((msg, false)));
        });
        let spacer = GtkBox::builder().hexpand(true).build();
        let ctx_n = ctx.clone();
        let new_btn = kit::primary_button("New Command\u{2026}", move || {
            show_command_editor(&ctx_n, CommandDraft::new());
        });
        actions.append(&suggested);
        actions.append(&spacer);
        actions.append(&new_btn);
        place_card.append(&actions);
    }
    stack.append(&place_sec);
    stack.append(&note_slot);

    let mut hotkey_map: HashMap<String, String> = HashMap::new();
    for (combo, key) in ctx.core.hotkeys().unwrap_or_default() {
        hotkey_map.insert(key, combo);
    }
    let pal = theme::current_palette();

    // Commands section
    let (cmd_sec, cmd_card) = kit::section("Commands");
    let commands = ctx.core.window_commands().unwrap_or_default();
    for (idx, entry) in commands.iter().enumerate() {
        if idx > 0 {
            kit::add_divider(&cmd_card);
        }
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .css_classes(["flash-settings-row", "compact"])
            .build();

        let left = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::FIELD_PAD_H as i32)
            .hexpand(true)
            .halign(Align::Fill)
            .valign(Align::Center)
            .build();
        let icon_box = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .width_request(css::ROW_ICON_BOX)
            .height_request(css::ROW_ICON_BOX)
            .halign(Align::Start)
            .valign(Align::Center)
            .hexpand(false)
            .css_classes(["flash-settings-icon-box"])
            .build();
        let img = Image::builder()
            .pixel_size(12)
            .width_request(12)
            .height_request(12)
            .halign(Align::Center)
            .valign(Align::Center)
            .hexpand(true)
            .build();
        if let Some(t) = icons::ui_glyph_texture("command", pal.text_primary, 0.9, 12) {
            img.set_paintable(Some(&t));
        }
        icon_box.append(&img);
        left.append(&icon_box);

        left.append(
            &Label::builder()
                .label(&entry.title)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .css_classes(["flash-settings-row-title"])
                .build(),
        );
        row.append(&left);

        let is_custom = entry.flags & WINDOW_COMMAND_FLAG_CUSTOM != 0;
        if is_custom
            && let Some(id) = entry
                .item_key
                .rsplit_once(':')
                .and_then(|(_, s)| s.parse::<i64>().ok())
        {
            let ctx_e = ctx.clone();
            let entry_e = entry.clone();
            row.append(&kit::button("Edit\u{2026}", move || {
                show_command_editor(&ctx_e, CommandDraft::from_entry(&entry_e, id));
            }));
            let ctx_r = ctx.clone();
            let note_r = set_note.clone();
            row.append(&kit::button("Remove", move || {
                match ctx_r.core.window_command_remove(id) {
                    Ok(()) => ctx_r.rebuild_current_page(),
                    Err(e) => note_r(Some((e.to_string(), true))),
                }
            }));
        }

        let hk = hotkey_map.get(&entry.item_key).map(String::as_str);
        let ctx_h = ctx.clone();
        let key_h = entry.item_key.clone();
        let note_h = set_note.clone();
        let rec = kit::recorder_pill(hk, true, move |next| {
            let res = match next {
                Some(combo) => {
                    if let Some(conflict) = crate::hotkeys::check_live_conflict(&combo) {
                        note_h(Some((conflict, true)));
                        return;
                    }
                    ctx_h
                        .core
                        .hotkey_set(&key_h, &combo)
                        .map_err(|e| e.to_string())
                }
                None => ctx_h.core.hotkey_remove(&key_h).map_err(|e| e.to_string()),
            };
            if let Err(e) = res {
                note_h(Some((e, true)));
            } else {
                note_h(None);
            }
        });
        row.append(&rec);
        cmd_card.append(&row);
    }
    stack.append(&cmd_sec);

    // Layouts section (Minimize others is omitted because Hyprland has no honest minimize state).
    let (lay_sec, lay_card) = kit::section("Layouts");
    {
        let save_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .css_classes(["flash-settings-row"])
            .build();
        let name_ed = kit::entry("Layout name", "", 0);
        name_ed.set_hexpand(true);
        let ctx_l = ctx.clone();
        let ed_l = name_ed.clone();
        let note_l = set_note.clone();
        let save_btn = kit::button("Save Current Layout", move || {
            let name = ed_l.text().trim().to_owned();
            if name.is_empty() {
                note_l(Some(("Enter a layout name first.".to_owned(), true)));
                return;
            }
            match window_ops::save_current_layout(&ctx_l.core, &name, 0) {
                Ok((_, dropped)) => {
                    ed_l.set_text("");
                    ctx_l.rebuild_current_page();
                    if dropped > 0 {
                        note_l(Some((
                            format!("Saved layout ({dropped} window(s) skipped due to cap)."),
                            false,
                        )));
                    }
                }
                Err(e) => note_l(Some((e, true))),
            }
        });
        save_row.append(&name_ed);
        save_row.append(&save_btn);
        lay_card.append(&save_row);
    }

    let layouts = ctx.core.window_layouts().unwrap_or_default();
    if layouts.is_empty() {
        kit::add_divider(&lay_card);
        let empty = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        empty.append(&kit::note_muted("No saved layouts yet."));
        lay_card.append(&empty);
    } else {
        for layout in &layouts {
            kit::add_divider(&lay_card);
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .valign(Align::Center)
                .css_classes(["flash-settings-row", "compact"])
                .build();
            let count_txt = format!("{} ({})", layout.name, layout.entries.len());
            row.append(
                &Label::builder()
                    .label(&count_txt)
                    .xalign(0.0)
                    .hexpand(true)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .css_classes(["flash-settings-row-title"])
                    .build(),
            );
            let ctx_u = ctx.clone();
            let lname = layout.name.clone();
            let lid = layout.id;
            let note_u = set_note.clone();
            row.append(&kit::button(
                "Update",
                move || match window_ops::save_current_layout(&ctx_u.core, &lname, lid) {
                    Ok(_) => ctx_u.rebuild_current_page(),
                    Err(e) => note_u(Some((e, true))),
                },
            ));
            let ctx_rm = ctx.clone();
            let note_rm = set_note.clone();
            row.append(&kit::button("Remove", move || {
                match ctx_rm.core.window_layout_remove(lid) {
                    Ok(()) => ctx_rm.rebuild_current_page(),
                    Err(e) => note_rm(Some((e.to_string(), true))),
                }
            }));
            let hk = hotkey_map.get(&layout.item_key).map(String::as_str);
            let ctx_lh = ctx.clone();
            let lkey = layout.item_key.clone();
            let note_lh = set_note.clone();
            row.append(&kit::recorder_pill(hk, true, move |next| {
                let res = match next {
                    Some(combo) => {
                        if let Some(conflict) = crate::hotkeys::check_live_conflict(&combo) {
                            note_lh(Some((conflict, true)));
                            return;
                        }
                        ctx_lh
                            .core
                            .hotkey_set(&lkey, &combo)
                            .map_err(|e| e.to_string())
                    }
                    None => ctx_lh.core.hotkey_remove(&lkey).map_err(|e| e.to_string()),
                };
                if let Err(e) = res {
                    note_lh(Some((e, true)));
                } else {
                    note_lh(None);
                }
            }));
            lay_card.append(&row);
        }
    }
    stack.append(&lay_sec);

    // Auto-Quit section (`AutoQuitSettingsSection.swift`)
    let (aq_sec, aq_card) = kit::section("Auto-Quit");
    let aq_enabled = ctx.store.get_bool("auto_quit.enabled");
    {
        let ctx_c = ctx.clone();
        let note_c = set_note.clone();
        let sw = kit::switch(aq_enabled, move |on| {
            if let Err(e) = ctx_c.store.set_bool("auto_quit.enabled", on) {
                note_c(Some((e, true)));
            } else {
                note_c(None);
                ctx_c.rebuild_current_page();
            }
        });
        kit::card_row(
            &aq_card,
            "Quit Idle Apps",
            Some("Ask background apps to quit after they sit unused"),
            true,
            &sw,
        );
    }
    if aq_enabled {
        let mins = ctx.store.get_int("auto_quit.idle_minutes");
        let presets = [15_i64, 30, 60, 120, 240];
        let mut all_mins: Vec<i64> = presets.to_vec();
        if !all_mins.contains(&mins) {
            all_mins.push(mins);
            all_mins.sort();
        }
        let opts: Vec<(String, String)> = all_mins
            .into_iter()
            .map(|m| (m.to_string(), format!("{m} min")))
            .collect();
        let ctx_m = ctx.clone();
        let note_m = set_note.clone();
        let dd = kit::dropdown(&opts, &mins.to_string(), move |val| {
            if let Ok(n) = val.parse::<i64>() {
                if let Err(e) = ctx_m.store.set_int("auto_quit.idle_minutes", n) {
                    note_m(Some((e, true)));
                } else {
                    note_m(None);
                }
            }
        });
        kit::card_row(
            &aq_card,
            "Idle Timeout",
            Some("Unsaved documents still ask before closing"),
            true,
            &dd,
        );

        let excluded = ctx.store.get_string_list("auto_quit.excluded_apps");
        for app_id in &excluded {
            let ctx_rm = ctx.clone();
            let note_rm = set_note.clone();
            let id_rm = app_id.clone();
            let rm_btn = kit::button("Remove", move || {
                let mut next = ctx_rm.store.get_string_list("auto_quit.excluded_apps");
                next.retain(|v| v != &id_rm);
                match ctx_rm
                    .store
                    .set_string_list("auto_quit.excluded_apps", &next)
                {
                    Ok(()) => {
                        note_rm(None);
                        ctx_rm.rebuild_current_page();
                    }
                    Err(e) => note_rm(Some((e, true))),
                }
            });
            kit::card_row(&aq_card, app_id, None, true, &rm_btn);
        }

        let add_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        let ed = kit::entry("Window class / App ID", "", css::ROW_FIELD_WIDTH as i32);
        ed.set_hexpand(true);
        let ctx_a = ctx.clone();
        let note_a = set_note.clone();
        let ed_a = ed.clone();
        let add_btn = kit::button("Add", move || {
            let val = ed_a.text().trim().to_owned();
            if val.is_empty() {
                return;
            }
            let mut next = ctx_a.store.get_string_list("auto_quit.excluded_apps");
            if !next.contains(&val) {
                next.push(val);
            }
            match ctx_a
                .store
                .set_string_list("auto_quit.excluded_apps", &next)
            {
                Ok(()) => {
                    note_a(None);
                    ctx_a.rebuild_current_page();
                }
                Err(e) => note_a(Some((e, true))),
            }
        });
        add_row.append(&ed);
        add_row.append(&add_btn);
        kit::add_divider(&aq_card);
        aq_card.append(&add_row);
    }
    stack.append(&aq_sec);

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn show_command_editor(ctx: &Rc<SettingsContext>, initial: CommandDraft) {
    let title = if initial.editing_id.is_some() {
        "Edit Window Command"
    } else {
        "New Window Command"
    };
    let draft = Rc::new(RefCell::new(initial.clone()));
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();

    let name_ed = kit::entry("Name", &initial.name, 0);
    {
        let d = draft.clone();
        name_ed.connect_changed(move |e| d.borrow_mut().name = e.text().to_string());
    }
    body.append(&name_ed);

    // Live placement preview
    let preview = DrawingArea::builder()
        .content_height(110)
        .hexpand(true)
        .build();
    {
        let d = draft.clone();
        preview.set_draw_func(move |_, cr, w, h| draw_preview(cr, w, h, &d.borrow()));
    }
    body.append(&preview);

    // 3x3 anchor grid
    let anchor_rows: [[(WindowAnchor, &str); 3]; 3] = [
        [
            (WindowAnchor::TopLeft, "TL"),
            (WindowAnchor::Top, "T"),
            (WindowAnchor::TopRight, "TR"),
        ],
        [
            (WindowAnchor::Left, "L"),
            (WindowAnchor::Center, "C"),
            (WindowAnchor::Right, "R"),
        ],
        [
            (WindowAnchor::BottomLeft, "BL"),
            (WindowAnchor::Bottom, "B"),
            (WindowAnchor::BottomRight, "BR"),
        ],
    ];
    let anchor_btns: Rc<RefCell<Vec<(WindowAnchor, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    let grid = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(4)
        .halign(Align::Center)
        .build();
    for r in anchor_rows {
        let hbox = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(4)
            .build();
        for (anc, lbl) in r {
            let btn = Button::builder()
                .label(lbl)
                .width_request(44)
                .css_classes(if anc == initial.anchor {
                    vec!["flash-settings-btn", "primary"]
                } else {
                    vec!["flash-settings-btn"]
                })
                .build();
            let d = draft.clone();
            let btns = anchor_btns.clone();
            let pv = preview.clone();
            btn.connect_clicked(move |_| {
                d.borrow_mut().anchor = anc;
                for (a, b) in btns.borrow().iter() {
                    if *a == anc {
                        b.add_css_class("primary");
                    } else {
                        b.remove_css_class("primary");
                    }
                }
                pv.queue_draw();
            });
            anchor_btns.borrow_mut().push((anc, btn.clone()));
            hbox.append(&btn);
        }
        grid.append(&hbox);
    }
    body.append(&grid);

    let add_len_row = |label: &str,
                       val: &str,
                       unit: WindowUnit,
                       apply_val: Rc<dyn Fn(String)>,
                       apply_unit: Rc<dyn Fn(WindowUnit)>| {
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        row.append(
            &Label::builder()
                .label(label)
                .width_request(80)
                .xalign(0.0)
                .css_classes(["flash-settings-row-title"])
                .build(),
        );
        let ed = kit::entry(label, val, 0);
        ed.set_hexpand(true);
        let pv = preview.clone();
        ed.connect_changed(move |e| {
            apply_val(e.text().to_string());
            pv.queue_draw();
        });
        let unit_str = if unit == WindowUnit::Percent {
            "pct"
        } else {
            "px"
        };
        let opts = vec![
            ("pct".to_owned(), "%".to_owned()),
            ("px".to_owned(), "px".to_owned()),
        ];
        let pv2 = preview.clone();
        let dd = kit::dropdown(&opts, unit_str, move |v| {
            apply_unit(if v == "pct" {
                WindowUnit::Percent
            } else {
                WindowUnit::Points
            });
            pv2.queue_draw();
        });
        row.append(&ed);
        row.append(&dd);
        body.append(&row);
    };

    {
        let d = draft.clone();
        let d2 = draft.clone();
        add_len_row(
            "Width",
            &initial.width_val,
            initial.width_unit,
            Rc::new(move |s| d.borrow_mut().width_val = s),
            Rc::new(move |u| d2.borrow_mut().width_unit = u),
        );
    }
    {
        let d = draft.clone();
        let d2 = draft.clone();
        add_len_row(
            "Height",
            &initial.height_val,
            initial.height_unit,
            Rc::new(move |s| d.borrow_mut().height_val = s),
            Rc::new(move |u| d2.borrow_mut().height_unit = u),
        );
    }
    {
        let d = draft.clone();
        let d2 = draft.clone();
        add_len_row(
            "Offset X",
            &initial.offset_x_val,
            initial.offset_x_unit,
            Rc::new(move |s| d.borrow_mut().offset_x_val = s),
            Rc::new(move |u| d2.borrow_mut().offset_x_unit = u),
        );
    }
    {
        let d = draft.clone();
        let d2 = draft.clone();
        add_len_row(
            "Offset Y",
            &initial.offset_y_val,
            initial.offset_y_unit,
            Rc::new(move |s| d.borrow_mut().offset_y_val = s),
            Rc::new(move |u| d2.borrow_mut().offset_y_unit = u),
        );
    }

    let err_lbl = kit::note_error("");
    err_lbl.set_visible(false);
    body.append(&err_lbl);

    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::End)
        .build();
    let ctx_c = ctx.clone();
    footer.append(&kit::button("Cancel", move || ctx_c.sheets.dismiss()));

    let ctx_s = ctx.clone();
    let d_save = draft.clone();
    let editing = Cell::new(initial.editing_id);
    let err_s = err_lbl.clone();
    footer.append(&kit::primary_button("Save", move || {
        let spec = match d_save.borrow().to_spec() {
            Ok(s) => s,
            Err(e) => {
                err_s.set_label(&e);
                err_s.set_visible(true);
                return;
            }
        };
        let res = match editing.get() {
            Some(id) => ctx_s
                .core
                .window_command_update(id, &spec)
                .map_err(|e| e.to_string()),
            None => ctx_s
                .core
                .window_command_add(&spec)
                .map(|_| ())
                .map_err(|e| e.to_string()),
        };
        match res {
            Ok(()) => {
                ctx_s.sheets.dismiss();
                ctx_s.rebuild_current_page();
            }
            Err(e) => {
                err_s.set_label(&e);
                err_s.set_visible(true);
            }
        }
    }));
    body.append(&footer);

    ctx.sheets.show(title, &body);
}

fn draw_preview(cr: &cairo::Context, width: i32, height: i32, draft: &CommandDraft) {
    let pal = theme::current_palette();
    let w = f64::from(width.max(1));
    let h = f64::from(height.max(1));
    let (br, bg, bb) = crate::icons::rgb_tuple(pal.fill_control);
    cr.set_source_rgba(br, bg, bb, 1.0);
    cr.rectangle(0.0, 0.0, w, h);
    let _ = cr.fill();

    let pad = 6.0;
    let sw = (w - pad * 2.0).max(1.0);
    let sh = (h - pad * 2.0).max(1.0);
    let Ok(spec) = draft.to_spec() else {
        return;
    };
    let resolve = |len: WindowLength, extent: f64| match len.unit {
        WindowUnit::Percent => extent * (len.value / 100.0),
        WindowUnit::Points => len.value / 1920.0 * extent,
    };
    let rw = resolve(spec.width, sw).clamp(2.0, sw);
    let rh = resolve(spec.height, sh).clamp(2.0, sh);
    const START: f64 = 0.0;
    const MID: f64 = 0.5;
    const END: f64 = 1.0;
    let (ax, ay) = match spec.anchor {
        WindowAnchor::TopLeft => (START, START),
        WindowAnchor::Top => (MID, START),
        WindowAnchor::TopRight => (END, START),
        WindowAnchor::Left => (START, MID),
        WindowAnchor::Center => (MID, MID),
        WindowAnchor::Right => (END, MID),
        WindowAnchor::BottomLeft => (START, END),
        WindowAnchor::Bottom => (MID, END),
        WindowAnchor::BottomRight => (END, END),
    };
    let ox = resolve(spec.offset_x, sw);
    let oy = resolve(spec.offset_y, sh);
    let x = pad + (sw - rw) * ax + ox;
    let y = pad + (sh - rh) * ay + oy;

    let (ar, ag, ab) = crate::icons::rgb_tuple(pal.accent_fill);
    cr.set_source_rgba(ar, ag, ab, 0.85);
    cr.rectangle(x, y, rw, rh);
    let _ = cr.fill();
}
