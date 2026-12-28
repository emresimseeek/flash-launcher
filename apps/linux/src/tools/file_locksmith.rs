//! File Locksmith HUD (`FileLocksmithOverlay.swift`, `FileLocksmithModel.swift`).
//! Scans `/proc/*/fd` and `/proc/*/cwd` for current-UID processes ONLY.
//! Never logs file paths or process names. Ending a process requires confirmation and start-time
//! verification through `system::processes::ProcessSignals::end`.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, DropTarget, EventControllerKey, FileDialog, Label,
    Orientation, PolicyType, ScrolledWindow, Window,
};

use crate::files_hub;
use crate::panel::{spawn_worker, with_app_state};
use crate::system::processes::{EndOutcome, ProcessSignals};
use crate::tools::helpers::build_tool_window;

/// `FileLocksmithMetrics.swift`.
const PANEL_W: i32 = 568;
const PANEL_H: i32 = 468;
const PADDING: i32 = 16;
const SECTION_GAP: i32 = 12;
const ITEM_GAP: i32 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockHolder {
    pub pid: u32,
    pub start_us: u64,
    pub name: String,
    pub kind_label: &'static str,
    pub handle_count: usize,
    pub is_protected: bool,
}

fn is_protected(pid: u32, name: &str, own_pid: u32) -> bool {
    if pid <= 1 || pid == own_pid {
        return true;
    }
    matches!(
        name.to_ascii_lowercase().as_str(),
        "systemd"
            | "init"
            | "hyprland"
            | "dbus-daemon"
            | "dbus-broker"
            | "pipewire"
            | "wireplumber"
            | "logind"
            | "systemd-logind"
            | "sshd"
    )
}

/// Checks whether `candidate` equals `target` or sits inside `target` when `is_dir`.
pub fn matches_target(candidate: &str, target: &str, is_dir: bool) -> bool {
    let cand = candidate
        .trim_end_matches(" (deleted)")
        .trim_end_matches('/');
    let targ = target.trim_end_matches('/');
    if cand.is_empty() || targ.is_empty() {
        return false;
    }
    if cand == targ {
        return true;
    }
    if !is_dir {
        return false;
    }
    if targ == "/" {
        cand.starts_with('/')
    } else {
        cand.starts_with(targ) && cand.as_bytes().get(targ.len()) == Some(&b'/')
    }
}

/// Scans `/proc/<pid>/{fd,cwd}` for current-UID processes holding handles on `target`.
pub fn scan_holders(target: &Path) -> Vec<LockHolder> {
    let canonical = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    let target_str = canonical.to_string_lossy();
    let is_dir = canonical.is_dir();
    let own_pid = std::process::id();

    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if pid <= 1 || !ProcessSignals::is_owned_by_current_user(pid) {
            continue;
        }
        let proc_dir = entry.path();
        let mut fd_hits = 0usize;
        if let Ok(fds) = fs::read_dir(proc_dir.join("fd")) {
            for fd in fds.flatten() {
                if let Ok(link) = fs::read_link(fd.path())
                    && matches_target(&link.to_string_lossy(), &target_str, is_dir)
                {
                    fd_hits += 1;
                }
            }
        }
        let cwd_hit = fs::read_link(proc_dir.join("cwd"))
            .map(|p| matches_target(&p.to_string_lossy(), &target_str, is_dir))
            .unwrap_or(false);
        if fd_hits == 0 && !cwd_hit {
            continue;
        }
        let Some(start_us) = ProcessSignals::current_start_us(pid) else {
            continue;
        };
        let name = fs::read_to_string(proc_dir.join("comm"))
            .map(|s| s.trim().to_owned())
            .unwrap_or_else(|_| format!("pid-{pid}"));
        let kind_label = match (fd_hits > 0, cwd_hit) {
            (true, true) => "File + Dir",
            (true, false) => "Open File",
            (false, true) => "Working Dir",
            (false, false) => continue,
        };
        out.push(LockHolder {
            pid,
            start_us,
            is_protected: is_protected(pid, &name, own_pid),
            name,
            kind_label,
            handle_count: fd_hits + usize::from(cwd_hit),
        });
    }
    out.sort_by_key(|h| h.pid);
    out
}

pub struct FileLocksmithWindow {
    window: Window,
    target_label: Label,
    list_box: GtkBox,
    status_label: Label,
    reveal_btn: Button,
    target: RefCell<Option<PathBuf>>,
}

