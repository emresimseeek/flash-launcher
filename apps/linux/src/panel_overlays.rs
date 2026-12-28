//! PanelApp helpers for clip/save overlays, File Info / Quick Look, multi-format clip copy,
//! and the single Settings routing hook (`open_settings_at`).

use flash_core::plugins::clipboard::ClipKind;
use flash_core::plugins::quicklinks::QuicklinkInput;
use flash_core::plugins::snippets::SnippetInput;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;

use crate::actions;
use crate::clipboard_watch::OWN_MIME_TYPE;
use crate::panel::PanelApp;

impl PanelApp {
    pub(crate) fn copy_clip_by_id(&mut self, id: &str, plain: bool) -> bool {
        self.copy_clip_by_id_mode(id, if plain { "plain" } else { "default" })
    }

    pub(crate) fn copy_clip_by_id_mode(&mut self, id: &str, mode: &str) -> bool {
        let Ok(clip) = self.core.clip_get(id) else {
            self.set_status("Clipboard item is no longer available.");
            return false;
        };
        let Some(display) = gdk::Display::default() else {
            self.set_status("Clipboard is unavailable.");
            return false;
        };
        match clip.kind {
            ClipKind::Text => match mode {
                "html" => {
                    let Some(ref html_path) = clip.html_path else {
                        self.set_status("HTML data is unavailable for this clip.");
                        return false;
                    };
                    let Ok(html_bytes) = std::fs::read(html_path) else {
                        self.set_status("Could not read HTML clip data.");
                        return false;
                    };
                    self.clip_watcher.mark_own_write(Some(&clip.text));
                    let union = gdk::ContentProvider::new_union(&[
                        gdk::ContentProvider::for_value(&clip.text.to_value()),
                        gdk::ContentProvider::for_bytes(
                            "text/html",
                            &glib::Bytes::from_owned(html_bytes),
                        ),
                        gdk::ContentProvider::for_bytes(
                            OWN_MIME_TYPE,
                            &glib::Bytes::from_static(b"1"),
                        ),
                    ]);
                    let _ = display.clipboard().set_content(Some(&union));
                    self.set_status("Copied HTML to clipboard.");
                    true
                }
                "html_source" => {
                    let Some(ref html_path) = clip.html_path else {
                        self.set_status("HTML source is unavailable for this clip.");
                        return false;
                    };
                    let Ok(html_text) = std::fs::read_to_string(html_path) else {
                        self.set_status("Could not read HTML source.");
                        return false;
                    };
                    self.copy_text_own(&html_text);
                    self.set_status("Copied HTML source.");
                    true
                }
                "rtf" => {
                    let Some(ref rtf_path) = clip.rtf_path else {
                        self.set_status("RTF data is unavailable for this clip.");
                        return false;
                    };
                    let Ok(rtf_bytes) = std::fs::read(rtf_path) else {
                        self.set_status("Could not read RTF clip data.");
                        return false;
                    };
                    self.clip_watcher.mark_own_write(Some(&clip.text));
                    let union = gdk::ContentProvider::new_union(&[
                        gdk::ContentProvider::for_value(&clip.text.to_value()),
                        gdk::ContentProvider::for_bytes(
                            "text/rtf",
                            &glib::Bytes::from_owned(rtf_bytes),
                        ),
                        gdk::ContentProvider::for_bytes(
                            OWN_MIME_TYPE,
                            &glib::Bytes::from_static(b"1"),
                        ),
                    ]);
                    let _ = display.clipboard().set_content(Some(&union));
                    self.set_status("Copied rich text.");
                    true
                }
                "plain" => {
                    self.copy_text_own(&clip.text);
                    self.set_status("Copied plain text.");
                    true
                }
                _ => {
                    self.clip_watcher.mark_own_write(Some(&clip.text));
                    let mut providers = vec![
                        gdk::ContentProvider::for_value(&clip.text.to_value()),
                        gdk::ContentProvider::for_bytes(
                            OWN_MIME_TYPE,
                            &glib::Bytes::from_static(b"1"),
                        ),
                    ];
                    if let Some(ref html_path) = clip.html_path
                        && let Ok(html_bytes) = std::fs::read(html_path)
                    {
                        providers.push(gdk::ContentProvider::for_bytes(
                            "text/html",
                            &glib::Bytes::from_owned(html_bytes),
                        ));
                    }
                    let union = gdk::ContentProvider::new_union(&providers);
                    let _ = display.clipboard().set_content(Some(&union));
                    self.set_status("Copied to clipboard.");
                    true
                }
            },
            ClipKind::Image => {
                let Some(ref path) = clip.image_path else {
                    self.set_status("Image file is no longer available.");
                    return false;
                };
                let Ok(bytes) = std::fs::read(path) else {
                    self.set_status("Could not read image file.");
                    return false;
                };
                self.clip_watcher.mark_own_write(None);
                let union = gdk::ContentProvider::new_union(&[
                    gdk::ContentProvider::for_bytes("image/png", &glib::Bytes::from_owned(bytes)),
                    gdk::ContentProvider::for_bytes(OWN_MIME_TYPE, &glib::Bytes::from_static(b"1")),
                ]);
                let _ = display.clipboard().set_content(Some(&union));
                self.set_status("Image copied to clipboard.");
                true
            }
            ClipKind::Files => {
                if mode == "paths" {
                    self.copy_text_own(&clip.text);
                    self.set_status("Copied file paths.");
                    return true;
                }
                let uri_list: String = clip
                    .text
                    .lines()
                    .filter(|l| !l.is_empty())
                    .map(|p| format!("file://{p}\r\n"))
                    .collect();
                self.clip_watcher.mark_own_write(None);
                let union = gdk::ContentProvider::new_union(&[
                    gdk::ContentProvider::for_bytes(
                        "text/uri-list",
                        &glib::Bytes::from_owned(uri_list.into_bytes()),
                    ),
                    gdk::ContentProvider::for_bytes(OWN_MIME_TYPE, &glib::Bytes::from_static(b"1")),
                ]);
                let _ = display.clipboard().set_content(Some(&union));
                self.set_status("Files copied to clipboard.");
                true
            }
        }
    }

