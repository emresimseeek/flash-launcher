//! General reusable form renderer for `flash_pages::form::CompiledForm`.
//! Matches `apps/mac/Flash/Sources/FlashKit/Pages/FormView.swift` (`StitchPagesMetrics`):
//! vertical label-above-field stack, pill toggle switch, flat dropdown, bottom hairline submit bar.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use flash_pages::form::{
    CompiledField, CompiledForm, FIELD_FLAG_DEFAULT_ON, FIELD_FLAG_REQUIRED, FieldError, FieldKind,
};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DropDown, Entry, Label, Orientation, PasswordEntry, PolicyType,
    ScrolledWindow, StringList, TextView, WrapMode,
};

use crate::tokens;

/// `StitchPagesMetrics.formFieldGap` (14 pt).
const FORM_FIELD_GAP: i32 = 14;
/// `StitchPagesMetrics.formLabelGap` (6 pt).
const FORM_LABEL_GAP: i32 = 6;

#[derive(Clone)]
pub struct FormCallbacks {
    pub on_submit: Rc<dyn Fn(BTreeMap<String, String>)>,
    pub on_cancel: Rc<dyn Fn()>,
}

enum FieldControl {
    Entry(Entry),
    Password(PasswordEntry),
    TextArea(TextView),
    Toggle(Rc<Cell<bool>>),
    Choice {
        dropdown: DropDown,
        values: Vec<String>,
    },
    Static,
}

/// Interactive form surface rendered inside the launcher panel.
pub struct FormView {
    pub root: GtkBox,
    fields_box: GtkBox,
    submit_btn: Button,
    cancel_btn: Button,
    form_error: Label,
    controls: Vec<(String, u32, FieldControl, Label)>,
    pub is_open: bool,
    callbacks: FormCallbacks,
}

impl FormView {
    pub fn new(callbacks: FormCallbacks) -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(0)
            .hexpand(true)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-form-root"])
            .build();

        let form_error = Label::builder()
            .label("")
            .xalign(0.0)
            .wrap(true)
            .visible(false)
            .css_classes(["flash-form-error"])
            .build();

        let fields_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(FORM_FIELD_GAP)
            .hexpand(true)
            .css_classes(["flash-form-scroll-content"])
            .build();

        let scroll_inner = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(0)
            .hexpand(true)
            .build();
        scroll_inner.append(&form_error);
        scroll_inner.append(&fields_box);

        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .hexpand(true)
            .vexpand(true)
            .child(&scroll_inner)
            .build();

        let divider = GtkBox::builder()
            .hexpand(true)
            .height_request(tokens::launcher::DIVIDER_WIDTH as i32)
            .css_classes(["flash-form-divider"])
            .build();

        let buttons = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .halign(Align::End)
            .spacing(tokens::space::S as i32)
            .css_classes(["flash-form-submit-bar"])
            .build();
        let cancel_btn = Button::builder()
            .label("Cancel")
            .css_classes(["flash-form-cancel-btn"])
            .build();
        let submit_btn = Button::builder()
            .label("Submit")
            .css_classes(["flash-form-submit-btn"])
            .build();
        buttons.append(&cancel_btn);
        buttons.append(&submit_btn);

        root.append(&scroll);
        root.append(&divider);
        root.append(&buttons);

        let cb_cancel = callbacks.on_cancel.clone();
        cancel_btn.connect_clicked(move |_| {
            let cb = cb_cancel.clone();
            glib::idle_add_local_once(move || cb());
        });

