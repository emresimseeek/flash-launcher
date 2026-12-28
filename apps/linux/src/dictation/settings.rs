//! Settings > Dictation page built strictly with `settings::kit`.
//!
//! Mirrors `DictationSettingsPage.swift` and `DictationSmartSettingsSection.swift` for Linux
//! local-only dictation (`pw-record` + `whisper.cpp`). Model downloads start only when clicked.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation, Widget};

use crate::panel::with_app_state;
use crate::settings::{SettingsContext, css, kit};

use super::audio::{find_recorder_program, list_input_sources};
use super::models::{ModelEvent, WhisperModelManager, load_input_device, save_input_device};
use super::settings_lists::{
    build_behaviour_section, build_history_section, build_styles_section, build_vocabulary_section,
};
use super::{CURATED_LOCALES, WhisperModelSize, whisper_language_code};

pub(super) type ErrorSink = Rc<dyn Fn(Option<String>)>;
pub(super) type NoticeSink = Rc<dyn Fn(Option<String>)>;
type ModelEventCb = Rc<dyn Fn(ModelEvent)>;

thread_local! {
    static ACTIVE_MODEL_REFRESH: RefCell<Option<ModelEventCb>> = const { RefCell::new(None) };
}

fn badge(text: &str, tone: &str) -> Label {
    Label::builder()
        .label(text)
        .valign(Align::Center)
        .css_classes(["flash-dict-pill-badge", tone])
        .build()
}

/// Builds the full Settings > Dictation page.
pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let error_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let notice_slot = GtkBox::builder().orientation(Orientation::Vertical).build();

    let set_error: ErrorSink = {
        let slot = error_slot.clone();
        Rc::new(move |msg: Option<String>| {
            while let Some(c) = slot.first_child() {
                slot.remove(&c);
            }
            if let Some(m) = msg {
                slot.append(&kit::note_error(&m));
            }
        })
    };
    let set_notice: NoticeSink = {
        let slot = notice_slot.clone();
        Rc::new(move |msg: Option<String>| {
            while let Some(c) = slot.first_child() {
                slot.remove(&c);
            }
            if let Some(m) = msg {
                slot.append(&kit::note_muted(&m));
            }
        })
    };

    let models = WhisperModelManager::new(ctx.core.data_dir());

    build_readiness_section(&stack, ctx, &models, &set_error, &set_notice);
    build_engine_section(&stack, ctx, &set_error);
    build_models_section(&stack, ctx, &models, &set_error, &set_notice);
    build_smart_section(&stack, ctx, &set_error);
    build_replacements_section(&stack, ctx, &set_error, &set_notice);
    build_audio_status_section(&stack);
    build_behaviour_section(&stack, ctx, &set_error);
    build_styles_section(&stack, ctx, &set_error);
    build_vocabulary_section(&stack, ctx, &set_error);
    build_history_section(&stack, ctx, &set_error, &set_notice);

    stack.append(&error_slot);
    stack.append(&notice_slot);
    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn build_readiness_section(
    stack: &GtkBox,
    ctx: &Rc<SettingsContext>,
    models: &WhisperModelManager,
    set_error: &ErrorSink,
    set_notice: &NoticeSink,
) {
    let (sec, card) = kit::section("Language & Readiness");

    let enabled = ctx.store.get_bool("dictation.enabled");
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(enabled, move |on| {
            err_c(ctx_c.store.set_bool("dictation.enabled", on).err());
        });
        kit::card_row(
            &card,
            "Enable Dictation",
            Some("Dictate into any focused window or into a Flash Note"),
            true,
            &sw,
        );
    }

    let current_lang = ctx.store.get_string("dictation_locale.language");
    let current_model =
        WhisperModelSize::from_setting(&ctx.store.get_string("dictation.whisper_model"));
    let lang_sub = if current_model == WhisperModelSize::Tiny {
        "Tiny model is English-only; select Base (recommended) or Small for Turkish and multilingual speech".to_owned()
    } else {
        format!(
            "Passed to local whisper.cpp ({})",
            whisper_language_code(&current_lang)
        )
    };
    let mut lang_opts = vec![("auto".to_owned(), "Auto (System Locale)".to_owned())];
    for &(tag, label) in CURATED_LOCALES {
        lang_opts.push((tag.to_owned(), label.to_owned()));
    }
    let lang_ctrl = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .build();
    lang_ctrl.append(&badge(
        if models.is_installed(current_model) {
            "Offline"
        } else {
            "Setup Needed"
        },
        if models.is_installed(current_model) {
            "success"
        } else {
            "warning"
        },
    ));
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&lang_opts, &current_lang, move |val| {
            err_c(
                ctx_c
                    .store
                    .set_string("dictation_locale.language", &val)
                    .err(),
            );
            ctx_c.rebuild_current_page();
        });
        lang_ctrl.append(&dd);
    }
    kit::card_row(
        &card,
        "Dictation Language",
        Some(&lang_sub),
        true,
        &lang_ctrl,
    );

    // Microphone source picker (Linux-specific local preference)
    let data_dir = ctx.core.data_dir().to_path_buf();
    let saved_mic = load_input_device(&data_dir).unwrap_or_default();
    let mut mic_opts = vec![(String::new(), "System Default".to_owned())];
    for dev in list_input_sources() {
        let label = if dev.is_default {
            format!("{} (Default)", dev.description)
        } else {
            dev.description
        };
        mic_opts.push((dev.name, label));
    }
    {
        let dd = kit::dropdown(&mic_opts, &saved_mic, {
            let dir = data_dir.clone();
            let err_c = set_error.clone();
            let notice_c = set_notice.clone();
            move |val| {
                let target = if val.is_empty() {
                    None
                } else {
                    Some(val.as_str())
                };
                match save_input_device(&dir, target) {
                    Ok(()) => notice_c(Some("Microphone preference saved.".to_owned())),
                    Err(e) => err_c(Some(e)),
                }
            }
        });
        kit::card_row(
            &card,
            "Microphone",
            Some("PipeWire capture source for dictation and Voice Note"),
            true,
            &dd,
        );
    }

    let refresh_btn = kit::button("Refresh", {
        let ctx_c = ctx.clone();
        move || ctx_c.rebuild_current_page()
    });
    kit::card_row(
        &card,
        "Refresh Status",
        Some("Re-scan whisper.cpp binaries, models, and PipeWire microphones"),
        true,
        &refresh_btn,
    );

    stack.append(&sec);
}

