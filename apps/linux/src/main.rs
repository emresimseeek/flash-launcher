//! Flash for Linux: GTK4 + layer-shell launcher panel backed by `flash-core`.
#![forbid(unsafe_code)]

mod actions;
mod actions_panel;
mod argument_strip;
mod audio;
mod auto_quit;
mod block;
mod calc_hero;
mod calendar;
mod capture;
mod clean_keyboard;
mod cli;
mod clip_overlays;
mod clipboard_preview;
mod clipboard_watch;
mod confirm_dialog;
mod desktop;
mod devices;
mod dictation;
mod fade_mask;
mod favicon_cache;
mod feature_css;
mod file_preview;
mod files_hub;
mod floating;
mod form_view;
mod grid_view;
mod hotkeys;
mod hypr_events;
mod hypr_windows;
mod hyprland;
mod icons;
mod icons_machined;
mod icons_palette;
mod image_tools;
mod info_overlay;
mod input;
mod integrations;
mod ipc;
mod launcher_views;
mod layout;
mod locale_feed;
mod media;
mod monitor;
mod network_info;
mod notes;
mod notifications;
mod overlays;
mod page_view;
mod panel;
mod panel_build;
mod panel_outcomes;
mod panel_overlays;
mod panel_results;
mod paste;
mod plugins_ui;
mod preview;
mod qr_media;
mod qr_view;
mod recorder;
mod row_actions_exec;
mod rows;
mod secrets;
mod settings;
mod shell_output_view;
mod shortcuts;
mod system;
mod system_cmds;
mod terminal_runner;
mod theme;
mod theme_overlays;
mod timers_reconciler;
mod tokens;
mod tools;
mod tray;
mod whats_new;
mod window_ops;

use std::env;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use gtk4::Application;
use gtk4::gio::ApplicationFlags;
use gtk4::glib;
use gtk4::prelude::*;

use crate::cli::{CliCommand, ScreenshotOptions, parse_args};
use crate::ipc::IpcCommand;
use crate::panel::PanelApp;

fn default_data_dir() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("flash")
}

fn main() -> glib::ExitCode {
    let cli = match parse_args() {
        Ok(args) => args,
        Err(msg) => {
            eprintln!("flash-linux: {msg}");
            return glib::ExitCode::FAILURE;
        }
    };

    let sock = ipc::socket_path(&cli.data_dir);
    match cli.command {
        CliCommand::Toggle => match ipc::send_command(&sock, IpcCommand::Toggle(cli.monitor)) {
            Ok(true) => glib::ExitCode::SUCCESS,
            Ok(false) => {
                eprintln!("flash-linux: no running instance found");
                glib::ExitCode::FAILURE
            }
            Err(msg) => {
                eprintln!("flash-linux: {msg}");
                glib::ExitCode::FAILURE
            }
        },
        CliCommand::Hotkey(combo) => match ipc::send_command(&sock, IpcCommand::Hotkey(combo)) {
            Ok(true) => glib::ExitCode::SUCCESS,
            Ok(false) => {
                eprintln!("flash-linux: no running instance found");
                glib::ExitCode::FAILURE
            }
            Err(msg) => {
                eprintln!("flash-linux: {msg}");
                glib::ExitCode::FAILURE
            }
        },
        CliCommand::HotkeyRelease(combo) => {
            match ipc::send_command(&sock, IpcCommand::HotkeyRelease(combo)) {
                Ok(true) => glib::ExitCode::SUCCESS,
                Ok(false) => {
                    eprintln!("flash-linux: no running instance found");
                    glib::ExitCode::FAILURE
                }
                Err(msg) => {
                    eprintln!("flash-linux: {msg}");
                    glib::ExitCode::FAILURE
                }
            }
        }
        CliCommand::Settings => match ipc::send_command(&sock, IpcCommand::Settings) {
            Ok(true) => glib::ExitCode::SUCCESS,
            Ok(false) => run_daemon_settings(cli.data_dir, sock, cli.monitor),
            Err(msg) => {
                eprintln!("flash-linux: {msg}");
                glib::ExitCode::FAILURE
            }
        },
        CliCommand::Notes(target) => {
            match ipc::send_command(&sock, IpcCommand::Notes(target.clone())) {
                Ok(true) => glib::ExitCode::SUCCESS,
                Ok(false) => run_daemon_notes(cli.data_dir, sock, cli.monitor, target),
                Err(msg) => {
                    eprintln!("flash-linux: {msg}");
                    glib::ExitCode::FAILURE
                }
            }
        }
        CliCommand::NotesHost {
            monitor: mon,
            tab,
            sample,
            dark: d,
        } => run_notes_host(cli.data_dir, mon, tab, sample, d),
        CliCommand::Calendar(key) => {
            match ipc::send_command(&sock, IpcCommand::Calendar(key.clone())) {
                Ok(true) => glib::ExitCode::SUCCESS,
                Ok(false) => {
                    eprintln!("flash-linux: no running instance found");
                    glib::ExitCode::FAILURE
                }
                Err(msg) => {
                    eprintln!("flash-linux: {msg}");
                    glib::ExitCode::FAILURE
                }
            }
        }
        CliCommand::CalendarHost {
            monitor: mon,
            view,
            inspector,
            sample,
            dark: d,
        } => run_calendar_host(cli.data_dir, mon, view, inspector, sample, d),
        CliCommand::FloatHost {
            monitor: mon,
            kind,
            dark: d,
        } => run_float_host(cli.data_dir, mon, kind, d),
        CliCommand::SettingsHost {
            monitor: mon,
            page,
            dark: d,
            accent,
            size,
        } => run_settings_host(cli.data_dir, mon, page, d, accent, size),
        CliCommand::Quit => match ipc::send_command(&sock, IpcCommand::Quit) {
            Ok(true) => glib::ExitCode::SUCCESS,
            Ok(false) => {
                eprintln!("flash-linux: no running instance found");
                glib::ExitCode::FAILURE
            }
            Err(msg) => {
                eprintln!("flash-linux: {msg}");
                glib::ExitCode::FAILURE
            }
        },
        CliCommand::Screenshot(opts) => run_screenshot(cli.data_dir, opts),
        CliCommand::Preview { scene, dark } => run_preview(cli.data_dir, cli.monitor, scene, dark),
        // A second start at login must not open the panel of the running instance.
        CliCommand::Run if cli.background && ipc::is_running(&sock) => glib::ExitCode::SUCCESS,
        CliCommand::Run => match ipc::send_command(&sock, IpcCommand::Show(cli.monitor.clone())) {
            Ok(true) => glib::ExitCode::SUCCESS,
            Ok(false) => run_daemon(cli.data_dir, sock, cli.monitor, cli.background),
            Err(msg) => {
                eprintln!("flash-linux: {msg}");
                glib::ExitCode::FAILURE
            }
        },
    }
}

