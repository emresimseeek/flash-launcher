//! Live output view for shell commands (`Scope::Output`, `Action::RunWithOutput`).
//! Execution, timeout (300 s), output cap (1 MiB), and process-group kill on cancel live in
//! `flash-core` / `flash-plugin-host`.

use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Label, Orientation, PolicyType, ScrolledWindow, TextView,
    WrapMode,
};

use crate::block::ResultRow;
use crate::tokens;

#[derive(Clone)]
pub struct ShellOutputCallbacks {
    pub on_cancel: Rc<dyn Fn()>,
    pub on_copy_all: Rc<dyn Fn(String)>,
    pub on_run_again: Rc<dyn Fn()>,
}

/// Monospace live shell output viewer rendered inside the launcher panel.
pub struct ShellOutputView {
    pub root: GtkBox,
    cmd_label: Label,
    status_badge: Label,
    cancel_btn: Button,
    rerun_btn: Button,
    copy_btn: Button,
    text_view: TextView,
    scroll: ScrolledWindow,
    pub active_run_key: Option<String>,
    pub is_running: bool,
}

impl ShellOutputView {
    pub fn new(callbacks: ShellOutputCallbacks) -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(tokens::space::S as i32)
            .hexpand(true)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-shell-root"])
            .build();

        let header = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(tokens::space::S as i32)
            .valign(Align::Center)
            .css_classes(["flash-shell-header"])
            .build();
        let cmd_label = Label::builder()
            .label("")
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .valign(Align::Center)
            .css_classes(["flash-shell-cmd"])
            .build();
        let status_badge = Label::builder()
            .label("Running")
            .valign(Align::Center)
            .css_classes(["flash-shell-badge"])
            .build();
        let cancel_btn = Button::builder()
            .label("Cancel")
            .can_focus(false)
            .css_classes(["flash-pill-btn", "danger"])
            .build();
        let rerun_btn = Button::builder()
            .label("Run Again")
            .can_focus(false)
            .visible(false)
            .css_classes(["flash-pill-btn"])
            .build();
        let copy_btn = Button::builder()
            .label("Copy All")
            .can_focus(false)
            .css_classes(["flash-pill-btn"])
            .build();
        header.append(&cmd_label);
        header.append(&status_badge);
        header.append(&cancel_btn);
        header.append(&rerun_btn);
        header.append(&copy_btn);

        let text_view = TextView::builder()
            .editable(false)
            .cursor_visible(false)
            .monospace(true)
            .wrap_mode(WrapMode::WordChar)
            .hexpand(true)
            .vexpand(true)
            .css_classes(["flash-shell-text"])
            .build();

        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Automatic)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .hexpand(true)
            .vexpand(true)
            .css_classes(["flash-shell-output-card"])
            .child(&text_view)
            .build();

        root.append(&header);
        root.append(&scroll);

        let cb_cancel = callbacks.on_cancel.clone();
        cancel_btn.connect_clicked(move |_| {
            let cb = cb_cancel.clone();
            glib::idle_add_local_once(move || cb());
        });

        let cb_rerun = callbacks.on_run_again.clone();
        rerun_btn.connect_clicked(move |_| {
            let cb = cb_rerun.clone();
            glib::idle_add_local_once(move || cb());
        });

        let tv_ref = text_view.clone();
        let cb_copy = callbacks.on_copy_all.clone();
        copy_btn.connect_clicked(move |_| {
            let buf = tv_ref.buffer();
            let text = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            let cb = cb_copy.clone();
            glib::idle_add_local_once(move || cb(text));
        });

        Self {
            root,
            cmd_label,
            status_badge,
            cancel_btn,
            rerun_btn,
            copy_btn,
            text_view,
            scroll,
            active_run_key: None,
            is_running: false,
        }
    }

    pub fn begin_run(&mut self, run_key: String, command: &str) {
        self.active_run_key = Some(run_key);
        self.is_running = true;
        self.cmd_label.set_label(&format!("> {command}"));
        self.status_badge.set_label("Running\u{2026}");
        self.status_badge.remove_css_class("ok");
        self.status_badge.remove_css_class("err");
        self.cancel_btn.set_visible(true);
        self.rerun_btn.set_visible(false);
        self.text_view.buffer().set_text("");
        self.root.set_visible(true);
    }

    /// Updates status header and live output text from `Scope::Output` result rows.
    pub fn update_from_rows(&mut self, rows: &[ResultRow]) {
        let Some(status) = rows.first() else {
            return;
        };
        if !status.title.is_empty() {
            self.cmd_label.set_label(&status.title);
        }
        let badge_text = if !status.accessory.is_empty() {
            status.accessory.as_str()
        } else {
            status.subtitle.as_str()
        };
        let lower = badge_text.to_ascii_lowercase();
        let running = lower.contains("running");
        self.is_running = running;
        self.status_badge.set_label(badge_text);
        self.status_badge.remove_css_class("ok");
        self.status_badge.remove_css_class("err");
        if !running {
            if lower.contains("exit 0") || lower.contains("done") || lower == "ok" {
                self.status_badge.add_css_class("ok");
            } else {
                self.status_badge.add_css_class("err");
            }
        }
        self.cancel_btn.set_visible(running);
        self.rerun_btn.set_visible(!running);

        let body: String = rows
            .iter()
            .skip(1)
            .map(|r| r.title.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        self.text_view.buffer().set_text(&body);
        self.copy_btn.set_sensitive(!body.is_empty());

        let adj = self.scroll.vadjustment();
        glib::idle_add_local_once(move || {
            adj.set_value((adj.upper() - adj.page_size()).max(0.0));
        });
    }

    /// Populates a static command/output preview (used by `--preview shell-output`).
    pub fn show_static(&mut self, command: &str, badge: &str, ok: bool, output: &str) {
        self.is_running = false;
        self.cmd_label.set_label(&format!("> {command}"));
        self.status_badge.set_label(badge);
        self.status_badge.remove_css_class("ok");
        self.status_badge.remove_css_class("err");
        self.status_badge
            .add_css_class(if ok { "ok" } else { "err" });
        self.cancel_btn.set_visible(false);
        self.rerun_btn.set_visible(true);
        self.text_view.buffer().set_text(output);
        self.copy_btn.set_sensitive(!output.is_empty());
        self.root.set_visible(true);
    }

    #[expect(dead_code, reason = "kept for copy/keyboard callers")]
    pub fn current_text(&self) -> String {
        let buf = self.text_view.buffer();
        buf.text(&buf.start_iter(), &buf.end_iter(), false)
            .to_string()
    }

    pub fn clear(&mut self) {
        self.active_run_key = None;
        self.is_running = false;
        self.text_view.buffer().set_text("");
        self.root.set_visible(false);
    }
}
