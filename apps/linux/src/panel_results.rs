//! Search submission, core event handling, list rebuilding, and footer synchronization.

use std::collections::HashSet;

use flash_core::abi::Pick;
use flash_core::row_actions::ROW_ACTION_FLAG_TERTIARY;
use flash_core::{Event, HomeRequest, SearchRequest};
use gtk4::gdk;
use gtk4::prelude::*;
use gtk4::{Align, Label};

use crate::block::{ResultBlock, kind};
use crate::layout::{DisplayLine, ListLayout};
use crate::panel::{ActiveScope, ENTER_GLYPH, PRIMARY_MOD_LABEL, PanelApp};
use crate::settings;
use crate::tokens;

impl PanelApp {
    pub(crate) fn refresh_home(&mut self) {
        let req = HomeRequest {
            suggestion_limit: 0,
            whats_new: false,
            fill_rows: tokens::launcher::MAX_VISIBLE_ROWS as u32,
            include_recent: true,
        };
        match self.core.home(&req) {
            Ok((bytes, sections)) => {
                if let Some(block) = ResultBlock::decode(&bytes) {
                    self.is_home = true;
                    self.pending_query_no = block.query_no;
                    self.layout = ListLayout::from_home(block.rows.len(), sections);
                    self.block = Some(block);
                    self.selected_row = if self.layout.row_count() > 0 {
                        Some(0)
                    } else {
                        None
                    };
                    self.hovered_row = None;
                    self.rebuild_list();
                    self.update_footer();
                }
            }
            Err(e) => {
                self.block = None;
                self.layout = ListLayout::empty();
                self.selected_row = None;
                self.show_center_message(&format!("Could not load home list: {e}"));
                self.update_footer();
            }
        }
    }

    pub(crate) fn has_current_block(&self) -> bool {
        self.block
            .as_ref()
            .is_some_and(|b| b.query_no == self.pending_query_no)
    }

    pub(crate) fn activate_selected_or_defer(&mut self, pick: Pick) {
        if self.has_current_block() {
            self.activate_selected(pick);
        } else {
            self.pending_action = Some((0, pick));
        }
    }

    pub(crate) fn activate_or_defer(&mut self, row_idx: usize, pick: Pick) {
        if self.has_current_block() {
            if self.block.as_ref().is_some_and(|b| row_idx < b.rows.len()) {
                self.activate_row(row_idx, pick);
            }
        } else {
            self.pending_action = Some((row_idx, pick));
        }
    }

    pub(crate) fn on_text_changed(&mut self, text: String) {
        self.set_status("");
        self.pending_action = None;
        self.query = text;
        if self.scope == ActiveScope::Root && self.query.is_empty() {
            if self.is_expanded || self.grown || self.screenshot_mode {
                self.sync_home_widgets();
                self.refresh_home();
            }
        } else {
            self.grow_if_needed();
            self.widget_strip.set_visible(false, false);
            self.submit_search();
        }
    }

    pub(crate) fn submit_search(&mut self) {
        self.is_home = false;
        let (clip_kinds, tag) = if self.scope == ActiveScope::Clipboard {
            (
                self.clip_preview.selected_clip_kinds(),
                self.clip_preview.selected_tag().unwrap_or(""),
            )
        } else if self.scope == ActiveScope::Emoji {
            (0, self.views.emoji_category.as_str())
        } else {
            (0, "")
        };
        let req = SearchRequest {
            text: &self.query,
            scope: self.scope.core_scope(),
            limit: 0,
            offset: 0,
            plugin: self.active_plugin_scope_name(),
            clip_kinds,
            tag,
        };
        match self.core.search(&req) {
            Ok(qno) => {
                self.pending_query_no = qno;
            }
            Err(e) => {
                self.set_status(&format!("Search failed: {e}"));
            }
        }
    }