fn run_screenshot(data_dir: PathBuf, opts: ScreenshotOptions) -> glib::ExitCode {
    let app = Application::builder()
        .application_id("app.flashlauncher.flash")
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();

    let use_layer_shell = opts.monitor.is_some();
    app.connect_activate(move |app| {
        let hold = app.hold();
        match PanelApp::build(
            app,
            &data_dir,
            use_layer_shell,
            opts.dark,
            opts.monitor.clone(),
            true,
        ) {
            Ok(panel_app) => {
                if let Err(e) = PanelApp::render_screenshot(&panel_app, &opts) {
                    eprintln!("flash-linux: screenshot failed: {e}");
                    std::process::exit(1);
                }
            }
            Err(e) => {
                eprintln!("flash-linux: {e}");
                std::process::exit(1);
            }
        }
        drop(hold);
        app.quit();
    });

    app.run_with_args::<&str>(&[])
}

fn run_settings_host(
    data_dir: PathBuf,
    monitor: String,
    page: settings::SettingsPage,
    dark: Option<bool>,
    accent: Option<theme::AccentChoice>,
    size: Option<(i32, i32)>,
) -> glib::ExitCode {
    let app = Application::builder()
        .application_id("app.flashlauncher.flash")
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let core_cfg = flash_core::CoreConfig {
            data_dir: data_dir.clone(),
            fallbacks: true,
            windows: true,
            window_layouts: true,
            notes: true,
            calendar: true,
            timers: true,
            settings_panes: false,
            host_services: Some(std::sync::Arc::new(secrets::SecretServiceHost::new())),
            ..Default::default()
        };
        let core = match flash_core::Core::new(core_cfg) {
            Ok(c) => std::sync::Arc::new(c),
            Err(e) => {
                eprintln!("flash-linux: Core startup failed: {e}");
                std::process::exit(1);
            }
        };
        if let Err(e) = settings::run_host(app, core, &monitor, page, dark, accent, size) {
            eprintln!("flash-linux: {e}");
            std::process::exit(1);
        }
    });
    app.run_with_args::<&str>(&[])
}

fn run_float_host(
    data_dir: PathBuf,
    monitor: String,
    kind: floating::FloatingKind,
    dark: Option<bool>,
) -> glib::ExitCode {
    let app = Application::builder()
        .application_id("app.flashlauncher.flash")
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        if let Err(e) = floating::run_host(app, &data_dir, kind, &monitor, dark) {
            eprintln!("flash-linux: {e}");
            std::process::exit(1);
        }
    });
    app.run_with_args::<&str>(&[])
}

