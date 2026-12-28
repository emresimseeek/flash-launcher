//! Constructs the GTK4 layer-shell launcher window, widgets, controllers, and watchers.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::thread;

use flash_core::abi::Pick;
use gtk4::glib;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, Entry, EventControllerKey, GestureClick, Image,
    Label, Orientation, Overlay, PolicyType, ScrolledWindow, Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::actions_panel::ActionPanel;
use crate::argument_strip::ArgumentStrip;
use crate::calc_hero::CalcHero;
use crate::clip_overlays::ClipOverlays;
use crate::clipboard_preview::ClipboardPreviewPane;
use crate::clipboard_watch::{self, ClipboardWatcherHandle};
use crate::desktop;
use crate::fade_mask::FadeMaskBox;
use crate::file_preview::FilePreviewPane;
use crate::files_hub::FilesHub;
use crate::icons::IconCache;
use crate::info_overlay::InfoOverlay;
use crate::layout::ListLayout;
use crate::monitor::{self, WindowSizePreset};
use crate::panel::{
    APP_STATE, ActiveScope, ENTER_GLYPH, MESSAGE_LINES, PRIMARY_MOD_LABEL, PanelApp,
    REFERENCE_MONITOR_HEIGHT, REFERENCE_MONITOR_WIDTH, ROOT_PLACEHOLDER, TAB_GLYPH,
    dispatch_apps_reload, dispatch_core_event,
};
use crate::rows::make_keycap;
use crate::settings;
use crate::tokens;