impl FileLocksmithWindow {
    pub fn open(app: &Application) -> Rc<Self> {
        let window = build_tool_window(app, "File Locksmith", PANEL_W, PANEL_H);
        let shell = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(SECTION_GAP)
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
                .label("File Locksmith")
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["flash-tool-title"])
                .build(),
        );
        let close_btn = Button::builder()
            .label("\u{2715}")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        header.append(&close_btn);
        shell.append(&header);

        let drop_zone = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(4)
            .height_request(68) // FileLocksmithMetrics.dropZoneHeight
            .valign(Align::Center)
            .halign(Align::Fill)
            .css_classes(["flash-tool-drop"])
            .build();
        drop_zone.append(
            &Label::builder()
                .label("Drop a file or folder here to inspect open handles")
                .xalign(0.5)
                .css_classes(["flash-tool-title"])
                .build(),
        );
        let target_label = Label::builder()
            .label("No target selected")
            .xalign(0.5)
            .ellipsize(gtk4::pango::EllipsizeMode::Middle)
            .css_classes(["flash-tool-subtitle"])
            .build();
        drop_zone.append(&target_label);
        shell.append(&drop_zone);

        let toolbar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .build();
        let choose_btn = Button::builder()
            .label("Choose File or Folder")
            .css_classes(["flash-tool-btn", "accent"])
            .build();
        let paste_btn = Button::builder()
            .label("Paste Path")
            .css_classes(["flash-tool-btn"])
            .build();
        let refresh_btn = Button::builder()
            .label("Refresh")
            .css_classes(["flash-tool-btn"])
            .build();
        let reveal_btn = Button::builder()
            .label("Reveal")
            .sensitive(false)
            .css_classes(["flash-tool-btn"])
            .build();
        toolbar.append(&choose_btn);
        toolbar.append(&paste_btn);
        toolbar.append(&refresh_btn);
        toolbar.append(&reveal_btn);
        shell.append(&toolbar);

        let list_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(ITEM_GAP)
            .vexpand(true)
            .build();
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .vexpand(true)
            .child(&list_box)
            .build();
        shell.append(&scroll);

        let status_label = Label::builder()
            .label("Inspects your own processes via /proc.")
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .css_classes(["flash-tool-muted"])
            .build();
        shell.append(&status_label);
        window.set_child(Some(&shell));

        let st = Rc::new(Self {
            window: window.clone(),
            target_label,
            list_box,
            status_label,
            reveal_btn: reveal_btn.clone(),
            target: RefCell::new(None),
        });

        // Drag-and-drop target
        let drop = DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let dz_enter = drop_zone.clone();
        drop.connect_enter(move |_, _, _| {
            dz_enter.add_css_class("active");
            gdk::DragAction::COPY
        });
        let dz_leave = drop_zone.clone();
        drop.connect_leave(move |_| dz_leave.remove_css_class("active"));
        let dz_drop = drop_zone.clone();
        drop.connect_drop(move |_, value, _, _| {
            dz_drop.remove_css_class("active");
            if let Ok(list) = value.get::<gdk::FileList>()
                && let Some(file) = list.files().into_iter().next()
                && let Some(path) = file.path()
            {
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.file_locksmith.as_ref() {
                        w.inspect(path);
                    }
                });
                return true;
            }
            false
        });
        drop_zone.add_controller(drop);

        let win_dlg = window.clone();
        choose_btn.connect_clicked(move |_| {
            let dlg = FileDialog::builder().title("Choose Target").build();
            dlg.open(Some(&win_dlg), gtk4::gio::Cancellable::NONE, |res| {
                if let Ok(file) = res
                    && let Some(path) = file.path()
                {
                    with_app_state(move |app_st| {
                        if let Some(w) = app_st.tools.file_locksmith.as_ref() {
                            w.inspect(path);
                        }
                    });
                }
            });
        });

        paste_btn.connect_clicked(|_| {
            if let Some(display) = gdk::Display::default() {
                display
                    .clipboard()
                    .read_text_async(gtk4::gio::Cancellable::NONE, |res| {
                        if let Ok(Some(text)) = res {
                            let cleaned = text
                                .trim()
                                .trim_matches('"')
                                .trim_matches('\'')
                                .strip_prefix("file://")
                                .unwrap_or(text.trim());
                            let p = PathBuf::from(cleaned);
                            with_app_state(move |app_st| {
                                if let Some(w) = app_st.tools.file_locksmith.as_ref() {
                                    w.inspect(p);
                                }
                            });
                        }
                    });
            }
        });

        refresh_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.file_locksmith.as_ref()
                    && let Some(p) = w.target.borrow().clone()
                {
                    w.inspect(p);
                }
            });
        });

        reveal_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.file_locksmith.as_ref()
                    && let Some(p) = w.target.borrow().as_ref()
                {
                    let _ = files_hub::reveal_in_file_manager(&p.to_string_lossy());
                }
            });
        });

        close_btn.connect_clicked(|_| {
            with_app_state(|app_st| app_st.tools.close_file_locksmith());
        });

        let key = EventControllerKey::new();
        key.connect_key_pressed(|_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                with_app_state(|app_st| app_st.tools.close_file_locksmith());
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        window.connect_close_request(|_| {
            with_app_state(|app_st| {
                app_st.tools.file_locksmith = None;
            });
            glib::Propagation::Proceed
        });

        window.present();
        st
    }

    pub fn inspect(&self, path: PathBuf) {
        if !path.exists() {
            self.status_label.set_text("Selected path does not exist.");
            return;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        self.target_label.set_text(&name);
        self.reveal_btn.set_sensitive(true);
        *self.target.borrow_mut() = Some(path.clone());
        self.status_label.set_text("Scanning open handles…");

        spawn_worker("flash-locksmith-scan", move || {
            let holders = scan_holders(&path);
            glib::MainContext::default().invoke(move || {
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.file_locksmith.as_ref() {
                        w.render_holders(holders);
                    }
                });
            });
        });
    }

    fn render_holders(&self, holders: Vec<LockHolder>) {
        while let Some(c) = self.list_box.first_child() {
            self.list_box.remove(&c);
        }
        if holders.is_empty() {
            self.list_box.append(
                &Label::builder()
                    .label("No processes under your user hold this target open.")
                    .xalign(0.5)
                    .vexpand(true)
                    .css_classes(["flash-tool-muted"])
                    .build(),
            );
            self.status_label.set_text("0 open locks found.");
            return;
        }
        let count = holders.len();
        for h in holders {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(ITEM_GAP)
                .valign(Align::Center)
                .css_classes(["flash-tool-row"])
                .build();
            let col = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(2)
                .hexpand(true)
                .build();
            let title_row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(6)
                .build();
            title_row.append(
                &Label::builder()
                    .label(&h.name)
                    .xalign(0.0)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .css_classes(["flash-tool-title"])
                    .build(),
            );
            title_row.append(
                &Label::builder()
                    .label(h.kind_label)
                    .css_classes(["flash-tool-badge"])
                    .build(),
            );
            if h.is_protected {
                title_row.append(
                    &Label::builder()
                        .label("Protected")
                        .css_classes(["flash-tool-badge", "warning"])
                        .build(),
                );
            }
            col.append(&title_row);
            col.append(
                &Label::builder()
                    .label(format!("PID {} · {} handle(s)", h.pid, h.handle_count))
                    .xalign(0.0)
                    .css_classes(["flash-tool-mono"])
                    .build(),
            );
            row.append(&col);

            if !h.is_protected {
                let win = self.window.clone();
                let quit_btn = Button::builder()
                    .label("Quit")
                    .css_classes(["flash-tool-btn"])
                    .build();
                let h_q = h.clone();
                let win_q = win.clone();
                quit_btn.connect_clicked(move |_| confirm_end(&win_q, h_q.clone(), false));

                let force_btn = Button::builder()
                    .label("Force Quit")
                    .css_classes(["flash-tool-btn", "danger"])
                    .build();
                force_btn.connect_clicked(move |_| confirm_end(&win, h.clone(), true));

                row.append(&quit_btn);
                row.append(&force_btn);
            }
            self.list_box.append(&row);
        }
        self.status_label
            .set_text(&format!("{count} process(es) holding open handles."));
    }

    pub fn close(&self) {
        self.window.close();
    }
}

