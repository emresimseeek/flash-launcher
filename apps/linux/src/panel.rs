//! The GTK4 layer-shell launcher panel state, visibility lifecycle, and activation dispatch.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use flash_core::abi::Pick;
use flash_core::{Core, Event};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Application, Box as GtkBox, Button, Entry, Label, ScrolledWindow, Window};
use gtk4_layer_shell::LayerShell;

use crate::actions;
use crate::actions_panel::ActionPanel;
use crate::argument_strip::ArgumentStrip;
use crate::block::{ResultBlock, kind};
use crate::calc_hero::CalcHero;
use crate::clip_overlays::ClipOverlays;
use crate::clipboard_preview::{self, ClipboardPreviewPane, PreviewData};
use crate::clipboard_watch::{ClipboardWatcherHandle, OWN_MIME_TYPE};
use crate::desktop;
use crate::file_preview::FilePreviewPane;
use crate::files_hub::FilesHub;
use crate::icons::IconCache;
use crate::info_overlay::InfoOverlay;
pub(crate) use crate::input::ActiveScope;
use crate::ipc::IpcCommand;
use crate::layout::ListLayout;
use crate::monitor::{self, WindowSizePreset};
use crate::paste::{self, FocusedWindow};
use crate::settings;

pub(crate) const PRIMARY_MOD_LABEL: &str = "⌘";
pub(crate) const ENTER_GLYPH: &str = "↵";
pub(crate) const TAB_GLYPH: &str = "⇥";
pub(crate) const ROOT_PLACEHOLDER: &str = "Search for apps and commands\u{2026}";
/// `PanelContentView.swift`: `static let messageLines = 4`.
pub(crate) const MESSAGE_LINES: i32 = 4;
/// Used only by `--screenshot` when no `--backdrop` monitor is queried (matches `launcher-hero.png`).
pub(crate) const REFERENCE_MONITOR_WIDTH: i32 = 2560;
pub(crate) const REFERENCE_MONITOR_HEIGHT: i32 = 1440;