fn run_calendar_host(
    data_dir: PathBuf,
    monitor: String,
    view: calendar::model::CalendarViewMode,
    inspector: bool,
    sample: bool,
    dark: Option<bool>,
) -> glib::ExitCode {
    let app = Application::builder()
        .application_id("app.flashlauncher.flash")
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let core_cfg = flash_core::CoreConfig {
            data_dir: data_dir.clone(),
            calendar: true,
            notes: true,
            ..Default::default()
        };
        let core = match flash_core::Core::new(core_cfg) {
            Ok(c) => std::sync::Arc::new(c),
            Err(e) => {
                eprintln!("flash-linux: Core startup failed: {e}");
                std::process::exit(1);
            }
        };
        let sample_data = if sample {
            Some(calendar::sample::make_sample())
        } else {
            None
        };
        if let Err(e) = calendar::run_host(app, core, &monitor, view, inspector, dark, sample_data)
        {
            eprintln!("flash-linux: {e}");
            std::process::exit(1);
        }
    });
    app.run_with_args::<&str>(&[])
}

fn run_notes_host(
    data_dir: PathBuf,
    monitor: String,
    tab: notes::model::NotesTab,
    sample: bool,
    dark: Option<bool>,
) -> glib::ExitCode {
    let app = Application::builder()
        .application_id("app.flashlauncher.flash")
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let core_cfg = flash_core::CoreConfig {
            data_dir: data_dir.clone(),
            notes: true,
            ..Default::default()
        };
        let core = match flash_core::Core::new(core_cfg) {
            Ok(c) => std::sync::Arc::new(c),
            Err(e) => {
                eprintln!("flash-linux: Core startup failed: {e}");
                std::process::exit(1);
            }
        };
        if let Err(e) = notes::run_host(app, core, &monitor, tab, dark, sample) {
            eprintln!("flash-linux: {e}");
            std::process::exit(1);
        }
    });
    app.run_with_args::<&str>(&[])
}

fn run_daemon_notes(
    data_dir: PathBuf,
    sock: PathBuf,
    monitor: Option<String>,
    target: Option<String>,
) -> glib::ExitCode {
    let (tx, rx) = mpsc::channel();
    let guard = match ipc::bind_listener(&sock, tx) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("flash-linux: {e}");
            return glib::ExitCode::FAILURE;
        }
    };
    let app = Application::builder()
        .application_id("app.flashlauncher.flash")
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();
    let sock_guard = std::rc::Rc::new(std::cell::RefCell::new(Some(guard)));
    let guard_for_shutdown = sock_guard.clone();
    app.connect_activate(move |app| {
        let _hold = app.hold();
        match PanelApp::build(app, &data_dir, true, true, monitor.clone(), false) {
            Ok(st) => {
                let (app_c, core_c) = {
                    let b = st.borrow();
                    (b.app.clone(), std::sync::Arc::clone(&b.core))
                };
                let t = target.clone().unwrap_or_default();
                notes::open(&app_c, core_c, &t);
            }
            Err(e) => {
                eprintln!("flash-linux: {e}");
                app.quit();
                return;
            }
        }
        std::mem::forget(_hold);
    });
    app.connect_shutdown(move |_| {
        drop(guard_for_shutdown.borrow_mut().take());
    });
    thread::Builder::new()
        .name("flash-ipc-dispatch".to_owned())
        .spawn(move || {
            while let Ok((cmd, reply_tx)) = rx.recv() {
                let is_quit = cmd == IpcCommand::Quit;
                panel::dispatch_ipc_command(cmd, reply_tx);
                if is_quit {
                    break;
                }
            }
        })
        .ok();
    app.run_with_args::<&str>(&[])
}

fn run_daemon_settings(
    data_dir: PathBuf,
    sock: PathBuf,
    monitor: Option<String>,
) -> glib::ExitCode {
    let (tx, rx) = mpsc::channel();
    let guard = match ipc::bind_listener(&sock, tx) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("flash-linux: {e}");
            return glib::ExitCode::FAILURE;
        }
    };
    let app = Application::builder()
        .application_id("app.flashlauncher.flash")
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();
    let sock_guard = std::rc::Rc::new(std::cell::RefCell::new(Some(guard)));
    let guard_for_shutdown = sock_guard.clone();
    app.connect_activate(move |app| {
        let _hold = app.hold();
        match PanelApp::build(app, &data_dir, true, true, monitor.clone(), false) {
            Ok(st) => st.borrow().open_settings(),
            Err(e) => {
                eprintln!("flash-linux: {e}");
                app.quit();
                return;
            }
        }
        std::mem::forget(_hold);
    });
    app.connect_shutdown(move |_| {
        panel::APP_STATE.with(|slot| {
            if let Some(rc) = slot.borrow().clone()
                && let Ok(mut st) = rc.try_borrow_mut()
            {
                st.shutdown_workers();
            }
        });
        drop(guard_for_shutdown.borrow_mut().take());
    });
    install_exit_signals(&app);
    thread::Builder::new()
        .name("flash-ipc-dispatch".to_owned())
        .spawn(move || {
            while let Ok((cmd, reply_tx)) = rx.recv() {
                let is_quit = cmd == IpcCommand::Quit;
                panel::dispatch_ipc_command(cmd, reply_tx);
                if is_quit {
                    break;
                }
            }
        })
        .ok();
    app.run_with_args::<&str>(&[])
}

