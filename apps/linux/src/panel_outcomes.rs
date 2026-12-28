//! Carries out what an activated row or a hotkey asks for: paste, copy, open, place windows.

use std::sync::Arc;

use gtk4::prelude::*;

use crate::actions::{self, ActionOutcome};
use crate::argument_strip::PendingArgAction;
use crate::panel::{ActiveScope, PanelApp, show_status_from_worker, with_app_state};

impl PanelApp {
    pub(crate) fn apply_action_outcome(&mut self, outcome: ActionOutcome, from_hotkey: bool) {
        let Some(outcome) = self.handle_system_outcome(outcome) else {
            return;
        };
        let Some(outcome) = self.handle_tool_outcome(outcome) else {
            return;
        };
        let Some(outcome) = self.handle_dictation_outcome(outcome, from_hotkey) else {
            return;
        };
        let Some(outcome) = self.handle_capture_outcome(outcome) else {
            return;
        };
        let Some(outcome) = self.handle_plugin_outcome(outcome) else {
            return;
        };
        let Some(outcome) = self.handle_integration_outcome(outcome) else {
            return;
        };
        match outcome {
            ActionOutcome::Hide => self.hide(),
            ActionOutcome::Pending => {}
            ActionOutcome::Status(msg) => self.set_status(&msg),
            ActionOutcome::CopyText(text) => {
                self.copy_text_own(&text);
                if matches!(self.scope, ActiveScope::Plugin | ActiveScope::PluginPage) {
                    self.set_status("Copied to clipboard");
                } else {
                    self.hide();
                }
            }
            ActionOutcome::PasteText(text) => {
                self.copy_text_own(&text);
                self.paste_into_previous_window();
            }
            ActionOutcome::CopyClip { id, plain } => {
                if self.copy_clip_by_id(&id, plain) {
                    self.hide();
                }
            }
            ActionOutcome::PasteClip { id, plain } => {
                if self.copy_clip_by_id(&id, plain) {
                    self.paste_into_previous_window();
                }
            }
            ActionOutcome::PasteClipAs { id, format } => {
                if self.copy_clip_by_id_mode(&id, &format) {
                    self.paste_into_previous_window();
                }
            }
            ActionOutcome::PasteClipUnrecorded { id } => {
                if self.copy_clip_by_id(&id, false) {
                    self.paste_into_previous_window();
                }
            }
            ActionOutcome::Snippet { template, paste } => {
                self.run_snippet_template(&template, paste, None);
            }
            ActionOutcome::OpenQuicklink { id, first_arg } => {
                self.run_quicklink(id, &first_arg, None);
            }
            ActionOutcome::OpenWith { launch, target } => {
                self.open_target_with_launch(&launch, &target);
            }
            ActionOutcome::EnterScope { scope_name, query } => {
                if from_hotkey && !self.is_visible {
                    let _ = self.show(None);
                }
                if let Some(scope) = ActiveScope::from_name(&scope_name) {
                    if scope == ActiveScope::OpenWindows {
                        self.window_sync.sync();
                    }
                    self.enter_scope(scope, &query);
                } else {
                    self.set_status(&format!(
                        "Scope \"{scope_name}\" is not available on Linux yet."
                    ));
                }
            }
            ActionOutcome::FocusWindow(token) => {
                self.hide();
                crate::panel::spawn_worker("flash-win-focus", move || {
                    if let Err(err) = crate::hypr_windows::focus_window(&token) {
                        show_status_from_worker(err);
                    }
                });
            }
            ActionOutcome::WindowCommand(cmd_id) => {
                let target = if from_hotkey {
                    None
                } else {
                    self.last_focused_window.as_ref().map(|w| w.address.clone())
                };
                if !from_hotkey {
                    self.hide();
                }
                let core = Arc::clone(&self.core);
                crate::panel::spawn_worker("flash-win-place", move || {
                    match crate::window_ops::place_window(&core, &cmd_id, target.as_deref()) {
                        Ok(Some(msg)) => show_status_from_worker(msg),
                        Ok(None) => {}
                        Err(err) => show_status_from_worker(err),
                    }
                });
            }
            ActionOutcome::WindowLayout(layout_id) => {
                if !from_hotkey {
                    self.hide();
                }
                let core = Arc::clone(&self.core);
                crate::panel::spawn_worker("flash-win-layout", move || {
                    match crate::window_ops::apply_layout(&core, layout_id) {
                        Ok(Some(msg)) => show_status_from_worker(msg),
                        Ok(None) => {}
                        Err(err) => show_status_from_worker(err),
                    }
                });
            }
            ActionOutcome::ConfirmQuitAll => {
                let win = self.window.clone();
                let dialog = gtk4::AlertDialog::builder()
                    .message("Quit all open applications?")
                    .detail("Every open window will be asked to close politely. Unsaved changes may be lost.")
                    .buttons(["Cancel", "Quit All"])
                    .cancel_button(0)
                    .default_button(0)
                    .modal(true)
                    .build();
                dialog.choose(Some(&win), gtk4::gio::Cancellable::NONE, |res| {
                    if matches!(res, Ok(1)) {
                        with_app_state(|st| st.hide());
                        crate::panel::spawn_worker("flash-quit-all", || {
                            let msg = match crate::system_cmds::quit_all_apps_polite() {
                                Ok(m) | Err(m) => m,
                            };
                            show_status_from_worker(msg);
                        });
                    }
                });
            }
            ActionOutcome::SetQuery(text) => {
                if from_hotkey && !self.is_visible {
                    let _ = self.show(None);
                }
                self.set_query_text(&text);
                self.submit_search();
            }
            ActionOutcome::OpenSettings => {
                self.hide();
                self.open_settings();
            }
            ActionOutcome::QuitApp => {
                self.shutdown_workers();
                self.app.quit();
            }
            ActionOutcome::ReloadApps => {
                self.reload_apps();
                self.set_status("Applications reloaded.");
            }
            other => {
                // These answers appear inside the launcher, so a hotkey has to open it first.
                if from_hotkey
                    && !self.is_visible
                    && matches!(
                        other,
                        ActionOutcome::ShowQrCode(_)
                            | ActionOutcome::RunWithOutput { .. }
                            | ActionOutcome::OpenWhatsNew
                    )
                {
                    let _ = self.show(None);
                }
                self.handle_feature_outcome(other);
            }
        }
    }