        Self {
            root,
            fields_box,
            submit_btn,
            cancel_btn,
            form_error,
            controls: Vec::new(),
            is_open: false,
            callbacks,
        }
    }

    pub fn show_form(&mut self, form: &CompiledForm) {
        while let Some(child) = self.fields_box.first_child() {
            self.fields_box.remove(&child);
        }
        self.controls.clear();
        self.form_error.set_visible(false);
        self.form_error.set_label("");
        let submit_label = if form.submit_title.is_empty() {
            "Submit"
        } else {
            &form.submit_title
        };

        let first_focus: Rc<RefCell<Option<gtk4::Widget>>> = Rc::new(RefCell::new(None));
        for field in &form.fields {
            let (section, control, err_lbl, focus_widget) = build_field_section(field);
            if first_focus.borrow().is_none()
                && let Some(w) = focus_widget
            {
                *first_focus.borrow_mut() = Some(w);
            }
            self.fields_box.append(&section);
            self.controls
                .push((field.id.clone(), field.field_no, control, err_lbl));
        }

        // Rebind submit click to capture current values snapshot via idle dispatch.
        let values_fn = self.snapshot_closure();
        let cb_submit = self.callbacks.on_submit.clone();
        let new_btn = Button::builder()
            .label(submit_label)
            .css_classes(["flash-form-submit-btn"])
            .build();
        new_btn.connect_clicked(move |_| {
            let values = values_fn();
            let cb = cb_submit.clone();
            glib::idle_add_local_once(move || cb(values));
        });
        if let Some(parent) = self
            .submit_btn
            .parent()
            .and_then(|p| p.downcast::<GtkBox>().ok())
        {
            parent.remove(&self.submit_btn);
            parent.append(&new_btn);
            self.submit_btn = new_btn;
        }
        let _ = &self.cancel_btn;

        self.root.set_visible(true);
        self.is_open = true;
        if let Some(w) = first_focus.borrow().as_ref() {
            w.grab_focus();
            if let Some(entry) = w.downcast_ref::<Entry>() {
                entry.select_region(-1, -1);
                entry.set_position(-1);
            }
        }
    }

    pub fn set_errors(&self, errors: &[FieldError]) {
        self.form_error.set_visible(false);
        self.form_error.set_label("");
        for (_, _, _, lbl) in &self.controls {
            lbl.set_visible(false);
            lbl.set_label("");
        }
        for err in errors {
            if let Some((_, _, _, lbl)) = self
                .controls
                .iter()
                .find(|(_, no, _, _)| *no == err.field_no)
            {
                lbl.set_label(&err.message);
                lbl.set_visible(true);
            } else {
                self.form_error.set_label(&err.message);
                self.form_error.set_visible(true);
            }
        }
    }

    #[expect(
        dead_code,
        reason = "ready for plugin, calendar, and notes form callers"
    )]
    pub fn values(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (id, _, control, _) in &self.controls {
            let val = match control {
                FieldControl::Entry(e) => e.text().to_string(),
                FieldControl::Password(p) => p.text().to_string(),
                FieldControl::TextArea(tv) => {
                    let b = tv.buffer();
                    b.text(&b.start_iter(), &b.end_iter(), false).to_string()
                }
                FieldControl::Toggle(on) => if on.get() { "true" } else { "false" }.to_owned(),
                FieldControl::Choice { dropdown, values } => values
                    .get(dropdown.selected() as usize)
                    .cloned()
                    .unwrap_or_default(),
                FieldControl::Static => continue,
            };
            out.insert(id.clone(), val);
        }
        out
    }

    fn snapshot_closure(&self) -> Rc<dyn Fn() -> BTreeMap<String, String>> {
        let items: Vec<(String, FieldControlRef)> = self
            .controls
            .iter()
            .map(|(id, _, c, _)| {
                let r = match c {
                    FieldControl::Entry(e) => FieldControlRef::Entry(e.clone()),
                    FieldControl::Password(p) => FieldControlRef::Password(p.clone()),
                    FieldControl::TextArea(tv) => FieldControlRef::TextArea(tv.clone()),
                    FieldControl::Toggle(on) => FieldControlRef::Toggle(on.clone()),
                    FieldControl::Choice { dropdown, values } => FieldControlRef::Choice {
                        dropdown: dropdown.clone(),
                        values: values.clone(),
                    },
                    FieldControl::Static => FieldControlRef::Static,
                };
                (id.clone(), r)
            })
            .collect();
        Rc::new(move || {
            let mut out = BTreeMap::new();
            for (id, control) in &items {
                let val = match control {
                    FieldControlRef::Entry(e) => e.text().to_string(),
                    FieldControlRef::Password(p) => p.text().to_string(),
                    FieldControlRef::TextArea(tv) => {
                        let b = tv.buffer();
                        b.text(&b.start_iter(), &b.end_iter(), false).to_string()
                    }
                    FieldControlRef::Toggle(on) => {
                        if on.get() { "true" } else { "false" }.to_owned()
                    }
                    FieldControlRef::Choice { dropdown, values } => values
                        .get(dropdown.selected() as usize)
                        .cloned()
                        .unwrap_or_default(),
                    FieldControlRef::Static => continue,
                };
                out.insert(id.clone(), val);
            }
            out
        })
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.root.set_visible(false);
        while let Some(child) = self.fields_box.first_child() {
            self.fields_box.remove(&child);
        }
        self.controls.clear();
    }
}

enum FieldControlRef {
    Entry(Entry),
    Password(PasswordEntry),
    TextArea(TextView),
    Toggle(Rc<Cell<bool>>),
    Choice {
        dropdown: DropDown,
        values: Vec<String>,
    },
    Static,
}