/// All GTK widgets and launcher state, confined strictly to the GTK main thread.
pub struct PanelApp {
    pub(crate) app: Application,
    pub(crate) window: Window,
    pub(crate) panel: GtkBox,
    pub(crate) list_overlay: gtk4::Overlay,
    pub(crate) entry: Entry,
    pub(crate) hint_box: GtkBox,
    pub(crate) scroll: ScrolledWindow,
    pub(crate) list_box: GtkBox,
    pub(crate) message_label: Label,
    pub(crate) footer_status: Label,
    pub(crate) footer_capsule: GtkBox,
    pub(crate) enter_btn: Button,
    pub(crate) enter_label: Label,
    pub(crate) alt_label: Label,
    pub(crate) footer_sep: GtkBox,
    pub(crate) actions_btn: Button,
    pub(crate) actions_panel: ActionPanel,
    pub(crate) clip_overlays: ClipOverlays,
    pub(crate) info_overlay: InfoOverlay,
    pub(crate) arg_strip: ArgumentStrip,
    pub(crate) calc_hero: CalcHero,
    pub(crate) clip_preview: ClipboardPreviewPane,
    pub(crate) clip_watcher: ClipboardWatcherHandle,
    pub(crate) file_preview: FilePreviewPane,
    pub(crate) files_hub: FilesHub,
    pub(crate) data_dir: std::path::PathBuf,
    pub(crate) monitor_ticker: crate::system::MonitorTicker,
    pub(crate) monitor_bento: crate::system::MonitorBento,
    pub(crate) widget_strip: crate::system::WidgetStrip,
    pub(crate) mpris: crate::media::MprisService,
    pub(crate) media_view: crate::media::MediaControllerView,
    pub(crate) mic_mute_overlay: Option<crate::audio::MicMuteOverlay>,
    pub(crate) bt_service: crate::devices::BluetoothService,
    pub(crate) wifi_service: crate::devices::WifiService,
    pub(crate) tray_monitor_enabled: bool,
    pub(crate) hotkeys: crate::hotkeys::HotkeyHandle,
    pub(crate) hypr_watcher: Option<crate::hypr_events::HyprEventWatcher>,
    pub(crate) window_sync: crate::hypr_windows::WindowSyncHandle,
    pub(crate) auto_quit: crate::auto_quit::AutoQuitController,
    pub(crate) capture: crate::capture::CaptureState,
    pub(crate) views: crate::launcher_views::LauncherViews,
    pub(crate) tools: crate::tools::ToolsState,
    pub(crate) dictation: crate::dictation::DictationState,
    pub(crate) plugin_state: crate::plugins_ui::PluginRuntimeState,
    pub(crate) integrations: crate::integrations::IntegrationsState,
    pub(crate) core: Arc<Core>,
    pub(crate) icons: IconCache,
    pub(crate) favicons: crate::favicon_cache::FaviconCache,
    pub(crate) scope: ActiveScope,
    pub(crate) query: String,
    pub(crate) block: Option<ResultBlock>,
    pub(crate) layout: ListLayout,
    pub(crate) selected_row: Option<usize>,
    pub(crate) hovered_row: Option<usize>,
    pub(crate) row_widgets: Vec<(usize, GtkBox, GtkBox, Label, Label)>,
    pub(crate) pending_query_no: u64,
    pub(crate) pending_action: Option<(usize, Pick)>,
    pub(crate) last_focused_window: Option<FocusedWindow>,
    pub(crate) monitor_override: Option<String>,
    pub(crate) screenshot_mode: bool,
    pub(crate) is_home: bool,
    pub(crate) is_expanded: bool,
    pub(crate) grown: bool,
    pub(crate) vim_navigation_keys: bool,
    pub(crate) pop_to_root_timer: Option<glib::SourceId>,
    pub(crate) is_keeping_root_search: bool,
    pub(crate) stale_while_hidden: bool,
    pub(crate) last_selection_text: Option<String>,
    pub(crate) suppress_text_signal: bool,
    pub(crate) is_visible: bool,
}

thread_local! {
    pub(crate) static APP_STATE: RefCell<Option<Rc<RefCell<PanelApp>>>> = const { RefCell::new(None) };
}