    pub(crate) fn run_snippet_template(
        &mut self,
        template: &str,
        paste: bool,
        arg_values: Option<Vec<String>>,
    ) {
        use flash_core::plugins::snippets::SnippetRenderRequest;
        if arg_values.is_none()
            && let Some(block) = self.block.as_ref()
            && let Some(row_idx) = self.selected_row
            && let Ok(key) = self
                .core
                .row_item_key(block.query_no, block.block_no, row_idx as u32)
            && let Ok(specs) = self.core.item_arguments(&key)
            && !specs.is_empty()
        {
            self.arg_strip.open(
                specs,
                PendingArgAction::Snippet {
                    template: template.to_owned(),
                    paste,
                },
                "",
            );
            return;
        }
        let refs: Vec<&str> = arg_values
            .as_deref()
            .map(|v| v.iter().map(String::as_str).collect())
            .unwrap_or_default();
        let req = SnippetRenderRequest {
            argument_values: arg_values.is_some().then_some(refs.as_slice()),
            utc_offset_s: crate::locale_feed::utc_offset_secs(),
            ..Default::default()
        };
        match self.core.snippet_render(template, &req) {
            Ok(rendered) => {
                self.copy_text_own(&rendered.text);
                if paste {
                    self.paste_into_previous_window();
                } else {
                    self.hide();
                }
            }
            Err(e) => self.set_status(&format!("Could not render snippet: {e}")),
        }
    }

    pub(crate) fn run_quicklink(
        &mut self,
        id: i64,
        first_arg: &str,
        arg_values: Option<Vec<String>>,
    ) {
        use flash_core::plugins::snippets::SnippetRenderRequest;
        if arg_values.is_none() {
            let key = format!("quicklinks:{id}");
            if let Ok(specs) = self.core.item_arguments(&key)
                && !specs.is_empty()
            {
                let needs_prompt = specs.len() > 1 || first_arg.is_empty();
                if needs_prompt {
                    let pass_selected = self
                        .core
                        .setting_get("quicklinks.pass_selected_text")
                        .ok()
                        .is_none_or(|raw| raw.trim() != "false");
                    let prefill = if !first_arg.is_empty() {
                        first_arg
                    } else if pass_selected
                        && specs
                            .first()
                            .is_some_and(|s| s.options.is_empty() && s.default_value.is_empty())
                    {
                        self.last_selection_text.as_deref().unwrap_or("")
                    } else {
                        ""
                    };
                    self.arg_strip.open(
                        specs,
                        PendingArgAction::Quicklink {
                            id,
                            first_arg: first_arg.to_owned(),
                        },
                        prefill,
                    );
                    return;
                }
            }
        }
        let owned_vals: Vec<String> = match arg_values {
            Some(v) => v,
            None if !first_arg.is_empty() => vec![first_arg.to_owned()],
            None => Vec::new(),
        };
        let refs: Vec<&str> = owned_vals.iter().map(String::as_str).collect();
        let req = SnippetRenderRequest {
            argument_values: (!refs.is_empty()).then_some(refs.as_slice()),
            utc_offset_s: crate::locale_feed::utc_offset_secs(),
            ..Default::default()
        };
        match self.core.quicklink_render(id, &req) {
            Ok(rendered) => {
                if !rendered.launch.is_empty() {
                    self.open_target_with_launch(&rendered.launch, &rendered.link);
                } else if actions::spawn_xdg_open_url(&rendered.link) {
                    self.hide();
                } else {
                    self.set_status("Could not open quicklink.");
                }
            }
            Err(e) => self.set_status(&format!("Could not open quicklink: {e}")),
        }
    }

    pub(crate) fn submit_arg_strip(&mut self) {
        if !self.arg_strip.is_valid() {
            self.set_status("Fill in required arguments first.");
            return;
        }
        let vals = self.arg_strip.values();
        let Some(pending) = self.arg_strip.pending.clone() else {
            self.arg_strip.close();
            return;
        };
        self.arg_strip.close();
        match pending {
            PendingArgAction::Quicklink { id, first_arg } => {
                self.run_quicklink(id, &first_arg, Some(vals));
            }
            PendingArgAction::Snippet { template, paste } => {
                self.run_snippet_template(&template, paste, Some(vals));
            }
        }
    }

    fn open_target_with_launch(&mut self, launch: &str, target: &str) {
        let path = std::path::Path::new(launch);
        let ok = if path.extension().is_some_and(|e| e == "desktop") {
            let id = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            std::process::Command::new("gtk-launch")
                .arg(id)
                .arg(target)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map(|mut child| {
                    std::thread::spawn(move || child.wait());
                })
                .is_ok()
        } else {
            std::process::Command::new(launch)
                .arg(target)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map(|mut child| {
                    std::thread::spawn(move || child.wait());
                })
                .is_ok()
        };
        if ok || actions::spawn_xdg_open_url(target) {
            self.hide();
        } else {
            self.set_status("Could not open target.");
        }
    }
}
