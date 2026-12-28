//! Coordinates System Monitor, Processes, Media, Audio, Bluetooth, and Wi-Fi inside `PanelApp`
//! so shared files (`panel.rs`, `panel_build.rs`, `panel_results.rs`) stay small.

use gtk4::glib;

use crate::actions::ActionOutcome;
use crate::audio;
use crate::input::ActiveScope;
use crate::media::MediaAction;
use crate::panel::{PanelApp, show_status_from_worker, spawn_worker, with_app_state};
use crate::system::MonitorConsumer;
use crate::tray;

impl PanelApp {
    /// Reads the full `[widgets]` snapshot from core and syncs visibility of the Root Search
    /// Bento surface and its on-demand background feeds (`idle cost = 0` when disabled or hidden).
    pub(crate) fn sync_home_widgets(&mut self) {
        let show_home = self.is_visible
            && self.scope == ActiveScope::Root
            && self.query.is_empty()
            && !self.compact_holds();
        if !show_home {
            self.widget_strip.set_visible(false, false);
            self.monitor_ticker
                .set_active(MonitorConsumer::Widget, false);
            if self.scope != ActiveScope::NowPlaying {
                self.mpris.stop();
            }
            return;
        }
        let snap = self
            .core
            .studio_state_json()
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| v.get("widgets").cloned())
            .map(|w| crate::system::widgets_strip::WidgetsSnapshotDto::from_json(&w))
            .unwrap_or_default();
        if !snap.enabled || snap.cards.is_empty() {
            self.widget_strip.update_snapshot(snap);
            self.monitor_ticker
                .set_active(MonitorConsumer::Widget, false);
            if self.scope != ActiveScope::NowPlaying {
                self.mpris.stop();
            }
            return;
        }
        let show_sys = snap.order.iter().any(|id| id == "system_monitor");
        let show_media = snap.order.iter().any(|id| id == "now_playing");
        self.monitor_ticker
            .set_active(MonitorConsumer::Widget, show_sys);
        if show_sys && let Some(msnap) = self.monitor_ticker.last_snapshot() {
            self.widget_strip.update_system(&msnap);
        }
        if show_media {
            self.mpris.start();
        } else if self.scope != ActiveScope::NowPlaying {
            self.mpris.stop();
        }
        self.widget_strip.update_snapshot(snap);
    }

    /// Dispatches a widget card or inline pill action through `core.studio_command_json`.
    pub(crate) fn dispatch_widget_action(&mut self, action_id: &str, target: &str) {
        if action_id == "toggle_task" && !target.is_empty() {
            let cmd = serde_json::json!({ "op": "widgets_toggle_task", "task_id": target });
            if let Ok(raw) = self.core.studio_command_json(&cmd.to_string())
                && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
                && let Some(w) = val.get("widgets")
            {
                let snap = crate::system::widgets_strip::WidgetsSnapshotDto::from_json(w);
                self.widget_strip.update_snapshot(snap);
            }
            return;
        }
        let cmd = serde_json::json!({
            "op": "widgets_action",
            "action_id": action_id,
            "target": target,
        });
        let Ok(raw) = self.core.studio_command_json(&cmd.to_string()) else {
            return;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return;
        };
        let dispatch = val.get("dispatch").and_then(|v| v.as_str()).unwrap_or("");
        let tgt = val.get("target").and_then(|v| v.as_str()).unwrap_or("");
        let arg = val.get("arg").and_then(|v| v.as_str()).unwrap_or("");
        match dispatch {
            "open_url" if !tgt.is_empty() => {
                if crate::actions::spawn_xdg_open_url(tgt) {
                    self.hide();
                } else {
                    self.set_status("Could not open link.");
                }
            }
            "show_scope" if tgt == "clipboard" => self.enter_scope(ActiveScope::Clipboard, ""),
            "show_scope" if tgt.starts_with("plugin:") => {
                if let Some(pid) = tgt.strip_prefix("plugin:")
                    && !pid.is_empty()
                {
                    self.plugin_state.active_plugin_id = pid.to_owned();
                    self.enter_scope(ActiveScope::Plugin, "");
                }
            }
            "flash_command" => match tgt {
                "system_monitor" => self.enter_scope(ActiveScope::Monitor, ""),
                "calendar" | "new_calendar_event" => {
                    self.hide();
                    crate::calendar::open(&self.app, self.core.clone(), "");
                }
                "notes" => {
                    self.hide();
                    crate::notes::open(&self.app, self.core.clone(), arg);
                }
                "quick_note" => {
                    self.hide();
                    crate::notes::open(&self.app, self.core.clone(), "new");
                }
                "widget_config" => {
                    self.hide();
                    crate::settings::open_with_panel_at(
                        &self.app,
                        &self.core,
                        crate::settings::SettingsTarget {
                            page: crate::settings::SettingsPage::Widgets,
                            item: (!arg.is_empty()).then(|| arg.to_owned()),
                            focus: crate::settings::SettingsFocus::None,
                        },
                    );
                }
                other => {
                    let outcome = crate::actions::execute(
                        flash_core::Action::FlashCommand(other.to_owned()),
                        gtk4::gdk::Display::default().as_ref(),
                    );
                    self.apply_action_outcome(outcome, false);
                }
            },
            "system" => {
                let mpris = self.mpris.clone();
                let tok = (!arg.is_empty()).then(|| arg.to_owned());
                let act = match tgt {
                    "play_pause" => Some(MediaAction::PlayPause),
                    "next_track" => Some(MediaAction::Next),
                    "previous_track" => Some(MediaAction::Previous),
                    _ => None,
                };
                if let Some(ma) = act {
                    spawn_worker("flash-widget-media", move || {
                        if let Err(err) = mpris.send_action(tok.as_deref(), ma) {
                            show_status_from_worker(err);
                        }
                    });
                }
            }
            "widget_inline" if tgt == "copy_clip" && !arg.is_empty() => {
                let outcome = crate::actions::execute(
                    flash_core::Action::CopyClip(arg.to_owned()),
                    gtk4::gdk::Display::default().as_ref(),
                );
                self.apply_action_outcome(outcome, false);
            }
            "widget_inline" if tgt == "timer_preset" => {
                self.hide();
                crate::floating::open(
                    &self.app,
                    &self.data_dir,
                    crate::floating::FloatingKind::Timer,
                );
            }
            _ => {}
        }
    }

    pub(crate) fn sync_scope_services(&mut self, scope: ActiveScope) {
        // System Monitor Bento & ticker
        let is_monitor = scope == ActiveScope::Monitor;
        self.monitor_bento.set_visible(is_monitor);
        if is_monitor {
            self.monitor_bento.clear();
            self.monitor_ticker.set_active(MonitorConsumer::Scope, true);
        } else {
            self.monitor_ticker
                .set_active(MonitorConsumer::Scope, false);
        }

        // Now Playing controller & MPRIS watcher
        let is_media = scope == ActiveScope::NowPlaying;
        self.media_view.set_visible(is_media);
        if is_media {
            self.mpris.start();
            self.mpris.refresh_async();
        }

        // Scope-entry snapshots for Processes, Audio, Bluetooth, Wi-Fi (never polled when closed).
        match scope {
            ActiveScope::Processes => {
                let core = self.core.clone();
                spawn_worker("flash-proc-read", move || {
                    let recs = crate::system::read_processes_snapshot();
                    if let Err(err) = core.set_processes(recs) {
                        crate::panel::report_core_error("set_processes", &err);
                    }
                });
            }
            ActiveScope::AudioOutput | ActiveScope::AudioInput => {
                let core = self.core.clone();
                spawn_worker("flash-audio-sync", move || {
                    if let Err(msg) = audio::AudioService::sync_core(&core) {
                        show_status_from_worker(msg);
                    }
                });
            }
            ActiveScope::Bluetooth => {
                let core = self.core.clone();
                let bt = self.bt_service.clone();
                spawn_worker("flash-bt-sync", move || {
                    let snap = bt.sync_core(&core);
                    if let Some(msg) = snap.error {
                        show_status_from_worker(msg);
                    }
                });
            }
            ActiveScope::Wifi => {
                let core = self.core.clone();
                let wifi = self.wifi_service.clone();
                spawn_worker("flash-wifi-sync", move || {
                    let snap = wifi.sync_core(&core);
                    if let Some(msg) = snap.message {
                        show_status_from_worker(msg);
                    }
                });
            }
            _ => {}
        }

        self.sync_home_widgets();
    }

    pub(crate) fn stop_scope_services_on_hide(&mut self) {
        self.monitor_bento.set_visible(false);
        self.monitor_ticker
            .set_active(MonitorConsumer::Scope, false);
        self.monitor_ticker
            .set_active(MonitorConsumer::Widget, false);
        self.widget_strip.set_visible(false, false);
        self.media_view.set_visible(false);
        self.mpris.stop();
        let _ = self.core.set_processes(Vec::new());
        let _ = self.core.set_audio_devices(&[]);
        let _ = self
            .core
            .set_bluetooth_devices(flash_core::abi_monitor::RadioStatus::default(), &[]);
        let _ = self
            .core
            .set_wifi_networks(flash_core::abi_monitor::RadioStatus::default(), &[]);
    }

    pub(crate) fn set_tray_monitor_enabled(&mut self, enabled: bool) {
        self.tray_monitor_enabled = enabled;
        self.monitor_ticker
            .set_active(MonitorConsumer::Tray, enabled);
        if !enabled {
            tray::set_monitor_line(None);
        }
    }

    pub(crate) fn open_audio_mixer(&self, demo_mode: bool) {
        let app = self.app.clone();
        let mon = if demo_mode {
            self.monitor_override.clone()
        } else {
            None
        };
        glib::idle_add_local_once(move || {
            if let Err(e) = audio::AudioMixerWindow::open(&app, mon.as_deref(), demo_mode) {
                with_app_state(move |st| st.set_status(&e));
            }
        });
    }

    pub(crate) fn open_bluetooth_hud(&self, demo_mode: bool) {
        let app = self.app.clone();
        let mon = if demo_mode {
            self.monitor_override.clone()
        } else {
            None
        };
        glib::idle_add_local_once(move || {
            if let Err(e) =
                crate::devices::BluetoothHudOverlay::show(&app, mon.as_deref(), demo_mode)
            {
                with_app_state(move |st| st.set_status(&e));
            }
        });
    }

    pub(crate) fn toggle_mic_mute_with_overlay(&mut self) {
        spawn_worker(
            "flash-mic-mute",
            move || match audio::toggle_default_mic_mute() {
                Ok(muted) => {
                    glib::MainContext::default().invoke(move || {
                        with_app_state(move |st| {
                            if muted {
                                if st.mic_mute_overlay.is_none() {
                                    let app = st.app.clone();
                                    let mon = st.monitor_override.clone();
                                    st.mic_mute_overlay = audio::MicMuteOverlay::show(
                                        &app,
                                        mon.as_deref(),
                                        "MIC MUTED",
                                    )
                                    .ok();
                                }
                                st.set_status("Microphone muted.");
                            } else {
                                if let Some(ov) = st.mic_mute_overlay.take() {
                                    ov.close();
                                }
                                st.set_status("Microphone unmuted.");
                            }
                        });
                    });
                }
                Err(msg) => show_status_from_worker(msg),
            },
        );
    }

    pub(crate) fn handle_system_outcome(
        &mut self,
        outcome: ActionOutcome,
    ) -> Option<ActionOutcome> {
        match outcome {
            ActionOutcome::ConfirmEndProcess {
                identity,
                name,
                force,
            } => {
                let row_title = self
                    .selected_row
                    .and_then(|i| self.block.as_ref()?.rows.get(i))
                    .map(|r| r.title.clone())
                    .unwrap_or(name);
                let verb = if force { "Force Quit" } else { "Quit" };
                let detail = if force {
                    "This immediately terminates the process. Unsaved changes will be lost."
                } else {
                    "The process will be asked to quit cleanly (SIGTERM)."
                };
                let dialog = gtk4::AlertDialog::builder()
                    .message(format!("{verb} {row_title}?"))
                    .detail(detail)
                    .buttons(["Cancel", verb])
                    .cancel_button(0)
                    .default_button(0)
                    .modal(true)
                    .build();
                let win = self.window.clone();
                let core = self.core.clone();
                dialog.choose(Some(&win), gtk4::gio::Cancellable::NONE, move |res| {
                    if matches!(res, Ok(1)) {
                        let title_c = row_title.clone();
                        let id_c = identity.clone();
                        let core_c = core.clone();
                        spawn_worker("flash-proc-end", move || {
                            let msg = match crate::system::processes::ProcessSignals::end(
                                &id_c, &title_c, force,
                            ) {
                                crate::system::processes::EndOutcome::Ok => {
                                    format!("Ended {title_c}.")
                                }
                                crate::system::processes::EndOutcome::Gone => {
                                    format!("{title_c} has already ended.")
                                }
                                crate::system::processes::EndOutcome::Refused(m)
                                | crate::system::processes::EndOutcome::Failed(m) => m,
                            };
                            let recs = crate::system::read_processes_snapshot();
                            let _ = core_c.set_processes(recs);
                            show_status_from_worker(msg);
                        });
                    }
                });
                None
            }
            ActionOutcome::SetAudioDevice { is_output, name } => {
                let core = self.core.clone();
                spawn_worker("flash-audio-set", move || {
                    match audio::set_default_device(is_output, &name) {
                        Ok(()) => {
                            let _ = audio::AudioService::sync_core(&core);
                            show_status_from_worker(if is_output {
                                "Output device changed.".to_owned()
                            } else {
                                "Input device changed.".to_owned()
                            });
                        }
                        Err(msg) => show_status_from_worker(msg),
                    }
                });
                None
            }
            ActionOutcome::TogglePlayback(token) => {
                let mpris = self.mpris.clone();
                spawn_worker("flash-media-toggle", move || {
                    if let Err(msg) = mpris.send_action(Some(&token), MediaAction::PlayPause) {
                        show_status_from_worker(msg);
                    }
                });
                None
            }
            ActionOutcome::SetBluetoothConnection { address, connect } => {
                let bt = self.bt_service.clone();
                let core = self.core.clone();
                spawn_worker("flash-bt-conn", move || {
                    match bt.set_connection(&address, connect) {
                        Ok(()) => {
                            let _ = bt.sync_core(&core);
                            show_status_from_worker(if connect {
                                "Bluetooth device connected.".to_owned()
                            } else {
                                "Bluetooth device disconnected.".to_owned()
                            });
                        }
                        Err(msg) => show_status_from_worker(msg),
                    }
                });
                None
            }
            ActionOutcome::JoinWifiNetwork(ssid) => {
                let wifi = self.wifi_service.clone();
                let core = self.core.clone();
                spawn_worker("flash-wifi-join", move || match wifi.join_network(&ssid) {
                    Ok(()) => {
                        let _ = wifi.sync_core(&core);
                        show_status_from_worker(format!("Connected to {ssid}."));
                    }
                    Err(msg) => show_status_from_worker(msg),
                });
                None
            }
            ActionOutcome::OpenAudioMixer => {
                self.hide();
                self.open_audio_mixer(false);
                None
            }
            ActionOutcome::ToggleMicMute => {
                self.toggle_mic_mute_with_overlay();
                None
            }
            ActionOutcome::OpenBluetoothHud => {
                self.hide();
                self.open_bluetooth_hud(false);
                None
            }
            ActionOutcome::ToggleTrayMonitor => {
                let next = !self.tray_monitor_enabled;
                if let Err(e) = tray::set_monitor_enabled(&self.data_dir, next) {
                    self.set_status(&e);
                } else {
                    self.set_tray_monitor_enabled(next);
                    self.set_status(if next {
                        "Tray system monitor enabled."
                    } else {
                        "Tray system monitor disabled."
                    });
                }
                None
            }
            ActionOutcome::MediaSystem(cmd) => {
                let mpris = self.mpris.clone();
                let wifi = self.wifi_service.clone();
                spawn_worker("flash-media-sys", move || {
                    let res = match cmd.as_str() {
                        "volume_up" => {
                            audio::step_default_volume(5).map(|_| "Volume up.".to_owned())
                        }
                        "volume_down" => {
                            audio::step_default_volume(-5).map(|_| "Volume down.".to_owned())
                        }
                        "toggle_mute" => {
                            audio::toggle_default_sink_mute().map(|_| "Toggled mute.".to_owned())
                        }
                        "play_pause" => mpris
                            .send_action(None, MediaAction::PlayPause)
                            .map(|_| "Toggled playback.".to_owned()),
                        "next_track" => mpris
                            .send_action(None, MediaAction::Next)
                            .map(|_| "Next track.".to_owned()),
                        "previous_track" => mpris
                            .send_action(None, MediaAction::Previous)
                            .map(|_| "Previous track.".to_owned()),
                        "wifi_on" => wifi
                            .set_enabled(true)
                            .map(|_| "Wi-Fi turned on.".to_owned()),
                        "wifi_off" => wifi
                            .set_enabled(false)
                            .map(|_| "Wi-Fi turned off.".to_owned()),
                        "wifi_toggle" => wifi.toggle_power().map(|on| {
                            if on {
                                "Wi-Fi turned on."
                            } else {
                                "Wi-Fi turned off."
                            }
                            .to_owned()
                        }),
                        _ => Ok(String::new()),
                    };
                    match res {
                        Ok(msg) if !msg.is_empty() => show_status_from_worker(msg),
                        Ok(_) => {}
                        Err(err) => show_status_from_worker(err),
                    }
                });
                None
            }
            other => Some(other),
        }
    }
}