    pub(crate) fn handle_core_event(&mut self, event: Event) {
        if self.on_integration_event(&event) {
            return;
        }
        match event {
            Event::Results(bytes) => {
                if crate::settings::pages::store::try_deliver_store_results(&bytes) {
                    return;
                }
                let Some(block) = ResultBlock::decode(&bytes) else {
                    return;
                };
                if block.query_no != self.pending_query_no {
                    return;
                }
                self.is_home = false;
                let row_count = block.rows.len();
                let layout = match self.scope {
                    ActiveScope::Root => {
                        let sections = self
                            .core
                            .block_sections(block.query_no, block.block_no)
                            .unwrap_or_default();
                        ListLayout::from_search(row_count, sections, &self.query)
                    }
                    ActiveScope::Clipboard => {
                        let pinned = self
                            .core
                            .block_sections(block.query_no, block.block_no)
                            .map(|s| s.pinned)
                            .unwrap_or(0);
                        ListLayout::from_clipboard(row_count, pinned)
                    }
                    _ => ListLayout::from_scope(row_count, self.scope.header_name()),
                };
                self.layout = layout;
                self.selected_row = if row_count > 0 { Some(0) } else { None };
                self.hovered_row = None;
                let handled = self.views.on_results(self.scope, &block);
                self.block = Some(block);
                if handled {
                    self.scroll.set_visible(false);
                    self.message_label.set_visible(false);
                    self.calc_hero.hide();
                } else {
                    self.rebuild_list();
                }
                self.update_footer();
                if self.scope == ActiveScope::Clipboard {
                    self.refresh_clipboard_preview();
                } else if self.scope == ActiveScope::Files {
                    self.refresh_file_preview();
                }
                self.refresh_calc_hero();
                if let Some((idx, pick)) = self.pending_action.take()
                    && self.block.as_ref().is_some_and(|b| idx < b.rows.len())
                {
                    self.activate_row(idx, pick);
                }
            }
            Event::ResultsStale => {
                if self.is_visible {
                    if self.scope == ActiveScope::Root && self.query.is_empty() {
                        if self.is_expanded || self.grown || self.screenshot_mode {
                            self.refresh_home();
                        }
                    } else {
                        self.submit_search();
                    }
                } else if self.is_keeping_root_search {
                    self.stale_while_hidden = true;
                }
            }
            Event::IndexProgress(status) => {
                self.files_hub.on_index_progress(status);
            }
            Event::ImageTextWanted(req) => {
                crate::capture::ocr::handle_image_text_wanted(self.core.clone(), req);
            }
            Event::NotesChanged => {
                crate::notes::on_notes_changed();
                if self.is_visible
                    && matches!(
                        self.scope,
                        ActiveScope::FlashNotes | ActiveScope::FlashTasks
                    )
                {
                    self.submit_search();
                }
            }
            Event::CalendarChanged { .. } => {
                crate::calendar::on_calendar_changed(&self.core);
                if self.is_visible && self.scope == ActiveScope::Calendar {
                    self.submit_search();
                }
            }
            Event::SettingsChanged(section) => {
                settings::on_settings_changed(section, &self.core, &self.panel, &self.icons);
                match section {
                    "files" => self.files_hub.on_settings_changed(),
                    "ui" => {
                        crate::tray::sync_visibility();
                        self.is_expanded = self.read_is_expanded();
                        if self.is_visible {
                            let compact = self.compact_holds();
                            self.list_overlay.set_visible(!compact);
                            if !compact && self.scope == ActiveScope::Root && self.query.is_empty()
                            {
                                self.refresh_home();
                            }
                            self.sync_home_widgets();
                            if let Err(e) = self.apply_monitor_placement() {
                                self.set_status(&format!("Window placement failed: {e}"));
                            }
                        }
                    }
                    "launcher" => {
                        self.vim_navigation_keys = self.read_vim_navigation_keys();
                        if !self.is_visible
                            && self.is_keeping_root_search
                            && self.pop_to_root_seconds() == 0
                        {
                            self.cancel_pop_to_root();
                            self.reset_to_root();
                        }
                    }
                    "quicklinks" => {
                        let provider = self.read_favicon_provider();
                        self.favicons.set_provider(provider);
                        self.refresh_visible_quicklink_icons();
                    }
                    "auto_quit" => {
                        self.auto_quit.reload_settings(&self.core);
                    }
                    "clipboard" | "clipboard_history" => {
                        let raw_tags = self
                            .core
                            .setting_get("clipboard_history.app_tags")
                            .unwrap_or_default();
                        self.clip_preview
                            .set_tags(crate::clipboard_preview::tags_from_app_tags(&raw_tags));
                        if self.is_visible && self.scope == ActiveScope::Clipboard {
                            self.submit_search();
                        }
                    }
                    "commands" => {
                        self.hotkeys.sync();
                        crate::tray::bump_menu();
                        if self.is_visible {
                            if self.scope == ActiveScope::Root && self.query.is_empty() {
                                self.refresh_home();
                            } else {
                                self.submit_search();
                            }
                        }
                    }
                    "snippets" => {
                        crate::tray::bump_menu();
                    }
                    "widgets" | "widgets_layout" => {
                        self.sync_home_widgets();
                    }
                    "dictation" | "dictation_locale" | "dictation_smart" => {
                        self.on_dictation_settings_changed(section);
                    }
                    _ => {}
                }
            }
            Event::DictationChanged => {
                crate::settings::notify_external_change("dictation");
            }
            Event::StudioChanged => {
                crate::settings::sync_studio_theme_from_core(&self.core);
                self.sync_home_widgets();
                crate::settings::notify_external_change("studio");
            }
            Event::Error(e) => {
                self.set_status(&e.to_string());
            }
            other => {
                let _ = self.handle_plugin_event(&other);
            }
        }
    }