fn run_preview(
    data_dir: PathBuf,
    monitor: Option<String>,
    scene: String,
    dark: bool,
) -> glib::ExitCode {
    let app = Application::builder()
        .application_id("app.flashlauncher.flash.preview")
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();

    app.connect_activate(move |app| {
        let _hold = app.hold();
        let state = match PanelApp::build(app, &data_dir, true, dark, monitor.clone(), true) {
            Ok(st) => st,
            Err(e) => {
                eprintln!("flash-linux: {e}");
                app.quit();
                return;
            }
        };
        // First show inside activate before any external callback exists.
        if let Ok(mut st) = state.try_borrow_mut()
            && let Err(e) = st.show(None)
        {
            eprintln!("flash-linux: {e}");
            app.quit();
            return;
        }
        if let Err(e) = preview::configure_scene(&state, &scene, &data_dir) {
            eprintln!("flash-linux: {e}");
            app.quit();
            return;
        }
        std::mem::forget(_hold);
    });

    // Auto-close after 3 seconds so preview runs never linger.
    let app_clone = app.clone();
    glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
        app_clone.quit();
    });

    app.run_with_args::<&str>(&[])
}

fn run_daemon(
    data_dir: PathBuf,
    sock: PathBuf,
    monitor: Option<String>,
    background: bool,
) -> glib::ExitCode {
    let (tx, rx) = mpsc::channel();
    let guard = match ipc::bind_listener(&sock, tx) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("flash-linux: {e}");
            return glib::ExitCode::FAILURE;
        }
    };

    let app = Application::builder()
        .application_id("app.flashlauncher.flash")
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();

    let sock_guard = std::rc::Rc::new(std::cell::RefCell::new(Some(guard)));
    let guard_for_shutdown = sock_guard.clone();
    let exit_code = std::rc::Rc::new(std::cell::Cell::new(glib::ExitCode::SUCCESS));
    let exit_for_activate = exit_code.clone();

    app.connect_activate(move |app| {
        let _hold = app.hold();
        let state = match PanelApp::build(app, &data_dir, true, true, monitor.clone(), false) {
            Ok(st) => st,
            Err(e) => {
                eprintln!("flash-linux: {e}");
                exit_for_activate.set(glib::ExitCode::FAILURE);
                app.quit();
                return;
            }
        };
        // First show inside activate before any IPC/core callback runs.
        if !background
            && let Ok(mut st) = state.try_borrow_mut()
            && let Err(e) = st.show(None)
        {
            eprintln!("flash-linux: {e}");
            exit_for_activate.set(glib::ExitCode::FAILURE);
            app.quit();
            return;
        }
        // Hold guard lives for the daemon lifetime; quit() exits the loop cleanly.
        std::mem::forget(_hold);
    });

    app.connect_shutdown(move |_| {
        panel::APP_STATE.with(|slot| {
            if let Some(rc) = slot.borrow().clone()
                && let Ok(mut st) = rc.try_borrow_mut()
            {
                st.shutdown_workers();
            }
        });
        drop(guard_for_shutdown.borrow_mut().take());
    });
    install_exit_signals(&app);

    if let Err(err) = thread::Builder::new()
        .name("flash-ipc-dispatch".to_owned())
        .spawn(move || {
            while let Ok((cmd, reply_tx)) = rx.recv() {
                let is_quit = cmd == IpcCommand::Quit;
                panel::dispatch_ipc_command(cmd, reply_tx);
                if is_quit {
                    break;
                }
            }
        })
    {
        eprintln!("flash-linux: failed to start IPC dispatch thread: {err}");
        return glib::ExitCode::FAILURE;
    }

    let code = app.run_with_args::<&str>(&[]);
    if exit_code.get() != glib::ExitCode::SUCCESS {
        exit_code.get()
    } else {
        code
    }
}

fn install_exit_signals(app: &Application) {
    for sig in [2, 15] {
        let app_c = app.clone();
        glib_unix::unix_signal_add_local(sig, move || {
            panel::with_app_state(|st| {
                st.shutdown_workers();
            });
            app_c.quit();
            glib::ControlFlow::Break
        });
    }
}