fn build_field_section(
    field: &CompiledField,
) -> (GtkBox, FieldControl, Label, Option<gtk4::Widget>) {
    let section = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(FORM_LABEL_GAP)
        .hexpand(true)
        .build();

    let (placeholder, info) = field
        .hint
        .split_once('\n')
        .unwrap_or((field.hint.as_str(), ""));
    let err_lbl = Label::builder()
        .label("")
        .xalign(0.0)
        .wrap(true)
        .visible(false)
        .css_classes(["flash-form-error"])
        .build();

    if field.kind == FieldKind::Description {
        let desc = Label::builder()
            .label(&field.title)
            .xalign(0.0)
            .wrap(true)
            .hexpand(true)
            .css_classes(["flash-form-desc"])
            .build();
        section.append(&desc);
        return (section, FieldControl::Static, err_lbl, None);
    }

    let required = field.flags & FIELD_FLAG_REQUIRED != 0;
    let label_text = if required {
        format!("{} *", field.title)
    } else {
        field.title.clone()
    };

    let (control, focus_widget): (FieldControl, Option<gtk4::Widget>) = match field.kind {
        FieldKind::Toggle => {
            // Reuse the shared Settings kit `StitchToggle` (40x24, 20 knob, white ON knob).
            let initial = field.flags & FIELD_FLAG_DEFAULT_ON != 0;
            let state = Rc::new(Cell::new(initial));
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(tokens::space::M as i32)
                .valign(Align::Center)
                .hexpand(true)
                .build();
            let toggle_text = if placeholder.is_empty() {
                &field.title
            } else {
                placeholder
            };
            let lbl = Label::builder()
                .label(toggle_text)
                .xalign(0.0)
                .hexpand(true)
                .wrap(true)
                .css_classes(["flash-form-toggle-label"])
                .build();
            let st_cb = state.clone();
            let switch_btn = crate::settings::kit::controls::switch(initial, move |on| {
                st_cb.set(on);
            });
            let w: gtk4::Widget = switch_btn.clone().upcast();
            row.append(&lbl);
            row.append(&switch_btn);
            section.append(&row);
            (FieldControl::Toggle(state), Some(w))
        }
        FieldKind::TextArea => {
            section.append(&make_field_label(&label_text));
            let tv = TextView::builder()
                .wrap_mode(WrapMode::WordChar)
                .hexpand(true)
                .vexpand(false)
                .valign(Align::Start)
                .height_request(tokens::form::TEXT_AREA_HEIGHT as i32)
                .css_classes(["flash-form-textarea"])
                .build();
            tv.buffer().set_text(&field.default_value);
            let w: gtk4::Widget = tv.clone().upcast();
            section.append(&tv);
            (FieldControl::TextArea(tv), Some(w))
        }
        FieldKind::Password => {
            section.append(&make_field_label(&label_text));
            let pe = PasswordEntry::builder()
                .hexpand(true)
                .show_peek_icon(true)
                .css_classes(["flash-form-input"])
                .build();
            pe.set_text(&field.default_value);
            if !placeholder.is_empty() {
                pe.set_placeholder_text(Some(placeholder));
            }
            let w: gtk4::Widget = pe.clone().upcast();
            section.append(&pe);
            (FieldControl::Password(pe), Some(w))
        }
        FieldKind::Choice => {
            section.append(&make_field_label(&label_text));
            let titles: Vec<&str> = field.options.iter().map(|o| o.title.as_str()).collect();
            let values: Vec<String> = field.options.iter().map(|o| o.value.clone()).collect();
            let list = StringList::new(&titles);
            let dropdown = DropDown::new(Some(list), Option::<gtk4::Expression>::None);
            dropdown.add_css_class("flash-form-dropdown");
            dropdown.set_hexpand(true);
            if let Some(pos) = field.options.iter().position(|o| o.default_selected) {
                dropdown.set_selected(pos as u32);
            }
            let w: gtk4::Widget = dropdown.clone().upcast();
            section.append(&dropdown);
            (FieldControl::Choice { dropdown, values }, Some(w))
        }
        FieldKind::Text
        | FieldKind::Number
        | FieldKind::Tags
        | FieldKind::Date
        | FieldKind::Recipients
        | FieldKind::Attachments
        | FieldKind::FilePicker
        | FieldKind::Description => {
            section.append(&make_field_label(&label_text));
            let e = Entry::builder()
                .hexpand(true)
                .has_frame(false)
                .css_classes(["flash-form-input"])
                .build();
            e.set_text(&field.default_value);
            if !placeholder.is_empty() {
                e.set_placeholder_text(Some(placeholder));
            }
            let w: gtk4::Widget = e.clone().upcast();
            section.append(&e);
            (FieldControl::Entry(e), Some(w))
        }
    };
    if !info.is_empty() {
        section.append(
            &Label::builder()
                .label(info)
                .xalign(0.0)
                .wrap(true)
                .css_classes(["flash-form-desc"])
                .build(),
        );
    }
    section.append(&err_lbl);
    (section, control, err_lbl, focus_widget)
}

fn make_field_label(text: &str) -> Label {
    Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes(["flash-form-label"])
        .build()
}
