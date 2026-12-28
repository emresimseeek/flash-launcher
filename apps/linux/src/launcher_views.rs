//! Coordinates reusable feature overlays/views inside `PanelApp` so shared panel files stay small.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use flash_core::Core;
use flash_core::abi::Pick;
use gtk4::Overlay;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;

use crate::actions::ActionOutcome;
use crate::block::ResultBlock;
use crate::clean_keyboard::CleanKeyboard;
use crate::confirm_dialog::{ConfirmCallbacks, ConfirmDialog};
use crate::form_view::{FormCallbacks, FormView};
use crate::grid_view::{GridCallbacks, GridCategoryPill, GridNavDirection, GridTileItem, GridView};
use crate::input::ActiveScope;
use crate::network_info;
use crate::page_view::{PageCallbacks, PageView};
use crate::panel::{APP_STATE, PanelApp};
use crate::qr_view::{QrCallbacks, QrView};
use crate::shell_output_view::{ShellOutputCallbacks, ShellOutputView};
use crate::timers_reconciler::TimerReconciler;

/// Seconds before concealed clipboard text is cleared (matches macOS secret clearer intent).
const CONCEALED_CLEAR_SECS: u64 = 30;

/// Owns the reusable views and feature controllers attached to `PanelApp`.
pub struct LauncherViews {
    pub data_dir: PathBuf,
    core_arc: Arc<Core>,
    pub qr: QrView,
    pub grid: GridView,
    pub shell_output: ShellOutputView,
    pub form: FormView,
    pub page: PageView,
    pub confirm: ConfirmDialog,
    pub timers: TimerReconciler,
    pub clean_keyboard: CleanKeyboard,
    pub emoji_category: String,
    pub concealed_clear_timer: Option<glib::SourceId>,
}

