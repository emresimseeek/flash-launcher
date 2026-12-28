//! Settings > Timers page matching `TimersPage.swift` using only the shared Stitch kit.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Orientation, Widget};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;

const FOCUS_KEY: &str = "timers.pomodoro_focus_minutes";
const SHORT_BREAK_KEY: &str = "timers.pomodoro_short_break_minutes";
const LONG_BREAK_KEY: &str = "timers.pomodoro_long_break_minutes";
const ROUNDS_KEY: &str = "timers.pomodoro_rounds";
const KEEP_DISPLAY_KEY: &str = "timers.keep_awake_display";

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let error_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .build();
    let set_error = {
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

    let (pomo_sec, pomo_card) = kit::section("Pomodoro");
    add_int_row(
        ctx,
        &pomo_card,
        &set_error,
        "Focus",
        "Pomodoro focus length in minutes (1-180).",
        FOCUS_KEY,
        25,
        1,
        180,
    );
    add_int_row(
        ctx,
        &pomo_card,
        &set_error,
        "Short break",
        "Pomodoro short break length in minutes (1-60).",
        SHORT_BREAK_KEY,
        5,
        1,
        60,
    );
    add_int_row(
        ctx,
        &pomo_card,
        &set_error,
        "Long break",
        "Pomodoro long break length in minutes (1-120).",
        LONG_BREAK_KEY,
        15,
        1,
        120,
    );
    add_int_row(
        ctx,
        &pomo_card,
        &set_error,
        "Focus rounds",
        "Focus rounds before a long break (2-12).",
        ROUNDS_KEY,
        4,
        2,
        12,
    );
    stack.append(&pomo_sec);

    let (awake_sec, awake_card) = kit::section("Keep Awake");
    let keep_on = ctx
        .core
        .setting_get(KEEP_DISPLAY_KEY)
        .map_or(true, |v| v.trim() != "false");
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(keep_on, move |on| {
            let res = ctx_c
                .core
                .setting_set(KEEP_DISPLAY_KEY, if on { "true" } else { "false" });
            err_c(res.err().map(|e| format!("Could not save setting: {e}")));
        });
        kit::card_row(
            &awake_card,
            "Keep Awake also keeps the display on.",
            None,
            false,
            &sw,
        );
    }
    stack.append(&awake_sec);
    stack.append(&error_slot);

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

#[allow(clippy::too_many_arguments)]
fn add_int_row(
    ctx: &Rc<SettingsContext>,
    card: &GtkBox,
    set_error: &Rc<impl Fn(Option<String>) + 'static>,
    title: &str,
    desc: &str,
    key: &'static str,
    fallback: i64,
    min: i64,
    max: i64,
) {
    let cur = ctx
        .core
        .setting_get(key)
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(fallback);
    let ctx_c = ctx.clone();
    let err_c = set_error.clone();
    let stepper = kit::stepper_row(cur, min, max, move |next| {
        let res = ctx_c.core.setting_set(key, &next.to_string());
        err_c(res.err().map(|e| format!("Could not save setting: {e}")));
    });
    kit::card_row(card, title, Some(desc), false, &stepper);
}