fn build_engine_section(stack: &GtkBox, ctx: &Rc<SettingsContext>, set_error: &ErrorSink) {
    let (sec, card) = kit::section("Recognition Engine");
    let current = ctx.store.get_string("dictation.engine");
    let is_local = current == "whisper_local";
    let ctrl = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .build();
    ctrl.append(&badge("Multilingual Offline", "success"));
    if !is_local {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let btn = kit::button("Select", move || {
            err_c(
                ctx_c
                    .store
                    .set_string("dictation.engine", "whisper_local")
                    .err(),
            );
            ctx_c.rebuild_current_page();
        });
        ctrl.append(&btn);
    }
    kit::card_row(
        &card,
        "Local whisper.cpp",
        Some(
            "100% offline multilingual transcription via local whisper-server on 127.0.0.1 or whisper-cli. Supports Turkish and English.",
        ),
        true,
        &ctrl,
    );
    stack.append(&sec);
}

fn build_models_section(
    stack: &GtkBox,
    ctx: &Rc<SettingsContext>,
    models: &WhisperModelManager,
    set_error: &ErrorSink,
    set_notice: &NoticeSink,
) {
    let (sec, card) = kit::section("whisper.cpp Models");
    let snap = models.snapshot();
    let active_model =
        WhisperModelSize::from_setting(&ctx.store.get_string("dictation.whisper_model"));

    let status_labels: Rc<RefCell<BTreeMap<&'static str, Label>>> =
        Rc::new(RefCell::new(BTreeMap::new()));
    let prog_bars: Rc<RefCell<BTreeMap<&'static str, (GtkBox, GtkBox)>>> =
        Rc::new(RefCell::new(BTreeMap::new()));

    for &size in WhisperModelSize::ALL {
        let installed = snap.installed.contains(&size);
        let in_use = active_model == size;
        let downloading = snap.downloading.contains(&size);
        let pct = snap.progress.get(&size).copied();

        let row_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(6)
            .hexpand(true)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        let top = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SHEET_SPACING as i32)
            .valign(Align::Center)
            .build();
        let text_col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::TINY_GAP as i32)
            .hexpand(true)
            .build();
        let title_lbl = Label::builder()
            .label(size.title())
            .xalign(0.0)
            .css_classes(["flash-settings-row-title"])
            .build();
        let sub_text = if let Some(f) = pct {
            format!("Downloading\u{2026} {}%", (f * 100.0).round() as i32)
        } else {
            let state = if installed {
                "Installed locally"
            } else {
                "Not downloaded"
            };
            if in_use {
                format!("{state} \u{00B7} Active")
            } else {
                state.to_owned()
            }
        };
        let sub_lbl = Label::builder()
            .label(sub_text)
            .xalign(0.0)
            .css_classes(["flash-settings-row-desc"])
            .build();
        status_labels
            .borrow_mut()
            .insert(size.as_str(), sub_lbl.clone());
        text_col.append(&title_lbl);
        text_col.append(&sub_lbl);

        let right = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        if size == WhisperModelSize::Base {
            right.append(&badge("Recommended", "accent"));
        }
        if in_use {
            right.append(&badge("In Use", "accent"));
        } else if installed {
            right.append(&badge("Installed", "success"));
        }

        if installed {
            if !in_use {
                let ctx_c = ctx.clone();
                let err_c = set_error.clone();
                let use_btn = kit::button("Use", move || {
                    err_c(
                        ctx_c
                            .store
                            .set_string("dictation.whisper_model", size.as_str())
                            .err(),
                    );
                    with_app_state(move |st| {
                        st.dictation.controller.server.model_changed(size);
                    });
                    ctx_c.rebuild_current_page();
                });
                right.append(&use_btn);
            }
            let models_del = models.clone();
            let ctx_del = ctx.clone();
            let err_del = set_error.clone();
            let del_btn = kit::button("Delete", move || {
                match models_del.delete(size) {
                    Ok(()) => {
                        with_app_state(move |st| {
                            st.dictation.controller.server.model_deleted(size);
                        });
                        err_del(None);
                    }
                    Err(e) => err_del(Some(e)),
                }
                ctx_del.rebuild_current_page();
            });
            right.append(&del_btn);
        } else if downloading {
            let models_cancel = models.clone();
            let cancel_btn = kit::button("Cancel", move || {
                models_cancel.cancel_download(size);
            });
            right.append(&cancel_btn);
        } else {
            let models_dl = models.clone();
            let ctx_dl = ctx.clone();
            let err_dl = set_error.clone();
            let notice_dl = set_notice.clone();
            let dl_btn = kit::button("Download", move || {
                notice_dl(Some(format!(
                    "Downloading the {} model\u{2026}",
                    size.as_str()
                )));
                let res = models_dl.start_download(size, |ev| {
                    glib::MainContext::default().invoke(move || {
                        ACTIVE_MODEL_REFRESH.with(|slot| {
                            if let Some(cb) = slot.borrow().as_ref() {
                                cb(ev);
                            }
                        });
                    });
                });
                if let Err(e) = res {
                    err_dl(Some(e));
                } else {
                    ctx_dl.rebuild_current_page();
                }
            });
            right.append(&dl_btn);
        }

        top.append(&text_col);
        top.append(&right);
        row_box.append(&top);

        if downloading {
            let track = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .hexpand(true)
                .css_classes(["flash-dict-progress-track"])
                .build();
            let fill = GtkBox::builder()
                .width_request(((pct.unwrap_or(0.0) * 600.0).round() as i32).max(4))
                .css_classes(["flash-dict-progress-fill"])
                .build();
            track.append(&fill);
            row_box.append(&track);
            prog_bars.borrow_mut().insert(size.as_str(), (track, fill));
        }

        if card.first_child().is_some() {
            kit::add_divider(&card);
        }
        card.append(&row_box);
    }

    let footer_text = if snap.has_server && snap.has_cli {
        "whisper-server and whisper-cli found (warm loopback server with 5 min idle shutdown, CLI fallback)."
    } else if snap.has_server {
        "whisper-server found (runs locally on 127.0.0.1 with 5 min idle shutdown)."
    } else if snap.has_cli {
        "whisper-cli found (install whisper-server with whisper-cpp for faster warm dictation)."
    } else {
        "whisper-server and whisper-cli not found. Install on Arch Linux: sudo pacman -S whisper-cpp"
    };
    let footer_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .css_classes(["flash-settings-row"])
        .build();
    footer_row.append(&kit::note_muted(footer_text));
    kit::add_divider(&card);
    card.append(&footer_row);

    // Wire in-place download progress updates so scrolling and focus stay intact.
    {
        let labels = status_labels;
        let bars = prog_bars;
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let notice_c = set_notice.clone();
        ACTIVE_MODEL_REFRESH.with(|slot| {
            *slot.borrow_mut() = Some(Rc::new(move |ev| match ev {
                ModelEvent::Progress { size, fraction } => {
                    let pct = (fraction * 100.0).round() as i32;
                    if let Some(lbl) = labels.borrow().get(size.as_str()) {
                        lbl.set_text(&format!("Downloading\u{2026} {pct}%"));
                    }
                    if let Some((track, fill)) = bars.borrow().get(size.as_str()) {
                        let w = track.width().max(240);
                        fill.set_width_request(((fraction * w as f64).round() as i32).max(4));
                    }
                }
                ModelEvent::Finished {
                    size,
                    error,
                    cancelled,
                } => {
                    if let Some(msg) = error {
                        if cancelled {
                            notice_c(Some(msg));
                        } else {
                            err_c(Some(msg));
                        }
                    } else {
                        err_c(None);
                        notice_c(Some(format!("The {} model is ready.", size.as_str())));
                    }
                    ctx_c.rebuild_current_page();
                }
            }));
        });
    }

    stack.append(&sec);
}