impl PanelApp {
    pub fn build(
        app: &Application,
        data_dir: &Path,
        layer_shell_enabled: bool,
        dark: bool,
        monitor_override: Option<String>,
        screenshot_mode: bool,
    ) -> Result<Rc<RefCell<Self>>, String> {
        let random_key = read_random_key()?;
        let core = settings::new_core(data_dir, Arc::new(dispatch_core_event), random_key)?;
        let dark = settings::install_panel_theme(&core, dark, screenshot_mode);
        crate::locale_feed::start(&core);
        crate::plugins_ui::sync_plugin_env(&core, dark);

        // Initial desktop application sync.
        let entries = desktop::scan_applications();
        let records: Vec<_> = entries
            .iter()
            .map(desktop::DesktopEntry::to_app_record)
            .collect();
        if !records.is_empty()
            && let Err(err) = core.apps_sync(&records)
        {
            crate::panel::report_core_error("apps_sync", &err);
        }

        let icons = IconCache::new();
        icons.set_plugin_paths(crate::plugins_ui::plugin_icon_paths(&core));
        let initial_favicon_provider = core
            .setting_get("quicklinks.favicon_provider")
            .ok()
            .map_or(crate::favicon_cache::FaviconProvider::Off, |raw| {
                crate::favicon_cache::FaviconProvider::from_setting(&raw)
            });
        let favicons = crate::favicon_cache::FaviconCache::new(
            data_dir.join("favicons"),
            initial_favicon_provider,
        );
        favicons.set_on_ready(|| {
            crate::panel::with_app_state(|st| st.refresh_visible_quicklink_icons());
        });
        let window = Window::builder()
            .application(app)
            .title("Flash")
            .decorated(false)
            .resizable(layer_shell_enabled)
            .css_classes(["flash-window"])
            .build();

        if layer_shell_enabled {
            window.init_layer_shell();
            window.set_layer(Layer::Overlay);
            window.set_namespace(Some("flash"));
            window.set_keyboard_mode(if screenshot_mode {
                KeyboardMode::None
            } else {
                KeyboardMode::Exclusive
            });
            window.set_anchor(Edge::Top, true);
            window.set_anchor(Edge::Bottom, true);
            window.set_anchor(Edge::Left, true);
            window.set_anchor(Edge::Right, true);
            window.set_exclusive_zone(-1);
        }

        let initial_geom = monitor::responsive_panel_geometry(
            REFERENCE_MONITOR_WIDTH,
            REFERENCE_MONITOR_HEIGHT,
            WindowSizePreset::Default,
        );
        let panel_w = initial_geom.width;
        let panel_h = initial_geom.height;

        let panel = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .width_request(panel_w)
            .height_request(panel_h)
            .halign(Align::Start)
            .valign(Align::Start)
            .overflow(gtk4::Overflow::Hidden)
            .css_classes(["flash-panel"])
            .build();

        // Prevent backdrop clicks inside the panel from dismissing it.
        let panel_click = GestureClick::new();
        panel_click.set_propagation_phase(gtk4::PropagationPhase::Bubble);
        panel_click.connect_pressed(|gesture, _, _, _| {
            gesture.set_state(gtk4::EventSequenceState::Claimed);
        });
        panel.add_controller(panel_click);

        // Search row
        let search_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .valign(Align::Center)
            .vexpand(false)
            .height_request(tokens::launcher::SEARCH_HEIGHT as i32)
            .css_classes(["flash-search-row"])
            .build();

        let mark_size = tokens::launcher::SEARCH_ICON_SIZE as i32;
        let search_mark = Image::builder()
            .width_request(mark_size)
            .height_request(mark_size)
            .pixel_size(mark_size)
            .halign(Align::Center)
            .valign(Align::Center)
            .build();
        if let Some(tex) = icons.search_mark_texture(dark, mark_size) {
            search_mark.set_paintable(Some(&tex));
        }

        let entry = Entry::builder()
            .hexpand(true)
            .valign(Align::Center)
            .has_frame(false)
            .placeholder_text(ROOT_PLACEHOLDER)
            .css_classes(["flash-search-entry"])
            .build();
        // GTK's Insert key switches to overwriting, with a block for a caret; macOS has no such mode.
        entry.connect_overwrite_mode_notify(|e| {
            if e.is_overwrite_mode() {
                e.set_overwrite_mode(false);
            }
        });

        let hint_box = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(tokens::space::XS as i32)
            .valign(Align::Center)
            .build();
        let hint_label = Label::builder()
            .label("Clipboard")
            .valign(Align::Center)
            .css_classes(["flash-search-hint"])
            .build();
        let hint_key = make_keycap(TAB_GLYPH, false);
        hint_box.append(&hint_label);
        hint_box.append(&hint_key);

        let clip_preview = ClipboardPreviewPane::new(&icons);
        let clip_watcher = ClipboardWatcherHandle::new();
        let file_preview = FilePreviewPane::new();
        let files_hub = FilesHub::new(core.clone());
        let arg_strip = ArgumentStrip::new();
        let calc_hero = CalcHero::new();
        let monitor_ticker = crate::system::MonitorTicker::new(core.clone());
        let monitor_bento = crate::system::MonitorBento::new();
        let widget_strip = crate::system::WidgetStrip::new(
            || crate::panel::with_app_state(|st| st.enter_scope(ActiveScope::Monitor, "")),
            || crate::panel::with_app_state(|st| st.enter_scope(ActiveScope::NowPlaying, "")),
        );
        let mpris = crate::media::MprisService::new(core.clone());
        let mpris_for_view = mpris.clone();
        let media_view = crate::media::MediaControllerView::new(move |tok, act| {
            let m = mpris_for_view.clone();
            crate::panel::spawn_worker("flash-media-ctrl", move || {
                if let Err(msg) = m.send_action(Some(&tok), act) {
                    crate::panel::show_status_from_worker(msg);
                }
            });
        });
        media_view.set_data_dir(data_dir.to_path_buf());
        let bt_service = crate::devices::BluetoothService::new();
        let wifi_service = crate::devices::WifiService::new();
        let tray_monitor_enabled =
            !screenshot_mode && !cfg!(test) && crate::tray::is_monitor_enabled_in(data_dir);

        search_row.append(&search_mark);
        search_row.append(&entry);
        search_row.append(&arg_strip.root);
        search_row.append(&hint_box);
        let panel_overlay = Overlay::builder().vexpand(true).hexpand(true).build();
        let panel_content = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .vexpand(true)
            .hexpand(true)
            .build();
        search_row.append(&clip_preview.filter_dropdown);
        panel_content.append(&search_row);
        panel_content.append(&widget_strip.root);
        panel_content.append(&monitor_bento.root);
        panel_content.append(&calc_hero.root);

        // List area with optional split-pane preview and floating bottom-right footer capsule overlaid.
        let list_overlay = Overlay::builder().vexpand(true).hexpand(true).build();

        let list_split = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .vexpand(true)
            .hexpand(true)
            .build();

        let list_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .css_classes(["flash-list-box"])
            .build();

        // Beside a preview the list keeps its set width whatever the row texts ask for.
        let scroll = ScrolledWindow::builder()
            .propagate_natural_width(false)
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .vexpand(true)
            .hexpand(true)
            .css_classes(["flash-list-scroll"])
            .child(&list_box)
            .build();
        let masked_scroll = FadeMaskBox::new(&scroll);
        list_split.append(&masked_scroll);
        list_split.append(&clip_preview.divider);
        list_split.append(&clip_preview.root);
        list_split.append(&file_preview.divider);
        list_split.append(&file_preview.root);
        list_overlay.set_child(Some(&list_split));

        let message_label = Label::builder()
            .label("")
            .wrap(true)
            .lines(MESSAGE_LINES)
            .justify(gtk4::Justification::Center)
            .halign(Align::Center)
            .valign(Align::Center)
            .visible(false)
            .css_classes(["flash-status-message"])
            .build();
        list_overlay.add_overlay(&message_label);

        // Floating footer zone (status text on left, glass capsule on right)
        let footer_zone = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .hexpand(true)
            .halign(Align::Fill)
            .valign(Align::End)
            .can_target(true)
            .css_classes(["flash-footer-zone"])
            .build();

        let footer_status = Label::builder()
            .label("")
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .valign(Align::Center)
            .css_classes(["flash-footer-status"])
            .build();

        let footer_capsule = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .valign(Align::Center)
            .css_classes(["flash-footer-capsule"])
            .build();

        let enter_btn = Button::builder()
            .can_focus(false)
            .css_classes(["flash-footer-btn"])
            .build();
        let enter_inner = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .valign(Align::Center)
            .build();
        let enter_label = Label::builder()
            .label("")
            .valign(Align::Center)
            .css_classes(["flash-footer-action-label"])
            .build();
        enter_inner.append(&enter_label);
        enter_inner.append(&make_keycap(ENTER_GLYPH, false));
        enter_btn.set_child(Some(&enter_inner));

        let alt_label = Label::builder()
            .label("")
            .valign(Align::Center)
            .visible(false)
            .css_classes(["flash-footer-alt-label"])
            .build();

        let footer_sep = GtkBox::builder()
            .valign(Align::Center)
            .visible(false)
            .css_classes(["flash-footer-sep"])
            .build();

        let actions_btn = Button::builder()
            .can_focus(false)
            .css_classes(["flash-footer-btn"])
            .build();
        let actions_inner = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .valign(Align::Center)
            .build();
        let actions_label = Label::builder()
            .label("Actions")
            .valign(Align::Center)
            .css_classes(["flash-footer-actions-label"])
            .build();
        let actions_keys = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(tokens::space::XS as i32)
            .valign(Align::Center)
            .build();
        actions_keys.append(&make_keycap(PRIMARY_MOD_LABEL, false));
        actions_keys.append(&make_keycap("K", false));
        actions_inner.append(&actions_label);
        actions_inner.append(&actions_keys);
        actions_btn.set_child(Some(&actions_inner));

        footer_capsule.append(&enter_btn);
        footer_capsule.append(&alt_label);
        footer_capsule.append(&footer_sep);
        footer_capsule.append(&actions_btn);

        footer_zone.append(&footer_status);
        footer_zone.append(&footer_capsule);
        list_overlay.add_overlay(&media_view.root);
        list_overlay.set_measure_overlay(&media_view.root, false);
        list_overlay.add_overlay(&footer_zone);
        list_overlay.set_measure_overlay(&footer_zone, false);

        let clip_overlays = ClipOverlays::new();
        list_overlay.add_overlay(&clip_overlays.editor_root);
        list_overlay.set_measure_overlay(&clip_overlays.editor_root, false);

        let info_overlay = InfoOverlay::new();
        list_overlay.add_overlay(&info_overlay.ql_root);
        list_overlay.set_measure_overlay(&info_overlay.ql_root, false);

        let actions_panel = ActionPanel::new(&icons);
        let views = crate::launcher_views::LauncherViews::new(
            core.clone(),
            data_dir.to_path_buf(),
            &list_overlay,
        );
        let integrations = crate::integrations::IntegrationsState::new(core.clone(), &list_overlay);
        integrations.focus.set_desktop_entries(entries.clone());
        integrations.focus.adopt_persisted();
        list_overlay.add_overlay(&actions_panel.scrim);
        list_overlay.set_measure_overlay(&actions_panel.scrim, false);
        list_overlay.add_overlay(&actions_panel.container);
        list_overlay.set_measure_overlay(&actions_panel.container, false);

        panel_content.append(&list_overlay);
        panel_overlay.set_child(Some(&panel_content));

        // Modal scrim overlays sit above the whole panel (search row + list + footer) so the
        // dimmed backdrop reads as one unified surface.
        panel_overlay.add_overlay(&clip_overlays.rename_root);
        panel_overlay.set_measure_overlay(&clip_overlays.rename_root, false);
        panel_overlay.add_overlay(&clip_overlays.save_root);
        panel_overlay.set_measure_overlay(&clip_overlays.save_root, false);
        panel_overlay.add_overlay(&info_overlay.info_root);
        panel_overlay.set_measure_overlay(&info_overlay.info_root, false);

        panel.append(&panel_overlay);

        // Full-screen transparent backdrop catches outside clicks to dismiss cleanly.
        let backdrop = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .build();
        backdrop.append(&panel);
        window.set_child(Some(&backdrop));

        let backdrop_click = GestureClick::new();
        backdrop_click.connect_pressed(|_, _, _, _| {
            crate::panel::with_app_state(|st| st.hide());
        });
        backdrop.add_controller(backdrop_click);

        let initial_expanded = core
            .setting_get("ui.window_mode")
            .ok()
            .is_none_or(|raw| raw.trim().trim_matches('"') != "compact");
        let initial_vim_nav = core
            .setting_get("launcher.navigation_keys")
            .ok()
            .is_some_and(|raw| raw.trim().trim_matches('"') == "vim");

        let state = Rc::new(RefCell::new(Self {
            app: app.clone(),
            window: window.clone(),
            panel: panel.clone(),
            list_overlay,
            entry: entry.clone(),
            hint_box,
            scroll,
            list_box,
            message_label,
            footer_status,
            footer_capsule,
            enter_btn: enter_btn.clone(),
            enter_label,
            alt_label,
            footer_sep,
            actions_btn: actions_btn.clone(),
            actions_panel,
            clip_overlays,
            info_overlay,
            arg_strip,
            calc_hero,
            clip_preview,
            clip_watcher: clip_watcher.clone(),
            file_preview,
            files_hub,
            data_dir: data_dir.to_path_buf(),
            monitor_ticker: monitor_ticker.clone(),
            monitor_bento,
            widget_strip,
            mpris: mpris.clone(),
            media_view,
            mic_mute_overlay: None,
            bt_service,
            wifi_service,
            tray_monitor_enabled,
            hotkeys: crate::hotkeys::HotkeyHandle::disabled(),
            hypr_watcher: None,
            window_sync: crate::hypr_windows::WindowSyncHandle::disabled(),
            auto_quit: crate::auto_quit::AutoQuitController::new(),
            capture: crate::capture::CaptureState::new(),
            views,
            tools: crate::tools::ToolsState::default(),
            integrations,
            dictation: crate::dictation::DictationState::new(core.clone(), data_dir),
            core: core.clone(),
            icons,
            favicons,
            scope: ActiveScope::Root,
            query: String::new(),
            block: None,
            layout: ListLayout::empty(),
            selected_row: None,
            hovered_row: None,
            row_widgets: Vec::new(),
            pending_query_no: 0,
            pending_action: None,
            last_focused_window: None,
            monitor_override,
            screenshot_mode,
            is_home: true,
            is_expanded: initial_expanded,
            grown: false,
            vim_navigation_keys: initial_vim_nav,
            pop_to_root_timer: None,
            is_keeping_root_search: false,
            stale_while_hidden: false,
            last_selection_text: None,
            suppress_text_signal: false,
            is_visible: false,
            plugin_state: crate::plugins_ui::PluginRuntimeState::default(),
        }));

        APP_STATE.with(|slot| {
            *slot.borrow_mut() = Some(state.clone());
        });

        // Wire search text changes.
        entry.connect_changed(|e| {
            let text = e.text().to_string();
            APP_STATE.with(|slot| {
                if let Some(rc) = slot.borrow().clone() {
                    // GTK fires `changed` synchronously while `set_query_text` holds the borrow
                    // with `suppress_text_signal = true`; deferring would trigger a stale search.
                    let Ok(mut st) = rc.try_borrow_mut() else {
                        return;
                    };
                    if st.suppress_text_signal {
                        return;
                    }
                    st.on_text_changed(text);
                }
            });
        });

        // Wire footer buttons.
        enter_btn.connect_clicked(|_| {
            crate::panel::with_app_state(|st| st.activate_selected(Pick::Primary));
        });
        actions_btn.connect_clicked(|_| {
            crate::panel::with_app_state(|st| st.open_actions());
        });

        // Wire keyboard shortcuts on the window (capture phase so Entry doesn't swallow Esc/Tab/Arrows).
        // Key callbacks must return `glib::Propagation` synchronously and cannot be deferred to idle;
        // if state is already borrowed by a nested GTK call, yield with `Proceed` instead of panicking.
        let key_ctrl = EventControllerKey::new();
        key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        key_ctrl.connect_key_pressed(|_, keyval, _, mods| {
            APP_STATE.with(|slot| {
                let Some(rc) = slot.borrow().clone() else {
                    return glib::Propagation::Proceed;
                };
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return glib::Propagation::Proceed;
                };
                st.on_key_pressed(keyval, mods)
            })
        });
        key_ctrl.connect_key_released(|_, keyval, _, mods| {
            APP_STATE.with(|slot| {
                let Some(rc) = slot.borrow().clone() else {
                    return;
                };
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return;
                };
                st.on_key_released(keyval, mods);
            });
        });
        window.connect_is_active_notify(|w| {
            if !w.is_active() {
                crate::panel::with_app_state(|st| st.widget_strip.set_modifier_held(false));
            }
        });
        window.add_controller(key_ctrl);

        // Wire on-demand System Monitor & MPRIS callbacks to the GTK thread.
        monitor_ticker.set_snapshot_callback(|snap, scope_active| {
            crate::panel::with_app_state(move |st| {
                if scope_active {
                    st.monitor_bento.update(&snap);
                }
                if st.widget_strip.root.is_visible() {
                    st.widget_strip.update_system(&snap);
                }
                if st.tray_monitor_enabled {
                    crate::tray::set_monitor_line(Some(snap.compact_summary()));
                }
            });
        });
        mpris.set_on_change(|tracks| {
            crate::panel::with_app_state(move |st| {
                if let Some(primary) = tracks.iter().find(|t| t.playing).or_else(|| tracks.first())
                {
                    st.widget_strip.update_media(
                        &primary.title,
                        &primary.subtitle(),
                        primary.playing,
                    );
                } else {
                    st.widget_strip.update_media("", "", false);
                }
                if st.scope == ActiveScope::NowPlaying {
                    st.media_view.update(tracks);
                }
            });
        });

        // Build initial home block immediately so first open is instant.
        state.borrow_mut().refresh_home();
        if layer_shell_enabled && let Err(e) = state.borrow().apply_monitor_placement() {
            return Err(e);
        }

        // Start watching XDG application folders.
        let watch_dirs = desktop::application_dirs();
        let (tx, rx) = mpsc::channel();
        if let Some(watcher) = desktop::start_watcher(watch_dirs, tx)
            && let Err(err) = thread::Builder::new()
                .name("flash-apps-watch".to_owned())
                .spawn(move || {
                    let _watcher = watcher;
                    while rx.recv().is_ok() {
                        while rx.recv_timeout(desktop::WATCH_DEBOUNCE).is_ok() {}
                        dispatch_apps_reload();
                    }
                })
        {
            eprintln!("flash-linux: failed to start desktop watcher thread: {err}");
        }

        // Watch Wayland clipboard changes, index/watch [files] roots, bind global hotkeys, and
        // listen on Hyprland socket2 (skipped in screenshot mode and unit tests).
        if !screenshot_mode && !cfg!(test) {
            clipboard_watch::start(core.clone(), clip_watcher);
            crate::tray::init(core.clone(), data_dir.to_path_buf(), dark);
            if tray_monitor_enabled {
                monitor_ticker.set_active(crate::system::MonitorConsumer::Tray, true);
            }
            let default_dir = crate::default_data_dir();
            let hotkeys = crate::hotkeys::HotkeyHandle::start(
                data_dir.to_path_buf(),
                default_dir,
                core.clone(),
            );
            let hk_for_events = hotkeys.clone();
            let window_sync = crate::hypr_windows::WindowSyncHandle::start(core.clone(), &entries);
            let win_for_events = window_sync.clone();
            let gm_data_dir = state.borrow().data_dir.clone();
            let hypr_watcher = crate::hypr_events::HyprEventWatcher::start(move |ev| match ev {
                crate::hypr_events::HyprEvent::ConfigReloaded => {
                    hk_for_events.rebind_all();
                }
                crate::hypr_events::HyprEvent::Reconnected => {
                    hk_for_events.rebind_all();
                    win_for_events.sync();
                }
                crate::hypr_events::HyprEvent::WindowsChanged => {
                    win_for_events.sync();
                    let cfg = crate::tools::game_mode_guard::load_config(&gm_data_dir);
                    let fs = crate::tools::game_mode_guard::probe_fullscreen_game(&cfg);
                    glib::MainContext::default().invoke(move || {
                        crate::panel::with_app_state(move |st| {
                            st.tools.game_mode.set_active_flag(fs);
                            st.integrations.focus.enforce_open_windows();
                        });
                    });
                }
                crate::hypr_events::HyprEvent::ActiveWindow(class) => {
                    win_for_events.sync();
                    let cfg = crate::tools::game_mode_guard::load_config(&gm_data_dir);
                    let fs = crate::tools::game_mode_guard::probe_fullscreen_game(&cfg);
                    glib::MainContext::default().invoke(move || {
                        crate::panel::with_app_state(move |st| {
                            st.tools.game_mode.set_active_flag(fs);
                            st.integrations.focus.enforce_open_windows();
                            st.auto_quit.on_active_window(&class);
                        });
                    });
                }
            });
            let mut st = state.borrow_mut();
            st.tools.game_mode.load(&st.data_dir);
            st.hotkeys = hotkeys;
            st.window_sync = window_sync;
            st.hypr_watcher = hypr_watcher;
            st.files_hub.start();
            st.views.timers.reconcile_if_persisted();
            let core_for_aq = Arc::clone(&st.core);
            st.auto_quit.reload_settings(&core_for_aq);
        }

        Ok(state)
    }
}

fn read_random_key() -> Result<[u8; 32], String> {
    use std::io::Read;
    let mut key = [0u8; 32];
    let mut file = std::fs::File::open("/dev/urandom")
        .map_err(|e| format!("Failed to open /dev/urandom: {e}"))?;
    file.read_exact(&mut key)
        .map_err(|e| format!("Failed to read random key: {e}"))?;
    if key.iter().all(|&b| b == 0) {
        return Err("OS random source returned an all-zero key".to_owned());
    }
    Ok(key)
}