impl LauncherViews {
    pub fn new(core: Arc<Core>, data_dir: PathBuf, list_overlay: &Overlay) -> Self {
        let qr = QrView::new(QrCallbacks {
            on_copy_png: Rc::new(|bytes| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.copy_png_own(bytes);
                        st.set_status("QR code image copied.");
                    }
                });
            }),
            on_copy_text: Rc::new(|text| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.copy_text_own(&text);
                        st.set_status("QR code text copied.");
                    }
                });
            }),
            on_close: Rc::new(|| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.views.qr.close();
                        st.update_footer();
                        st.entry.grab_focus();
                    }
                });
            }),
        });

        let mut grid = GridView::new(GridCallbacks {
            on_select_category: Rc::new(|tag| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.views.emoji_category = tag;
                        st.submit_search();
                    }
                });
            }),
            on_select_tile: Rc::new(|idx| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.selected_row = Some(idx);
                        st.views.grid.set_selected(idx);
                        st.update_footer();
                    }
                });
            }),
            on_activate_tile: Rc::new(|idx, pick| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.selected_row = Some(idx);
                        st.activate_row(idx, pick);
                    }
                });
            }),
        });
        grid.set_pills(GridCategoryPill::emoji_pills());

        let shell_output = ShellOutputView::new(ShellOutputCallbacks {
            on_cancel: Rc::new(|| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.cancel_active_shell();
                    }
                });
            }),
            on_copy_all: Rc::new(|text| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.copy_text_own(&text);
                        st.set_status("Output copied to clipboard.");
                    }
                });
            }),
            on_run_again: Rc::new(|| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                        && st.scope == ActiveScope::Output
                    {
                        st.activate_row(0, Pick::Primary);
                    }
                });
            }),
        });

        let form = FormView::new(FormCallbacks {
            on_submit: Rc::new(|values| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                        && !st.submit_active_plugin_form(values)
                    {
                        st.views.form.close();
                        st.set_status("Form submitted.");
                        st.entry.grab_focus();
                    }
                });
            }),
            on_cancel: Rc::new(|| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.close_active_plugin_page();
                    }
                });
            }),
        });

        let page = PageView::new(PageCallbacks {
            on_copy_all: Rc::new(|text| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.copy_text_own(&text);
                        st.set_status("Page text copied.");
                    }
                });
            }),
            on_close: Rc::new(|| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.close_active_plugin_page();
                    }
                });
            }),
        });

        let confirm = ConfirmDialog::new(ConfirmCallbacks {
            on_confirm: Rc::new(|action| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.perform_confirmed_row_action(action);
                    }
                });
            }),
            on_cancel: Rc::new(|| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.views.confirm.close();
                        st.update_footer();
                        st.entry.grab_focus();
                    }
                });
            }),
        });

        // Mount non-list views inside the panel overlay below the actions popover.
        for widget in [
            grid.root.upcast_ref::<gtk4::Widget>(),
            shell_output.root.upcast_ref::<gtk4::Widget>(),
            form.root.upcast_ref::<gtk4::Widget>(),
            page.root.upcast_ref::<gtk4::Widget>(),
            qr.root.upcast_ref::<gtk4::Widget>(),
            confirm.root.upcast_ref::<gtk4::Widget>(),
        ] {
            list_overlay.add_overlay(widget);
            list_overlay.set_measure_overlay(widget, false);
        }

        let mut timers = TimerReconciler::new(Arc::clone(&core));
        timers.set_reconcile_callback(Rc::new(|| {
            APP_STATE.with(|slot| {
                if let Some(rc) = slot.borrow().clone()
                    && let Ok(mut st) = rc.try_borrow_mut()
                {
                    st.views.timers.reconcile();
                }
            });
        }));

        Self {
            data_dir,
            core_arc: core,
            qr,
            grid,
            shell_output,
            form,
            page,
            confirm,
            timers,
            clean_keyboard: CleanKeyboard::new(),
            emoji_category: String::new(),
            concealed_clear_timer: None,
        }
    }

    pub fn on_hide(&mut self) {
        self.qr.close();
        self.form.close();
        self.page.close();
        self.confirm.close();
        self.grid.root.set_visible(false);
        self.shell_output.root.set_visible(false);
    }

    pub fn on_scope_change(&mut self, prev: ActiveScope, next: ActiveScope, core: &Core) {
        if prev != next {
            let _ = core.scope_shown(next.core_scope());
        }
        if prev == ActiveScope::IpAddresses && next != ActiveScope::IpAddresses {
            let _ = core.set_ip_addresses(&[]);
        }
        if prev == ActiveScope::Output && next != ActiveScope::Output {
            if let Some(key) = self.shell_output.active_run_key.take() {
                let _ = core.cancel_program(&key);
            }
            self.shell_output.clear();
        }
        if next == ActiveScope::IpAddresses {
            let records = network_info::collect_ip_records();
            let _ = core.set_ip_addresses(&records);
        }
        if next == ActiveScope::Screenshots {
            let core_arc = Arc::clone(&self.core_arc);
            crate::panel::spawn_worker("flash-shots-sync", move || {
                if let Err(msg) = crate::capture::screenshots::sync_core(&core_arc) {
                    crate::panel::show_status_from_worker(msg);
                }
            });
        }
        self.grid.root.set_visible(next == ActiveScope::Emoji);
        self.shell_output
            .root
            .set_visible(next == ActiveScope::Output);
        if next != ActiveScope::Emoji {
            self.emoji_category.clear();
        }
    }

    pub fn on_results(&mut self, scope: ActiveScope, block: &ResultBlock) -> bool {
        match scope {
            ActiveScope::Emoji => {
                let items: Vec<GridTileItem> = block
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(i, r)| GridTileItem::from_row(i, r))
                    .collect();
                self.grid.update_items(items, 0, &self.emoji_category);
                self.grid.root.set_visible(true);
                true
            }
            ActiveScope::Output => {
                self.shell_output.update_from_rows(&block.rows);
                self.shell_output.root.set_visible(true);
                true
            }
            _ => false,
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(id) = self.concealed_clear_timer.take() {
            id.remove();
        }
        if let Some(key) = self.shell_output.active_run_key.take() {
            let _ = key;
        }
        self.timers.shutdown();
        self.clean_keyboard.stop();
    }
}