fn build_smart_section(stack: &GtkBox, ctx: &Rc<SettingsContext>, set_error: &ErrorSink) {
    let (sec, card) = kit::section("Smart Recognition");
    {
        let on = ctx.store.get_bool("dictation_smart.phonetic_correction");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(on, move |v| {
            err_c(
                ctx_c
                    .store
                    .set_bool("dictation_smart.phonetic_correction", v)
                    .err(),
            );
        });
        kit::card_row(
            &card,
            "Smart Tech & Phonetic Correction",
            Some(
                "Built-in 220+ developer terms, Turkish/English phonetic fixes, and N-best recovery",
            ),
            true,
            &sw,
        );
    }
    {
        let on = ctx.store.get_bool("dictation_smart.auto_context");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(on, move |v| {
            err_c(
                ctx_c
                    .store
                    .set_bool("dictation_smart.auto_context", v)
                    .err(),
            );
        });
        kit::card_row(
            &card,
            "Auto Context Hints",
            Some(
                "Uses active app metadata in RAM to improve technical term accuracy (never logged)",
            ),
            true,
            &sw,
        );
    }
    let note_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .css_classes(["flash-settings-row"])
        .build();
    note_row.append(&kit::note_muted(
        "Model downloads on Linux start only when you press Download above.",
    ));
    kit::add_divider(&card);
    card.append(&note_row);
    stack.append(&sec);
}