    pub(crate) fn show_center_message(&mut self, msg: &str) {
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }
        self.row_widgets.clear();
        self.scroll.set_visible(false);
        self.calc_hero.hide();
        self.file_preview.set_visible(false);
        self.file_preview.clear();
        self.clip_preview.set_preview_visible(false);
        self.clip_preview
            .show(&crate::clipboard_preview::PreviewData::empty());
        if self.scope == ActiveScope::NowPlaying {
            self.message_label.set_visible(false);
            return;
        }
        self.message_label.set_label(msg);
        self.message_label.set_visible(true);
    }

    pub(crate) fn rebuild_list(&mut self) {
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }
        self.row_widgets.clear();

        if self.scope == ActiveScope::NowPlaying {
            self.scroll.set_visible(false);
            self.message_label.set_visible(false);
            self.file_preview.set_visible(false);
            self.clip_preview.set_preview_visible(false);
            return;
        }

        let Some(block) = self.block.as_ref() else {
            self.show_center_message("No results");
            return;
        };
        if self.layout.lines.is_empty() {
            let empty = match self.scope {
                ActiveScope::Clipboard
                    if !self.query.is_empty() || self.clip_preview.is_filtered() =>
                {
                    "No results"
                }
                ActiveScope::Clipboard => "No clipboard history yet",
                ActiveScope::Files => {
                    if self.query.is_empty() {
                        "Type to search files and folders"
                    } else {
                        "No matching files found"
                    }
                }
                ActiveScope::Calculator => "No calculations yet. Copy a result to keep it here.",
                ActiveScope::Snippets => "No snippets yet",
                ActiveScope::Quicklinks => "No quicklinks yet",
                ActiveScope::FlashNotes => "No notes yet",
                ActiveScope::FlashTasks => "No tasks yet",
                ActiveScope::Calendar => "No upcoming events",
                ActiveScope::OpenWindows => "No open windows",
                ActiveScope::Monitor => "Measuring system stats\u{2026}",
                ActiveScope::Processes => "No matching processes",
                ActiveScope::NowPlaying => "Nothing playing",
                ActiveScope::AudioOutput => "No output devices found",
                ActiveScope::AudioInput => "No input devices found",
                ActiveScope::Bluetooth => "No paired Bluetooth devices",
                ActiveScope::Wifi => "No Wi-Fi networks available",
                ActiveScope::BrowserHistory => "No browser history found",
                ActiveScope::Bookmarks => "No bookmarks found",
                ActiveScope::BrowserTabs => {
                    "Install the browser host in Settings \u{2192} Integrations"
                }
                ActiveScope::FrontTab => "No active browser tab reported",
                ActiveScope::WebHistory => "No web history yet",
                ActiveScope::OnePassword => "Enable 1Password in Settings \u{2192} Integrations",
                ActiveScope::Bitwarden => "Enable Bitwarden in Settings \u{2192} Integrations",
                ActiveScope::Packages => "Enable Packages in Settings \u{2192} Integrations",
                ActiveScope::Text => "No text selected",
                ActiveScope::Emoji => "No emojis found",
                ActiveScope::SshHosts => "No hosts found in ~/.ssh/config",
                ActiveScope::Docker => "No Docker containers found",
                ActiveScope::DevTester => "Type a cron expression or /pattern/flags sample text",
                ActiveScope::FileBuffer => "File Buffer is empty",
                ActiveScope::BatchRename => "Add files to File Buffer, then type a rename rule",
                ActiveScope::PasteStack => "Paste stack is empty",
                ActiveScope::Otp => "No 2FA accounts yet",
                ActiveScope::ImageTools => "No image selected",
                ActiveScope::DiskCacheHunter => "No dev cache folders found",
                ActiveScope::FileHash => "Type a file path to compute SHA-256 and BLAKE3",
                ActiveScope::FolderRules => "No folder rules configured yet",
                ActiveScope::LanDrop => "Type a file path to start a LAN Drop share",
                ActiveScope::HostsProfiles => "No hosts entries or profiles found",
                ActiveScope::EnvManager => "No matching environment variables or PATH entries",
                ActiveScope::DuplicateFinder => "No duplicate files found",
                ActiveScope::DesktopTidy => "Desktop is already tidy",
                ActiveScope::StartupServices => "No startup items found",
                ActiveScope::ArchiveInspector => "Type a .zip or .tar path to inspect its contents",
                ActiveScope::AppLeftovers => "No application data folders found",
                ActiveScope::CertInspector => "Paste PEM or type a .pem/.crt/.cer/.der path",
                ActiveScope::FolderTemplates => {
                    "Type '<template> <project-name>' to preview a scaffold"
                }
                ActiveScope::PasswordAudit => {
                    "Type a password to audit offline in RAM (never saved)"
                }
                ActiveScope::DirCompare => {
                    "Type 'left_folder | right_folder' to compare with BLAKE3"
                }
                ActiveScope::GitignoreGen => "Type stack names (e.g. rust node) or 'check <path>'",
                ActiveScope::MarkdownTools => {
                    "Paste CSV/TSV/pipe table, or prefix with toc: or links:"
                }
                ActiveScope::SubnetCalc => "Type IPv4/IPv6 CIDR (e.g. 192.168.1.42/24)",
                ActiveScope::EnvDiff => "Paste .env --- .env.example or path1 | path2",
                ActiveScope::HttpInspector => "Paste a curl command or https:// URL",
                ActiveScope::Workspaces => {
                    "No workspaces yet (type new Focus | https://github.com)"
                }
                _ => "No results",
            };
            self.show_center_message(empty);
            return;
        }
        self.message_label.set_visible(false);
        self.scroll.set_visible(true);
        if self.scope == ActiveScope::Clipboard {
            self.clip_preview.set_preview_visible(true);
        } else if self.scope == ActiveScope::Files {
            self.file_preview.set_visible(true);
        }

        // Find duplicate app titles so we only show folder subtitles when disambiguating.
        let mut seen_titles = HashSet::new();
        let mut shared_titles = HashSet::new();
        for row in &block.rows {
            if row.kind == kind::APP && !seen_titles.insert(row.title.as_str()) {
                shared_titles.insert(row.title.as_str());
            }
        }

        let display = gdk::Display::default();
        let icon_px = tokens::launcher::ROW_ICON_SIZE as i32;

        for (line_idx, line) in self.layout.lines.iter().enumerate() {
            match line {
                DisplayLine::Header(title) => {
                    let lbl = Label::builder()
                        .label(title)
                        .xalign(0.0)
                        .valign(Align::End)
                        .css_classes(if line_idx == 0 {
                            vec!["flash-section-header"]
                        } else {
                            vec!["flash-section-header", "spaced"]
                        })
                        .build();
                    self.list_box.append(&lbl);
                }
                DisplayLine::Hint(text) => {
                    let lbl = Label::builder()
                        .label(text)
                        .xalign(0.0)
                        .valign(Align::Center)
                        .css_classes(["flash-hint-row"])
                        .build();
                    self.list_box.append(&lbl);
                }
                DisplayLine::Row(row_idx) => {
                    let Some(row) = block.rows.get(*row_idx) else {
                        continue;
                    };
                    let selected = self.selected_row == Some(*row_idx);
                    let (row_box, keycap_box, subtitle_lbl, kind_lbl) = self.build_row_widget(
                        *row_idx,
                        row,
                        selected,
                        display.as_ref(),
                        icon_px,
                        &shared_titles,
                    );
                    self.list_box.append(&row_box);
                    self.row_widgets
                        .push((*row_idx, row_box, keycap_box, subtitle_lbl, kind_lbl));
                }
            }
        }
    }

    pub(crate) fn update_footer(&self) {
        if self.views.qr.is_open
            || self.views.form.is_open
            || self.views.page.is_open
            || self.views.confirm.is_open
            || self.scope == ActiveScope::Output
        {
            self.footer_capsule.set_visible(false);
            return;
        }
        let Some(row_idx) = self.selected_row else {
            self.footer_capsule.set_visible(false);
            return;
        };
        let Some(block) = self.block.as_ref() else {
            self.footer_capsule.set_visible(false);
            return;
        };
        let actions = self
            .core
            .row_actions(block.query_no, block.block_no, row_idx as u32)
            .unwrap_or_default();

        let primary_text = actions
            .iter()
            .find(|a| {
                a.pick == Pick::Primary
                    && a.kind == flash_core::row_actions::RowActionKind::Activate
            })
            .map(|a| {
                if !a.footer.is_empty() {
                    a.footer.as_ref()
                } else {
                    a.title.as_ref()
                }
            })
            .unwrap_or("Open");

        let alt_text = actions
            .iter()
            .find(|a| {
                a.pick == Pick::Alternate
                    && a.flags & ROW_ACTION_FLAG_TERTIARY == 0
                    && !a.footer.is_empty()
            })
            .map(|a| format!("{} {PRIMARY_MOD_LABEL}{ENTER_GLYPH}", a.footer));

        self.enter_label.set_label(primary_text);
        self.enter_btn.set_visible(true);
        if let Some(alt) = alt_text {
            self.alt_label.set_label(&alt);
            self.alt_label.set_visible(true);
            self.footer_sep.set_visible(true);
        } else {
            self.alt_label.set_visible(false);
            self.footer_sep.set_visible(false);
        }
        self.actions_btn.set_visible(true);
        self.footer_capsule.set_visible(true);
    }
}