fn confirm_end(parent: &Window, holder: LockHolder, force: bool) {
    let verb = if force { "Force Quit" } else { "Quit" };
    let detail = if force {
        "Sends SIGKILL immediately after verifying the process start time. Unsaved changes will be lost."
    } else {
        "Sends SIGTERM after verifying the process start time."
    };
    let dialog = gtk4::AlertDialog::builder()
        .message(format!("{verb} {} (PID {})?", holder.name, holder.pid))
        .detail(detail)
        .buttons(["Cancel", verb])
        .cancel_button(0)
        .default_button(0)
        .modal(true)
        .build();
    dialog.choose(Some(parent), gtk4::gio::Cancellable::NONE, move |res| {
        if !matches!(res, Ok(1)) {
            return;
        }
        let identity = format!("{}.{}", holder.pid, holder.start_us);
        let name = holder.name.clone();
        spawn_worker("flash-locksmith-end", move || {
            let msg = match ProcessSignals::end(&identity, &name, force) {
                EndOutcome::Ok => format!("Ended {name}."),
                EndOutcome::Gone => format!("{name} has already exited."),
                EndOutcome::Refused(m) | EndOutcome::Failed(m) => m,
            };
            glib::MainContext::default().invoke(move || {
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.file_locksmith.as_ref() {
                        w.status_label.set_text(&msg);
                        if let Some(p) = w.target.borrow().clone() {
                            w.inspect(p);
                        }
                    }
                });
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_exact_file_and_directory_prefixes_only() {
        assert!(matches_target(
            "/tmp/foo.txt (deleted)",
            "/tmp/foo.txt",
            false
        ));
        assert!(!matches_target("/tmp/foo.txt.bak", "/tmp/foo.txt", false));
        assert!(matches_target("/tmp/dir/sub/a", "/tmp/dir", true));
        assert!(!matches_target("/tmp/dir2/a", "/tmp/dir", true));
    }
}