/// Logs a core error once per `(operation, error_kind)` without user content, paths, or queries.
pub(crate) fn report_core_error(op: &'static str, err: &flash_core::Error) {
    static SEEN: OnceLock<Mutex<HashSet<(&'static str, String)>>> = OnceLock::new();
    let kind = format!("{:?}", err.kind());
    let seen = SEEN.get_or_init(|| Mutex::new(HashSet::new()));
    let should_log = seen
        .lock()
        .map(|mut set| set.insert((op, kind.clone())))
        .unwrap_or(true);
    if should_log {
        eprintln!("flash-linux: core {op} failed ({kind})");
    }
}

/// Runs `f` with exclusive access to `PanelApp`. If GTK, IPC, or a core callback re-enters
/// while the state is already borrowed, defers `f` to the next idle turn so nothing panics
/// and no action or event is lost.
pub(crate) fn with_app_state(f: impl FnOnce(&mut PanelApp) + 'static) {
    APP_STATE.with(|slot| {
        let Some(rc) = slot.borrow().clone() else {
            return;
        };
        if let Ok(mut st) = rc.try_borrow_mut() {
            f(&mut st);
        } else {
            glib::idle_add_local_once(move || {
                with_app_state(f);
            });
        }
    });
}

/// Shows `msg` from any thread. `with_app_state` alone finds no state there: it is thread-local.
pub(crate) fn show_status_from_worker(msg: String) {
    glib::MainContext::default().invoke(move || {
        with_app_state(move |st| st.set_status(&msg));
    });
}

/// Runs `work` on its own thread; a thread that cannot start is shown, because the user waits for it.
pub(crate) fn spawn_worker(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(err) = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(work)
    {
        eprintln!("flash-linux: could not start {name}: {err}");
        with_app_state(|st| st.set_status("Could not start the action."));
    }
}

/// Dispatches an event from a core thread to the GTK main thread without touching widgets there.
pub fn dispatch_core_event(event: Event) {
    glib::MainContext::default().invoke(move || {
        with_app_state(move |st| st.handle_core_event(event));
    });
}

/// Dispatches an IPC command from the listener thread to the GTK main thread.
pub fn dispatch_ipc_command(cmd: IpcCommand, reply: mpsc::Sender<Result<(), String>>) {
    glib::MainContext::default().invoke(move || {
        let has_state = APP_STATE.with(|slot| slot.borrow().is_some());
        if !has_state {
            let _ = reply.send(Err("panel not initialized".to_owned()));
            return;
        }
        with_app_state(move |st| {
            let res = match cmd {
                IpcCommand::Toggle(mon) => st.toggle(mon),
                IpcCommand::Show(mon) => st.show(mon),
                IpcCommand::Hotkey(combo) => st.handle_global_hotkey(&combo),
                IpcCommand::HotkeyRelease(combo) => st.handle_global_hotkey_release(&combo),
                IpcCommand::Settings => {
                    st.open_settings();
                    Ok(())
                }
                IpcCommand::Notes(target) => {
                    let (app, core) = (st.app.clone(), Arc::clone(&st.core));
                    let t = target.unwrap_or_default();
                    glib::idle_add_local_once(move || crate::notes::open(&app, core, &t));
                    Ok(())
                }
                IpcCommand::Calendar(key) => {
                    let (app, core) = (st.app.clone(), Arc::clone(&st.core));
                    let k = key.unwrap_or_default();
                    glib::idle_add_local_once(move || crate::calendar::open(&app, core, &k));
                    Ok(())
                }
                IpcCommand::Quit => {
                    st.shutdown_workers();
                    st.app.quit();
                    Ok(())
                }
            };
            let _ = reply.send(res);
        });
    });
}

/// Triggers a re-scan and `apps_sync` on the main thread when `.desktop` files change.
pub fn dispatch_apps_reload() {
    glib::MainContext::default().invoke(move || {
        with_app_state(|st| st.reload_apps());
    });
}

impl PanelApp {
    pub fn toggle(&mut self, monitor: Option<String>) -> Result<(), String> {
        if let Some(ref name) = monitor
            && let Some(display) = gdk::Display::default()
        {
            monitor::resolve_monitor(&display, Some(name.as_str()))?;
        }
        if self.is_visible {
            self.hide();
            Ok(())
        } else {
            self.show(monitor)
        }
    }

    pub fn show(&mut self, monitor: Option<String>) -> Result<(), String> {
        if let Some(m) = monitor {
            self.monitor_override = Some(m);
        }
        let was_keeping_root_search = self.is_keeping_root_search;
        let needs_stale_rerun = self.stale_while_hidden;
        self.cancel_pop_to_root();
        // Record the previously focused window before Flash takes layer-shell keyboard focus.
        if !self.screenshot_mode && !self.is_visible {
            self.last_focused_window = paste::capture_focused_window();
            self.last_selection_text = None;
            crate::integrations::selection::capture_primary_selection_once(
                Arc::clone(&self.core),
                |text| {
                    glib::MainContext::default().invoke(move || {
                        with_app_state(move |st| {
                            if st.is_visible {
                                st.last_selection_text = text;
                            }
                        });
                    });
                },
            );
        }
        self.footer_status.set_text("");
        self.grown = was_keeping_root_search;
        if was_keeping_root_search {
            self.show_root_layout();
            if needs_stale_rerun {
                self.submit_search();
            }
        } else {
            self.show_root_layout();
            self.set_query_text("");
            if self.is_expanded || self.screenshot_mode {
                self.refresh_home();
            }
        }
        let compact = self.compact_holds();
        self.list_overlay.set_visible(!compact);
        self.apply_monitor_placement()?;
        self.is_visible = true;
        self.clip_watcher.set_panel_focused(true);
        self.sync_home_widgets();
        self.window.present();
        self.entry.grab_focus();
        self.entry.set_position(-1);
        Ok(())
    }

    pub fn hide(&mut self) {
        self.actions_panel.hide();
        self.clip_overlays.hide_all();
        self.info_overlay.hide_all();
        self.arg_strip.close();
        self.calc_hero.hide();
        self.views.on_hide();
        self.integrations.unlock_overlay.close();
        self.last_selection_text = None;
        crate::integrations::selection::clear_selection(&self.core);
        self.clip_preview.clear_cache();
        self.is_visible = false;
        self.grown = false;
        self.widget_strip.set_modifier_held(false);
        self.stop_scope_services_on_hide();
        self.clip_watcher.set_panel_focused(false);
        self.hovered_row = None;
        self.pending_action = None;
        let pop_secs = self.pop_to_root_seconds();
        let keeps_root_search = !self.screenshot_mode
            && pop_secs > 0
            && self.scope == ActiveScope::Root
            && !self.query.is_empty();
        if keeps_root_search {
            self.schedule_pop_to_root(pop_secs);
        } else {
            self.cancel_pop_to_root();
            self.reset_to_root();
        }
        self.window.set_visible(false);
        self.footer_status.set_text("");
    }

    pub(crate) fn pop_to_root_seconds(&self) -> u64 {
        self.core
            .setting_get("launcher.pop_to_root_seconds")
            .ok()
            .and_then(|raw| raw.trim().parse::<i64>().ok())
            .map_or(0, |s| s.clamp(0, 180) as u64)
    }

    pub(crate) fn refresh_visible_quicklink_icons(&mut self) {
        if !self.is_visible {
            return;
        }
        let has_quicklink = self
            .block
            .as_ref()
            .is_some_and(|b| b.rows.iter().any(|r| r.kind == kind::QUICKLINK));
        if has_quicklink {
            self.rebuild_list();
        }
    }

    pub(crate) fn read_favicon_provider(&self) -> crate::favicon_cache::FaviconProvider {
        self.core
            .setting_get("quicklinks.favicon_provider")
            .ok()
            .map_or(crate::favicon_cache::FaviconProvider::Off, |raw| {
                crate::favicon_cache::FaviconProvider::from_setting(&raw)
            })
    }

    pub(crate) fn read_is_expanded(&self) -> bool {
        self.core
            .setting_get("ui.window_mode")
            .ok()
            .is_none_or(|raw| raw.trim().trim_matches('"') != "compact")
    }

    pub(crate) fn read_vim_navigation_keys(&self) -> bool {
        self.core
            .setting_get("launcher.navigation_keys")
            .ok()
            .is_some_and(|raw| raw.trim().trim_matches('"') == "vim")
    }

    /// Matches `LauncherController+Refresh.swift`: compact mode stays at search-row height only
    /// while showing empty Root Search with no status line and before its single grow per show.
    pub(crate) fn compact_holds(&self) -> bool {
        !self.screenshot_mode
            && !self.is_expanded
            && !self.grown
            && self.scope == ActiveScope::Root
            && self.query.is_empty()
            && self.footer_status.text().is_empty()
    }

    /// Performs compact mode's single grow for the current show; never shrinks back before hide.
    pub(crate) fn grow_if_needed(&mut self) {
        if !self.is_visible || self.is_expanded || self.grown || self.compact_holds() {
            return;
        }
        self.grown = true;
        self.list_overlay.set_visible(true);
        if let Err(err) = self.apply_monitor_placement() {
            self.footer_status
                .set_text(&format!("Window placement failed: {err}"));
        }
    }

    pub(crate) fn cancel_pop_to_root(&mut self) {
        if let Some(id) = self.pop_to_root_timer.take() {
            id.remove();
        }
        self.is_keeping_root_search = false;
        self.stale_while_hidden = false;
    }

    pub(crate) fn schedule_pop_to_root(&mut self, seconds: u64) {
        self.cancel_pop_to_root();
        self.is_keeping_root_search = true;
        self.stale_while_hidden = false;
        let id = glib::timeout_add_local_once(std::time::Duration::from_secs(seconds), || {
            with_app_state(|st| {
                st.pop_to_root_timer = None;
                if st.is_visible || !st.is_keeping_root_search {
                    return;
                }
                st.is_keeping_root_search = false;
                st.stale_while_hidden = false;
                st.reset_to_root();
            });
        });
        self.pop_to_root_timer = Some(id);
    }

    /// Puts the root scope and its single list back without running a search. The panel can have
    /// been hidden inside a scope that shows a preview beside a narrow list.
    fn show_root_layout(&mut self) {
        self.scope = ActiveScope::Root;
        self.sync_scope_services(ActiveScope::Root);
        self.clip_preview.set_visible(false);
        self.clip_preview.reset_filter();
        self.clip_preview.clear_cache();
        self.file_preview.set_visible(false);
        self.file_preview.clear();
        self.scroll.set_hexpand(true);
        self.scroll.set_width_request(-1);
        self.hint_box.set_visible(true);
        self.entry
            .set_placeholder_text(Some(self.scope.placeholder()));
    }

    pub(crate) fn reset_to_root(&mut self) {
        self.show_root_layout();
        self.set_query_text("");
        if self.is_expanded || self.screenshot_mode {
            self.refresh_home();
        }
    }

    pub(crate) fn window_size_preset(&self) -> WindowSizePreset {
        self.core
            .setting_get("ui.window_size")
            .ok()
            .map_or(WindowSizePreset::Default, |raw| {
                WindowSizePreset::from_setting(&raw)
            })
    }

    pub(crate) fn show_on_policy(&self) -> monitor::ShowOnPolicy {
        self.core
            .setting_get("launcher.show_on")
            .ok()
            .map_or(monitor::ShowOnPolicy::Mouse, |raw| {
                monitor::ShowOnPolicy::from_setting(&raw)
            })
    }

    pub(crate) fn apply_monitor_placement(&self) -> Result<(), String> {
        let Some(display) = gdk::Display::default() else {
            return Ok(());
        };
        let preset = self.window_size_preset();
        let policy = self.show_on_policy();
        let info = monitor::resolve_monitor_with_policy(
            &display,
            self.monitor_override.as_deref(),
            policy,
        )?;
        let geom = monitor::panel_placement(info.out_width, info.out_height, info.reserved, preset);
        let height = if self.compact_holds() {
            crate::tokens::launcher::SEARCH_HEIGHT as i32
        } else {
            geom.height
        };
        if self.window.is_layer_window() {
            self.window.set_monitor(Some(&info.monitor));
            self.window
                .set_default_size(info.out_width, info.out_height);
        }
        self.panel.set_size_request(geom.width, height);
        self.panel.set_margin_start(geom.left);
        self.panel.set_margin_top(geom.top);
        Ok(())
    }

    pub(crate) fn shutdown_workers(&mut self) {
        self.cancel_pop_to_root();
        self.auto_quit.stop();
        self.monitor_ticker.stop_all();
        self.mpris.shutdown();
        if let Some(ov) = self.mic_mute_overlay.take() {
            ov.close();
        }
        crate::tray::shutdown();
        self.hotkeys.stop_sync();
        self.window_sync.stop();
        if let Some(mut w) = self.hypr_watcher.take() {
            w.stop();
        }
        self.views.shutdown();
        self.tools.shutdown();
        self.dictation.shutdown();
        self.capture.shutdown();
        self.integrations.shutdown();
        self.clip_watcher.stop();
        self.files_hub.stop();
    }

    pub(crate) fn handle_global_hotkey(&mut self, combo: &str) -> Result<(), String> {
        let canonical = flash_core::hotkey::canonical(combo)
            .map_err(|e| format!("invalid hotkey combo: {e}"))?;
        let launcher_combo = self
            .core
            .setting_get("commands.launcher_hotkey")
            .ok()
            .and_then(|raw| crate::settings::toml_frag::decode_string(&raw))
            .and_then(|s| flash_core::hotkey::canonical(&s).ok());
        if launcher_combo.as_deref() == Some(canonical.as_str()) {
            return self.toggle(None);
        }
        if self.tools.game_mode.is_active() {
            return Ok(());
        }
        match self.core.hotkey_fired(&canonical) {
            Ok(action) => {
                self.execute_external_action(action);
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        }
    }

    pub(crate) fn handle_global_hotkey_release(&mut self, combo: &str) -> Result<(), String> {
        let canonical = flash_core::hotkey::canonical(combo)
            .map_err(|e| format!("invalid hotkey combo: {e}"))?;
        let is_dictation_key = self.core.hotkeys().is_ok_and(|list| {
            list.iter().any(|(c, key)| {
                c == &canonical
                    && matches!(
                        key.as_str(),
                        "commands:dictation.dictate" | "commands:dictation.to_note"
                    )
            })
        });
        if is_dictation_key {
            self.dictation.controller.hotkey_released();
        }
        Ok(())
    }

    pub(crate) fn execute_external_action(&mut self, action: flash_core::Action) {
        let display = gdk::Display::default();
        self.apply_action_outcome(actions::execute(action, display.as_ref()), true);
    }

    pub(crate) fn set_query_text(&mut self, text: &str) {
        self.suppress_text_signal = true;
        self.query = text.to_owned();
        self.entry.set_text(text);
        self.entry.set_position(-1);
        self.suppress_text_signal = false;
    }

    pub(crate) fn set_status(&mut self, text: &str) {
        self.footer_status.set_text(text);
        if !text.is_empty() {
            self.grow_if_needed();
        }
    }

    pub(crate) fn reload_apps(&mut self) {
        let entries = desktop::scan_applications();
        let records: Vec<_> = entries
            .iter()
            .map(desktop::DesktopEntry::to_app_record)
            .collect();
        if let Err(e) = self.core.apps_sync(&records) {
            self.set_status(&format!("App refresh failed: {e}"));
            return;
        }
        self.window_sync.refresh_apps(&entries);
        if self.is_home && self.query.is_empty() && self.scope == ActiveScope::Root {
            self.refresh_home();
        } else {
            self.submit_search();
        }
    }

    pub(crate) fn select_row(&mut self, row_idx: usize) {
        if self.selected_row == Some(row_idx) {
            return;
        }
        self.selected_row = Some(row_idx);
        self.sync_row_styles();
        self.update_footer();
        if self.scope == ActiveScope::Clipboard {
            self.refresh_clipboard_preview();
        } else if self.scope == ActiveScope::Files {
            self.refresh_file_preview();
        }
        self.refresh_calc_hero();
        self.scroll_selected_into_view();
    }

    pub(crate) fn set_hovered(&mut self, row_idx: Option<usize>) {
        if self.screenshot_mode || self.hovered_row == row_idx {
            return;
        }
        self.hovered_row = row_idx;
        self.sync_row_styles();
    }

    pub(crate) fn move_selection(&mut self, delta: isize) {
        let count = self.layout.row_count();
        if count == 0 {
            return;
        }
        let current = self.selected_row.unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, (count - 1) as isize) as usize;
        self.select_row(next);
    }

    pub(crate) fn activate_selected(&mut self, pick: Pick) {
        let Some(row_idx) = self.selected_row else {
            return;
        };
        self.activate_row(row_idx, pick);
    }

    pub(crate) fn activate_row(&mut self, row_idx: usize, pick: Pick) {
        let Some(block) = self.block.as_ref() else {
            return;
        };
        if row_idx >= block.rows.len() {
            return;
        }
        let (qno, bno) = (block.query_no, block.block_no);
        let result = self.core.activate(qno, bno, row_idx as u32, pick);
        match result {
            Ok(action) => {
                let display = gdk::Display::default();
                self.apply_action_outcome(actions::execute(action, display.as_ref()), false);
            }
            Err(e) => {
                self.set_status(&format!("Action failed: {e}"));
            }
        }
    }

    /// Opens Settings in the next idle turn: presenting a window calls back into launcher handlers,
    /// which must find the state free.
    pub(crate) fn open_settings(&self) {
        let (app, core) = (self.app.clone(), Arc::clone(&self.core));
        glib::idle_add_local_once(move || settings::open_with_panel(&app, &core));
    }

    pub(crate) fn copy_text_own(&self, text: &str) {
        self.clip_watcher.mark_own_write(Some(text));
        if let Some(display) = gdk::Display::default() {
            let text_provider = gdk::ContentProvider::for_value(&text.to_value());
            let own_bytes = glib::Bytes::from_static(b"1");
            let own_provider = gdk::ContentProvider::for_bytes(OWN_MIME_TYPE, &own_bytes);
            let union = gdk::ContentProvider::new_union(&[text_provider, own_provider]);
            let _ = display.clipboard().set_content(Some(&union));
        }
    }

    pub(crate) fn paste_into_previous_window(&mut self) {
        let target = self.last_focused_window.take();
        self.hide();
        paste::schedule_paste(target, |msg| {
            with_app_state(move |st| st.set_status(&msg));
        });
    }

    pub(crate) fn enter_scope(&mut self, scope: ActiveScope, query: &str) {
        self.actions_panel.hide();
        let was_clip = self.scope == ActiveScope::Clipboard;
        let prev_scope = self.scope;
        let is_clip = scope == ActiveScope::Clipboard;
        let is_files = scope == ActiveScope::Files;
        self.scope = scope;
        self.views.on_scope_change(prev_scope, scope, &self.core);
        self.hint_box.set_visible(scope == ActiveScope::Root);
        self.clip_preview.set_visible(is_clip);
        self.file_preview.set_visible(is_files);
        if is_clip {
            let raw_tags = self
                .core
                .setting_get("clipboard_history.app_tags")
                .unwrap_or_default();
            self.clip_preview
                .set_tags(clipboard_preview::tags_from_app_tags(&raw_tags));
            self.scroll.set_hexpand(false);
            self.scroll
                .set_width_request(clipboard_preview::CLIPBOARD_LIST_WIDTH);
        } else if is_files {
            if was_clip {
                self.clip_preview.reset_filter();
                self.clip_preview.clear_cache();
            }
            self.scroll.set_hexpand(false);
            self.scroll
                .set_width_request(clipboard_preview::CLIPBOARD_LIST_WIDTH);
        } else {
            if was_clip {
                self.clip_preview.reset_filter();
                self.clip_preview.clear_cache();
            }
            self.file_preview.clear();
            self.scroll.set_hexpand(true);
            self.scroll.set_width_request(-1);
        }
        self.entry.set_placeholder_text(Some(scope.placeholder()));
        self.set_query_text(query);
        self.set_status("");
        if scope != ActiveScope::Root {
            self.grow_if_needed();
        }
        self.sync_scope_services(scope);
        if scope == ActiveScope::Root && query.is_empty() {
            self.refresh_home();
        } else {
            self.submit_search();
        }
    }

    pub(crate) fn refresh_clipboard_preview(&mut self) {
        if self.scope != ActiveScope::Clipboard {
            return;
        }
        let Some(row_idx) = self.selected_row else {
            self.clip_preview.next_generation();
            self.clip_preview.show(&PreviewData::empty());
            return;
        };
        let Some(block) = self.block.as_ref() else {
            self.clip_preview.next_generation();
            self.clip_preview.show(&PreviewData::empty());
            return;
        };
        let Some(row) = block.rows.get(row_idx) else {
            self.clip_preview.next_generation();
            self.clip_preview.show(&PreviewData::empty());
            return;
        };
        let key = self
            .core
            .row_item_key(block.query_no, block.block_no, row_idx as u32)
            .ok()
            .unwrap_or_default();
        let Some(id) = crate::row_actions_exec::clip_id_from_key(&key).map(str::to_owned) else {
            self.clip_preview.next_generation();
            self.clip_preview
                .show(&PreviewData::placeholder(&row.title, &row.subtitle));
            return;
        };
        if let Some(cached) = self.clip_preview.cached(&id).cloned() {
            self.clip_preview.next_generation();
            self.clip_preview.show(&cached);
            return;
        }
        self.clip_preview
            .show(&PreviewData::placeholder(&row.title, &row.subtitle));
        let token = self.clip_preview.next_generation();
        let copied_ago = clipboard_preview::extract_copied_age(&row.subtitle);
        ClipboardPreviewPane::load_async(self.core.clone(), id, token, copied_ago);
    }

    pub(crate) fn refresh_file_preview(&self) {
        if self.scope != ActiveScope::Files {
            return;
        }
        let Some(row_idx) = self.selected_row else {
            self.file_preview.clear();
            return;
        };
        let Some(row) = self.block.as_ref().and_then(|b| b.rows.get(row_idx)) else {
            self.file_preview.clear();
            return;
        };
        if row.is_file_or_folder() && !row.icon_key.is_empty() {
            self.file_preview.show_path(&row.icon_key);
        } else {
            self.file_preview.clear();
        }
    }

    pub(crate) fn refresh_calc_hero(&self) {
        if self.scope != ActiveScope::Root && self.scope != ActiveScope::Calculator {
            self.calc_hero.hide();
            return;
        }
        let Some(row_idx) = self.selected_row else {
            self.calc_hero.hide();
            return;
        };
        let Some(row) = self.block.as_ref().and_then(|b| b.rows.get(row_idx)) else {
            self.calc_hero.hide();
            return;
        };
        if row.kind == kind::CALC && !row.title.is_empty() {
            let tag = if row.accessory.is_empty() {
                "Calculator"
            } else {
                &row.accessory
            };
            self.calc_hero.update(&row.subtitle, &row.title, tag);
        } else {
            self.calc_hero.hide();
        }
    }
}

#[cfg(test)]
mod tests {
    use gtk4::gio;

    use super::*;

    #[test]
    fn nested_state_calls_defer_without_panicking_and_run_once_free() {
        gtk4::init().expect("a display");
        let app = Application::builder()
            .application_id("app.flashlauncher.flash.reentry-test")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let dir = std::env::temp_dir().join(format!("flash-linux-reentry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = PanelApp::build(&app, &dir, false, true, None, false).unwrap();

        let ran = Rc::new(std::cell::Cell::new(0u32));
        let ran_cb = ran.clone();
        // Hold an exclusive borrow while queueing nested show/refresh/hide transitions and
        // pointer enter/leave signals; GTK4 allows only one default main context per process.
        let guard = state.borrow_mut();
        with_app_state(move |st| {
            let _ = st.show(None);
            st.refresh_home();
            st.hide();
            ran_cb.set(ran_cb.get() + 1);
        });
        assert_eq!(ran.get(), 0, "must defer while borrowed");
        drop(guard);

        crate::rows::assert_hover_under_pointer_survives(&state);

        let ctx = glib::MainContext::default();
        for _ in 0..8 {
            while ctx.iteration(false) {}
        }
        assert_eq!(ran.get(), 1, "deferred callback must run once borrow drops");
        assert!(!state.borrow().is_visible);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