    pub(crate) fn close_overlays(&mut self) {
        self.clip_overlays.hide_all();
        self.info_overlay.hide_all();
        if self.is_visible {
            self.entry.grab_focus();
            self.entry.set_position(-1);
        }
    }

    pub(crate) fn commit_clip_rename(&mut self) {
        let Some((id, title)) = self.clip_overlays.rename_payload() else {
            self.close_overlays();
            return;
        };
        self.close_overlays();
        match self.core.clip_set_title(&id, &title) {
            Ok(()) => {
                self.set_status(if title.trim().is_empty() {
                    "Clip title cleared."
                } else {
                    "Clip renamed."
                });
                self.submit_search();
            }
            Err(e) => self.set_status(&format!("Could not rename clip: {e}")),
        }
    }

    pub(crate) fn editor_paste(&mut self) {
        let text = self.clip_overlays.edited_text();
        self.close_overlays();
        self.copy_text_own(&text);
        self.paste_into_previous_window();
    }

    pub(crate) fn editor_copy(&mut self) {
        let text = self.clip_overlays.edited_text();
        self.close_overlays();
        self.copy_text_own(&text);
        self.set_status("Copied edited text.");
    }

    pub(crate) fn commit_save_record(&mut self) {
        let Some((draft, name, second)) = self.clip_overlays.save_payload() else {
            self.close_overlays();
            return;
        };
        let name_trimmed = name.trim();
        let second_trimmed = second.trim();
        if name_trimmed.is_empty() {
            self.set_status("Name is required.");
            return;
        }
        let res = if draft.is_quicklink {
            let link = if second_trimmed.is_empty() {
                draft.target_or_text.as_str()
            } else {
                second_trimmed
            };
            self.core.quicklink_put(&QuicklinkInput {
                id: 0,
                name: name_trimmed,
                link,
                open_with: "",
                tags: "",
                opens_in: 0,
                prefer_existing_tab: false,
            })
        } else {
            self.core.snippet_put(&SnippetInput {
                id: 0,
                name: name_trimmed,
                keyword: second_trimmed,
                text: &draft.target_or_text,
                tags: "",
            })
        };
        match res {
            Ok(_) => {
                self.close_overlays();
                self.set_status(if draft.is_quicklink {
                    "Quicklink saved."
                } else {
                    "Snippet saved."
                });
            }
            Err(e) => self.set_status(&format!("Could not save: {e}")),
        }
    }

    pub(crate) fn open_quicklook_target(&mut self) {
        let Some(path) = self.info_overlay.current_ql_path() else {
            return;
        };
        self.close_overlays();
        if actions::spawn_xdg_open_url(&path) {
            self.hide();
        } else {
            self.set_status("Could not open file.");
        }
    }

    /// Opens Settings on `page` with `item`'s editor/recorder focused on the next idle turn,
    /// because presenting a window calls back into launcher handlers while state is borrowed.
    pub(crate) fn open_settings_at(&mut self, page: &str, item: Option<&str>) {
        use crate::settings::{SettingsFocus, SettingsPage, SettingsTarget};
        self.close_actions();
        let (target_page, focus) = match page {
            "aliases" => (SettingsPage::Shortcuts, SettingsFocus::Alias),
            "hotkeys" => (SettingsPage::Shortcuts, SettingsFocus::Hotkey),
            "quicklinks" => (SettingsPage::Quicklinks, SettingsFocus::EditQuicklink),
            other => (
                SettingsPage::from_slug(other).unwrap_or(SettingsPage::General),
                SettingsFocus::None,
            ),
        };
        let target = SettingsTarget {
            page: target_page,
            item: item.filter(|s| !s.is_empty()).map(str::to_owned),
            focus,
        };
        let (app, core) = (self.app.clone(), std::sync::Arc::clone(&self.core));
        glib::idle_add_local_once(move || {
            crate::settings::open_with_panel_at(&app, &core, target);
        });
    }
}