impl PanelApp {
    pub(crate) fn handle_feature_outcome(&mut self, outcome: ActionOutcome) -> bool {
        match outcome {
            ActionOutcome::CopyConcealed(text) => {
                self.copy_text_own(&text);
                self.schedule_concealed_clear();
                self.set_status("Copied confidential value (clears in 30s).");
                true
            }
            ActionOutcome::ShowQrCode(text) => {
                let effective = if text.is_empty() {
                    self.query.clone()
                } else {
                    text
                };
                if effective.is_empty() {
                    self.set_status("Type text or a URL to generate a QR code.");
                } else if let Err(msg) = self.views.qr.show(&effective) {
                    self.set_status(&msg);
                } else {
                    self.update_footer();
                }
                true
            }
            ActionOutcome::RunWithOutput { run_key, command } => {
                self.enter_scope(ActiveScope::Output, "");
                self.views.shell_output.begin_run(run_key.clone(), &command);
                if let Err(e) = self.core.run_program(&run_key) {
                    self.views
                        .shell_output
                        .show_static(&command, "Failed", false, &e.to_string());
                }
                true
            }
            ActionOutcome::OpenTerminal(payload) => {
                match crate::terminal_runner::open_terminal(&payload, &self.views.data_dir) {
                    Ok(()) => self.hide(),
                    Err(msg) => self.set_status(&msg),
                }
                true
            }
            ActionOutcome::OpenInApp(payload) => {
                match crate::terminal_runner::open_in_app(&payload) {
                    Ok(()) => self.hide(),
                    Err(msg) => self.set_status(&msg),
                }
                true
            }
            ActionOutcome::RunProgram(item_key) => {
                if item_key
                    .starts_with(flash_core::plugins::image_tools::IMAGE_TOOLS_PROGRAM_PREFIX)
                {
                    self.set_status("Processing image\u{2026}");
                    std::thread::spawn(move || {
                        let msg = match crate::image_tools::run_job(&item_key) {
                            Ok(m) | Err(m) => m,
                        };
                        glib::MainContext::default().invoke(move || {
                            APP_STATE.with(|slot| {
                                if let Some(rc) = slot.borrow().clone()
                                    && let Ok(mut st) = rc.try_borrow_mut()
                                {
                                    st.set_status(&msg);
                                }
                            });
                        });
                    });
                } else if let Err(e) = self.core.run_program(&item_key) {
                    self.set_status(&format!("Program failed: {e}"));
                }
                true
            }
            ActionOutcome::TimersChanged => {
                self.views.timers.reconcile();
                self.submit_search();
                true
            }
            ActionOutcome::OpenNotesWindow(target) => {
                self.hide();
                let (app, core) = (self.app.clone(), Arc::clone(&self.core));
                glib::idle_add_local_once(move || crate::notes::open(&app, core, &target));
                true
            }
            ActionOutcome::OpenNotesDaily => {
                self.hide();
                let (app, core) = (self.app.clone(), Arc::clone(&self.core));
                glib::idle_add_local_once(move || crate::notes::open_daily(&app, core));
                true
            }
            ActionOutcome::OpenCalendarWindow(key) => {
                self.hide();
                let (app, core) = (self.app.clone(), Arc::clone(&self.core));
                glib::idle_add_local_once(move || crate::calendar::open(&app, core, &key));
                true
            }
            ActionOutcome::CalendarTask(op) => {
                if op == "refresh" {
                    let _ = self.core.calendar_refresh();
                    self.set_status("Refreshing calendars\u{2026}");
                }
                true
            }
            ActionOutcome::OpenFloating(kind) => {
                self.hide();
                let app = self.app.clone();
                let dir = self.core.data_dir().to_path_buf();
                glib::idle_add_local_once(move || crate::floating::open(&app, &dir, kind));
                true
            }
            ActionOutcome::TaskAdded(_) => {
                self.set_status("Task added.");
                if self.scope == ActiveScope::FlashTasks {
                    self.submit_search();
                }
                true
            }
            ActionOutcome::OpenWhatsNew => {
                let doc = crate::whats_new::load_document();
                self.views.page.show_document(&doc);
                self.update_footer();
                true
            }
            ActionOutcome::CleanKeyboard => {
                let app = self.app.clone();
                self.hide();
                self.views.clean_keyboard.activate(&app);
                true
            }
            _ => false,
        }
    }

    pub(crate) fn copy_png_own(&self, png: glib::Bytes) {
        if let Some(display) = gdk::Display::default() {
            crate::qr_media::copy_png_own(&display, &self.clip_watcher, png);
        }
    }