fn build_replacements_section(
    stack: &GtkBox,
    ctx: &Rc<SettingsContext>,
    set_error: &ErrorSink,
    set_notice: &NoticeSink,
) {
    let (sec, card) = kit::section("Custom Replacements");
    let map = ctx.store.get_string_map("dictation_smart.replacements");

    let input_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .css_classes(["flash-settings-row", "compact"])
        .build();
    let heard_entry = kit::entry("Heard (enciniks)", "", 180);
    let arrow = Label::builder()
        .label("\u{2192}")
        .css_classes(["flash-settings-row-desc"])
        .build();
    let target_entry = kit::entry("Replacement (Nginx)", "", 180);
    let add_btn = kit::button("Add", {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let notice_c = set_notice.clone();
        let h_e = heard_entry.clone();
        let t_e = target_entry.clone();
        move || {
            let h = h_e.text().trim().to_owned();
            let t = t_e.text().trim().to_owned();
            if h.is_empty() || t.is_empty() {
                return;
            }
            let mut next = ctx_c.store.get_string_map("dictation_smart.replacements");
            next.insert(h.clone(), t.clone());
            match ctx_c
                .store
                .set_string_map("dictation_smart.replacements", &next)
            {
                Ok(()) => {
                    notice_c(Some(format!("Learned replacement: {h} \u{2192} {t}")));
                    ctx_c.rebuild_current_page();
                }
                Err(e) => err_c(Some(e)),
            }
        }
    });
    input_row.append(&heard_entry);
    input_row.append(&arrow);
    input_row.append(&target_entry);
    input_row.append(&add_btn);
    card.append(&input_row);

    for (heard, target) in map {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let key_rm = heard.clone();
        let btn = kit::button("Remove", move || {
            let mut next = ctx_c.store.get_string_map("dictation_smart.replacements");
            next.remove(&key_rm);
            err_c(
                ctx_c
                    .store
                    .set_string_map("dictation_smart.replacements", &next)
                    .err(),
            );
            ctx_c.rebuild_current_page();
        });
        kit::card_row(
            &card,
            &heard,
            Some(&format!("\u{2192} {target}")),
            true,
            &btn,
        );
    }
    stack.append(&sec);
}

fn build_audio_status_section(stack: &GtkBox) {
    let (sec, card) = kit::section("Audio & Auto-Paste");
    let has_rec = find_recorder_program().is_some();
    kit::card_row(
        &card,
        "Microphone Capture (PipeWire)",
        Some(if has_rec {
            "pw-record / pw-cat available for local 16 kHz PCM capture"
        } else {
            "Install PipeWire utilities (pw-record) to record from your microphone"
        }),
        true,
        &badge(
            if has_rec { "Ready" } else { "Missing" },
            if has_rec { "success" } else { "warning" },
        ),
    );
    let has_hypr = crate::hyprland::socket_path().is_some();
    kit::card_row(
        &card,
        "Hyprland Auto-Paste",
        Some(if has_hypr {
            "Completed dictation pastes into the previously focused window (clipboard fallback if none)"
        } else {
            "Completed dictation is copied to the clipboard when Hyprland IPC is unavailable"
        }),
        true,
        &badge(
            if has_hypr { "Ready" } else { "Clipboard" },
            if has_hypr { "success" } else { "muted" },
        ),
    );
    stack.append(&sec);
}
