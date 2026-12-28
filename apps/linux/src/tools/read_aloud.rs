//! Read Aloud floating HUD capsule (`ReadAloudOverlay.swift`, `ReadAloudModel.swift`).
//! Uses an external speech program (`spd-say`, `espeak-ng`, or `piper`) when installed.
//! Never logs spoken text; surfaces counts, state, and missing package names cleanly.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Label, Orientation, Window,
};

use crate::tools::helpers::{build_tool_window, find_program};

/// `ReadAloudMetrics.swift`.
const PILL_W: i32 = 356;
const PILL_H: i32 = 44;
const H_PAD: i32 = 14;
const ITEM_GAP: i32 = 8;
const MAX_CHARS: usize = 16_000;
const RATE_PRESETS: &[f64] = &[0.85, 1.0, 1.25, 1.5, 2.0];

pub const MISSING_TTS_MSG: &str = "Read Aloud requires speech-dispatcher (spd-say), espeak-ng, or piper-tts, none of which is installed.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TtsEngine {
    SpdSay,
    EspeakNg,
    Piper,
}

fn detect_engine() -> Option<TtsEngine> {
    if find_program("spd-say").is_some() {
        Some(TtsEngine::SpdSay)
    } else if find_program("espeak-ng").is_some() {
        Some(TtsEngine::EspeakNg)
    } else if find_program("piper").is_some() {
        Some(TtsEngine::Piper)
    } else {
        None
    }
}

/// Strips markdown decoration and caps length on a word boundary (`ReadAloudModel.sanitizeForSpeech`).
pub fn sanitize_for_speech(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_CHARS));
    let mut in_fence = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let cleaned = trimmed
            .trim_start_matches('#')
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        for word in cleaned.split_whitespace() {
            let token = if word.starts_with("http://") || word.starts_with("https://") {
                "link"
            } else {
                word
            };
            if !out.is_empty() {
                if out.len() + 1 + token.len() > MAX_CHARS {
                    return out;
                }
                out.push(' ');
            }
            out.push_str(token);
        }
    }
    out
}

pub fn format_rate(rate: f64) -> String {
    if (rate - (rate * 10.0).round() / 10.0).abs() < 1e-6 {
        format!("{rate:.1}x")
    } else {
        format!("{rate:.2}x")
    }
}

pub struct ReadAloudWindow {
    window: Window,
    dot: GtkBox,
    status_label: Label,
    rate_btn: Button,
    pause_btn: Button,
    rate_idx: Cell<usize>,
    paused: Cell<bool>,
    speaking: Cell<bool>,
    child: RefCell<Option<Child>>,
    last_text: RefCell<String>,
}

impl ReadAloudWindow {
    pub fn open(app: &Application, initial_text: Option<String>) -> Rc<Self> {
        let window = build_tool_window(app, "Read Aloud", PILL_W, PILL_H);
        let pill = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .valign(Align::Center)
            .width_request(PILL_W)
            .height_request(PILL_H)
            .css_classes(["flash-tool-shell", "pill"])
            .build();
        pill.set_margin_start(H_PAD);
        pill.set_margin_end(H_PAD);

        let dot = GtkBox::builder()
            .valign(Align::Center)
            .css_classes(["flash-tool-dot"])
            .build();
        let status_label = Label::builder()
            .label("Idle")
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .css_classes(["flash-tool-subtitle"])
            .build();
        let rate_btn = Button::builder()
            .label("1.0x")
            .width_request(48) // ReadAloudMetrics.rateButtonWidth
            .css_classes(["flash-tool-btn"])
            .build();
        let pause_btn = Button::builder()
            .label("\u{25B6}")
            .width_request(28) // ReadAloudMetrics.iconButtonWidth
            .tooltip_text("Speak clipboard / Pause")
            .css_classes(["flash-tool-btn"])
            .build();
        let stop_btn = Button::builder()
            .label("\u{25A0}")
            .width_request(28)
            .tooltip_text("Stop")
            .css_classes(["flash-tool-btn", "danger"])
            .build();
        let close_btn = Button::builder()
            .label("\u{2715}")
            .css_classes(["flash-tool-btn", "icon"])
            .build();

        pill.append(&dot);
        pill.append(&status_label);
        pill.append(&rate_btn);
        pill.append(&pause_btn);
        pill.append(&stop_btn);
        pill.append(&close_btn);
        window.set_child(Some(&pill));

        let st = Rc::new(Self {
            window: window.clone(),
            dot,
            status_label,
            rate_btn,
            pause_btn,
            rate_idx: Cell::new(1),
            paused: Cell::new(false),
            speaking: Cell::new(false),
            child: RefCell::new(None),
            last_text: RefCell::new(String::new()),
        });

        let st_r = st.clone();
        st.rate_btn.connect_clicked(move |_| {
            let next = (st_r.rate_idx.get() + 1) % RATE_PRESETS.len();
            st_r.rate_idx.set(next);
            st_r.rate_btn.set_label(&format_rate(RATE_PRESETS[next]));
            if st_r.speaking.get() {
                let txt = st_r.last_text.borrow().clone();
                st_r.speak(&txt);
            }
        });

        let st_p = st.clone();
        st.pause_btn.connect_clicked(move |_| {
            if st_p.speaking.get() {
                st_p.toggle_pause();
            } else if let Some(display) = gdk::Display::default() {
                let weak = Rc::downgrade(&st_p);
                display
                    .clipboard()
                    .read_text_async(gtk4::gio::Cancellable::NONE, move |res| {
                        if let Some(st) = weak.upgrade() {
                            match res {
                                Ok(Some(t)) => st.speak(&t),
                                _ => st.status_label.set_text("Clipboard has no text to read."),
                            }
                        }
                    });
            }
        });

        let st_stop = st.clone();
        stop_btn.connect_clicked(move |_| st_stop.stop());

        let st_close = st.clone();
        close_btn.connect_clicked(move |_| st_close.close());

        let st_key = st.clone();
        let key = EventControllerKey::new();
        key.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                st_key.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        let st_req = st.clone();
        window.connect_close_request(move |_| {
            st_req.stop();
            glib::Propagation::Proceed
        });

        window.present();
        if let Some(text) = initial_text {
            st.speak(&text);
        } else if detect_engine().is_none() {
            st.status_label.set_text(MISSING_TTS_MSG);
        }
        st
    }