    fn schedule_concealed_clear(&mut self) {
        if let Some(id) = self.views.concealed_clear_timer.take() {
            id.remove();
        }
        let id = glib::timeout_add_local_once(
            std::time::Duration::from_secs(CONCEALED_CLEAR_SECS),
            move || {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.views.concealed_clear_timer = None;
                        if let Some(display) = gdk::Display::default() {
                            let _ = display
                                .clipboard()
                                .set_content(Option::<&gdk::ContentProvider>::None);
                        }
                    }
                });
            },
        );
        self.views.concealed_clear_timer = Some(id);
    }

    pub(crate) fn cancel_active_shell(&mut self) {
        if let Some(key) = self.views.shell_output.active_run_key.take() {
            let _ = self.core.cancel_program(&key);
            self.set_status("Command cancelled.");
        }
    }

    pub(crate) fn handle_views_key_pressed(
        &mut self,
        keyval: gdk::Key,
        mods: gdk::ModifierType,
    ) -> Option<glib::Propagation> {
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
        let alt = mods.contains(gdk::ModifierType::ALT_MASK);
        let primary = ctrl || mods.contains(gdk::ModifierType::SUPER_MASK);

        if self.views.confirm.is_open {
            return Some(match keyval {
                gdk::Key::Escape => {
                    self.views.confirm.close();
                    self.entry.grab_focus();
                    glib::Propagation::Stop
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    self.views.confirm.confirm_now();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Stop,
            });
        }

        if self.views.qr.is_open {
            return Some(match keyval {
                gdk::Key::Escape => {
                    self.views.qr.close();
                    self.entry.grab_focus();
                    glib::Propagation::Stop
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    if let Some(png) = self.views.qr.current_png() {
                        self.copy_png_own(png);
                        self.set_status("QR code image copied.");
                    }
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Stop,
            });
        }

        if self.views.form.is_open {
            return (keyval == gdk::Key::Escape).then(|| {
                self.views.form.close();
                self.entry.grab_focus();
                glib::Propagation::Stop
            });
        }

        if self.views.page.is_open {
            return (keyval == gdk::Key::Escape).then(|| {
                self.views.page.close();
                self.entry.grab_focus();
                glib::Propagation::Stop
            });
        }

        if self.scope == ActiveScope::Output
            && ctrl
            && !alt
            && !shift
            && (keyval == gdk::Key::c || keyval == gdk::Key::C)
            && self.views.shell_output.is_running
        {
            self.cancel_active_shell();
            return Some(glib::Propagation::Stop);
        }

        if self.scope == ActiveScope::Emoji && !self.actions_panel.is_open {
            match keyval {
                gdk::Key::Up | gdk::Key::KP_Up => {
                    let next = self.views.grid.move_selection(GridNavDirection::Up);
                    self.selected_row = Some(next);
                    self.update_footer();
                    return Some(glib::Propagation::Stop);
                }
                gdk::Key::Down | gdk::Key::KP_Down => {
                    let next = self.views.grid.move_selection(GridNavDirection::Down);
                    self.selected_row = Some(next);
                    self.update_footer();
                    return Some(glib::Propagation::Stop);
                }
                gdk::Key::Left | gdk::Key::KP_Left
                    if self.query.is_empty() || self.entry.position() == 0 =>
                {
                    let next = self.views.grid.move_selection(GridNavDirection::Left);
                    self.selected_row = Some(next);
                    self.update_footer();
                    return Some(glib::Propagation::Stop);
                }
                gdk::Key::Right | gdk::Key::KP_Right
                    if self.query.is_empty()
                        || self.entry.position() as usize >= self.query.chars().count() =>
                {
                    let next = self.views.grid.move_selection(GridNavDirection::Right);
                    self.selected_row = Some(next);
                    self.update_footer();
                    return Some(glib::Propagation::Stop);
                }
                gdk::Key::Tab | gdk::Key::ISO_Left_Tab if !primary && !alt => {
                    let delta = if keyval == gdk::Key::ISO_Left_Tab || shift {
                        -1
                    } else {
                        1
                    };
                    if let Some(tag) = self.views.grid.cycle_category(delta) {
                        self.views.emoji_category = tag;
                        self.submit_search();
                    }
                    return Some(glib::Propagation::Stop);
                }
                _ => {}
            }
        }

        None
    }

    pub(crate) fn perform_confirmed_row_action(
        &mut self,
        action: flash_core::row_actions::RowAction,
    ) {
        self.views.confirm.close();
        self.run_row_action_inner(&action);
        if self.is_visible {
            self.entry.grab_focus();
        }
    }
}
