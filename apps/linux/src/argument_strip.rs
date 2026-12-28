//! Lazy inline `{argument}` pill strip for snippets and quicklinks, ported from
//! `apps/mac/Flash/Sources/FlashKit/Launcher/ArgumentStripView.swift`.

use flash_core::plugins::snippets::ArgumentSpec;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, DropDown, Entry, Label, Orientation, StringList};

/// `StitchClipArgsMetrics.swift`: `argFieldWidth` (112 pt).
const ARG_FIELD_WIDTH: i32 = 112;
/// `StitchClipArgsMetrics.swift`: `argPopupWidth` (96 pt).
const ARG_POPUP_WIDTH: i32 = 96;
/// `StitchClipArgsMetrics.swift`: `argStripGap` (6 pt).
const ARG_STRIP_GAP: i32 = 6;
/// `StitchClipArgsMetrics.swift`: `argPillHeight` (28 pt).
const ARG_PILL_HEIGHT: i32 = 28;

enum ArgControl {
    Text(Entry),
    Choice(DropDown, Vec<String>),
}

/// What pending action submits when the user presses Enter in the argument strip.
#[derive(Debug, Clone)]
pub enum PendingArgAction {
    Quicklink { id: i64, first_arg: String },
    Snippet { template: String, paste: bool },
}

/// Inline `{argument}` controls built lazily on first use.
pub struct ArgumentStrip {
    pub root: GtkBox,
    pub specs: Vec<ArgumentSpec>,
    controls: Vec<ArgControl>,
    pub pending: Option<PendingArgAction>,
    pub is_open: bool,
}

impl ArgumentStrip {
    pub fn new() -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ARG_STRIP_GAP)
            .valign(Align::Center)
            .visible(false)
            .css_classes(["flash-arg-strip"])
            .build();
        Self {
            root,
            specs: Vec::new(),
            controls: Vec::new(),
            pending: None,
            is_open: false,
        }
    }

    pub fn open(&mut self, specs: Vec<ArgumentSpec>, pending: PendingArgAction, prefill: &str) {
        self.clear_controls();
        self.specs = specs;
        self.pending = Some(pending);

        let mut first_widget: Option<gtk4::Widget> = None;
        for (idx, spec) in self.specs.iter().enumerate() {
            let pill = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .valign(Align::Center)
                .height_request(ARG_PILL_HEIGHT)
                .css_classes(["flash-arg-pill"])
                .build();
            let label_text = if spec.name.is_empty() {
                "arg:".to_owned()
            } else {
                format!("{}:", spec.name)
            };
            let lbl = Label::builder()
                .label(&label_text)
                .valign(Align::Center)
                .css_classes(["flash-arg-label"])
                .build();
            pill.append(&lbl);

            let control = if !spec.options.is_empty() {
                let refs: Vec<&str> = spec.options.iter().map(String::as_str).collect();
                let dd = DropDown::builder()
                    .model(&StringList::new(&refs))
                    .width_request(ARG_POPUP_WIDTH)
                    .valign(Align::Center)
                    .css_classes(["flash-arg-choice"])
                    .build();
                if !spec.default_value.is_empty()
                    && let Some(pos) = spec.options.iter().position(|o| o == &spec.default_value)
                {
                    dd.set_selected(pos as u32);
                }
                pill.append(&dd);
                if first_widget.is_none() {
                    first_widget = Some(dd.clone().upcast());
                }
                ArgControl::Choice(dd, spec.options.clone())
            } else {
                let initial = if idx == 0 && spec.default_value.is_empty() && !prefill.is_empty() {
                    prefill
                } else {
                    &spec.default_value
                };
                let entry = Entry::builder()
                    .text(initial)
                    .placeholder_text(if spec.name.is_empty() {
                        "value"
                    } else {
                        &spec.name
                    })
                    .has_frame(false)
                    .width_request(ARG_FIELD_WIDTH)
                    .valign(Align::Center)
                    .css_classes(["flash-arg-entry"])
                    .build();
                pill.append(&entry);
                if first_widget.is_none() {
                    first_widget = Some(entry.clone().upcast());
                }
                ArgControl::Text(entry)
            };
            self.controls.push(control);
            self.root.append(&pill);
        }

        self.is_open = true;
        self.root.set_visible(true);
        if let Some(w) = first_widget {
            w.grab_focus();
        }
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.pending = None;
        self.root.set_visible(false);
        self.clear_controls();
    }

    pub fn values(&self) -> Vec<String> {
        self.specs
            .iter()
            .zip(self.controls.iter())
            .map(|(spec, ctrl)| match ctrl {
                ArgControl::Text(entry) => {
                    let t = entry.text().to_string();
                    if t.is_empty() {
                        spec.default_value.clone()
                    } else {
                        t
                    }
                }
                ArgControl::Choice(dd, opts) => opts
                    .get(dd.selected() as usize)
                    .cloned()
                    .unwrap_or_else(|| spec.default_value.clone()),
            })
            .collect()
    }

    pub fn is_valid(&self) -> bool {
        self.specs
            .iter()
            .zip(self.values().iter())
            .all(|(spec, val)| !spec.is_required || !val.trim().is_empty())
    }

    fn clear_controls(&mut self) {
        while let Some(child) = self.root.first_child() {
            self.root.remove(&child);
        }
        self.controls.clear();
        self.specs.clear();
    }
}