    pub fn speak(self: &Rc<Self>, raw: &str) {
        self.stop();
        let Some(engine) = detect_engine() else {
            self.status_label.set_text(MISSING_TTS_MSG);
            return;
        };
        let clean = sanitize_for_speech(raw);
        if clean.is_empty() {
            self.status_label.set_text("Nothing to read.");
            return;
        }
        let words = clean.split_whitespace().count();
        let rate = RATE_PRESETS[self.rate_idx.get()];
        let mut cmd = match engine {
            TtsEngine::SpdSay => {
                let mut c = Command::new("spd-say");
                let pct = ((rate - 1.0) * 100.0).round().clamp(-100.0, 100.0) as i32;
                c.args(["-w", "-r", &pct.to_string(), "--", &clean]);
                c
            }
            TtsEngine::EspeakNg => {
                let mut c = Command::new("espeak-ng");
                let wpm = (160.0 * rate).round() as i32;
                c.args(["-s", &wpm.to_string(), "--stdin"]);
                c
            }
            TtsEngine::Piper => {
                let mut c = Command::new("piper");
                c.args(["--length_scale", &format!("{:.2}", 1.0 / rate)]);
                c
            }
        };
        cmd.stdin(
            if engine == TtsEngine::EspeakNg || engine == TtsEngine::Piper {
                Stdio::piped()
            } else {
                Stdio::null()
            },
        )
        .stdout(Stdio::null())
        .stderr(Stdio::null());

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                self.status_label
                    .set_text(&format!("Speech engine failed: {e}"));
                return;
            }
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(clean.as_bytes());
        }
        *self.last_text.borrow_mut() = clean;
        *self.child.borrow_mut() = Some(child);
        self.speaking.set(true);
        self.paused.set(false);
        self.dot.remove_css_class("paused");
        self.dot.add_css_class("speaking");
        self.pause_btn.set_label("\u{23F8}");
        self.status_label
            .set_text(&format!("Speaking · {} · {words} words", format_rate(rate)));

        let weak = Rc::downgrade(self);
        glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            let Some(st) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let finished = {
                let mut slot = st.child.borrow_mut();
                match slot.as_mut().map(Child::try_wait) {
                    Some(Ok(Some(_))) | Some(Err(_)) => {
                        *slot = None;
                        true
                    }
                    None => return glib::ControlFlow::Break,
                    Some(Ok(None)) => false,
                }
            };
            if finished {
                st.mark_idle();
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    fn toggle_pause(&self) {
        let Some(child) = self.child.borrow().as_ref().map(Child::id) else {
            return;
        };
        let next_paused = !self.paused.get();
        let sig = if next_paused { "-STOP" } else { "-CONT" };
        let ok = Command::new("kill")
            .args([sig, &child.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            self.paused.set(next_paused);
            self.dot.remove_css_class("speaking");
            self.dot.remove_css_class("paused");
            self.dot
                .add_css_class(if next_paused { "paused" } else { "speaking" });
            self.pause_btn
                .set_label(if next_paused { "\u{25B6}" } else { "\u{23F8}" });
        }
    }

    fn mark_idle(&self) {
        self.speaking.set(false);
        self.paused.set(false);
        self.dot.remove_css_class("speaking");
        self.dot.remove_css_class("paused");
        self.pause_btn.set_label("\u{25B6}");
        self.status_label.set_text("Idle");
    }

    pub fn stop(&self) {
        if let Some(mut c) = self.child.borrow_mut().take() {
            let pid = c.id().to_string();
            let _ = Command::new("kill").args(["-CONT", &pid]).status();
            let _ = c.kill();
            let _ = c.wait();
        }
        self.mark_idle();
    }

    pub fn close(&self) {
        self.stop();
        self.window.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_markdown_code_and_urls() {
        let raw = "# Title\nRead **this** `code` at https://example.com\n```rust\nfn main(){}\n```\nDone.";
        assert_eq!(
            sanitize_for_speech(raw),
            "Title Read this code at link Done."
        );
    }
}
