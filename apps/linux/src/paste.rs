//! Tracks the previously focused Hyprland window and pastes into it after Flash hides.

use std::thread;
use std::time::Duration;

use gtk4::glib;

use crate::hyprland;
#[cfg(test)]
use crate::hyprland::DispatchSyntax;

/// Maximum wait for compositor focus to return to the previous window after hiding Flash.
const FOCUS_WAIT_ATTEMPTS: usize = 20;
const FOCUS_WAIT_INTERVAL: Duration = Duration::from_millis(25);
/// Small settle after `activewindow` matches so the target window receives `wl_keyboard.enter`.
const POST_FOCUS_SETTLE: Duration = Duration::from_millis(25);

/// Well-known terminal emulator Wayland app-ids / X11 classes that require `Ctrl+Shift+V`.
const TERMINAL_CLASSES: &[&str] = &[
    "alacritty",
    "blackbox",
    "com.mitchellh.ghostty",
    "com.raggesilver.blackbox",
    "cool-retro-term",
    "dev.warp.warp",
    "foot",
    "footclient",
    "ghostty",
    "gnome-terminal",
    "gnome-terminal-server",
    "kitty",
    "konsole",
    "org.codeberg.dnkl.foot",
    "org.gnome.console",
    "org.gnome.terminal",
    "org.kde.konsole",
    "org.wezfurlong.wezterm",
    "rio",
    "st",
    "st-256color",
    "tabby",
    "terminator",
    "tilix",
    "urxvt",
    "warp",
    "wezterm",
    "xfce4-terminal",
    "xterm",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusedWindow {
    pub address: String,
    pub class: String,
}

/// Captures the currently focused Hyprland window before Flash maps over it.
pub fn capture_focused_window() -> Option<FocusedWindow> {
    let win = hyprland::query_active_window()?;
    Some(FocusedWindow {
        address: win.address,
        class: win.class,
    })
}

/// Returns `true` if `class` identifies a terminal emulator that expects `Ctrl+Shift+V`.
pub fn is_terminal_class(class: &str) -> bool {
    let lower = class.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    TERMINAL_CLASSES.iter().any(|&t| lower == t)
        || lower.ends_with(".terminal")
        || lower.contains("kitty")
        || lower.contains("alacritty")
        || lower.contains("ghostty")
        || lower.contains("wezterm")
}

/// Returns the `(mods, key)` pair for pasting into `target`.
pub fn paste_chord(target: &FocusedWindow) -> (&'static str, &'static str) {
    if is_terminal_class(&target.class) {
        ("CTRL_SHIFT", "v")
    } else {
        ("CTRL", "v")
    }
}

/// Formats the exact Hyprland `dispatch` string for `target` under `syntax`.
#[cfg(test)]
pub fn paste_dispatch_command(
    syntax: DispatchSyntax,
    target: &FocusedWindow,
) -> Result<String, String> {
    let (mods, key) = paste_chord(target);
    hyprland::format_send_shortcut(syntax, mods, key, &target.address)
}

/// Waits on a background thread until focus returns to `target`, then dispatches the paste
/// chord via the Hyprland socket. On failure (including thread-spawn failure), `on_failure`
/// runs on the GTK main thread while the copied item remains on the clipboard.
pub fn schedule_paste(
    target: Option<FocusedWindow>,
    on_failure: impl FnOnce(String) + Send + 'static,
) {
    let Some(target) = target else {
        on_failure("Copied to clipboard (no previous window to paste into).".to_owned());
        return;
    };
    let on_failure_spawn = std::sync::Arc::new(std::sync::Mutex::new(Some(on_failure)));
    let cb = on_failure_spawn.clone();
    let spawned = thread::Builder::new()
        .name("flash-paste".to_owned())
        .spawn(move || {
            let mut focused = false;
            for _ in 0..FOCUS_WAIT_ATTEMPTS {
                if let Some(current) = capture_focused_window()
                    && current.address == target.address
                {
                    focused = true;
                    break;
                }
                thread::sleep(FOCUS_WAIT_INTERVAL);
            }
            if !focused {
                report_paste_failure(
                    &cb,
                    "Copied to clipboard (focus did not return to window).".to_owned(),
                );
                return;
            }
            thread::sleep(POST_FOCUS_SETTLE);
            let (mods, key) = paste_chord(&target);
            if let Err(err) = hyprland::send_shortcut(mods, key, &target.address) {
                eprintln!("flash-linux: paste dispatch failed: {err}");
                report_paste_failure(
                    &cb,
                    "Copied to clipboard (could not send paste shortcut).".to_owned(),
                );
            }
        });
    if let Err(err) = spawned {
        eprintln!("flash-linux: failed to start paste thread: {err}");
        report_paste_failure(
            &on_failure_spawn,
            "Copied to clipboard (could not start paste worker).".to_owned(),
        );
    }
}

fn report_paste_failure(
    cb: &std::sync::Arc<std::sync::Mutex<Option<impl FnOnce(String) + Send + 'static>>>,
    msg: String,
) {
    if let Ok(mut guard) = cb.lock()
        && let Some(f) = guard.take()
    {
        glib::MainContext::default().invoke(move || f(msg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_ctrl_shift_v_for_terminals_and_ctrl_v_otherwise() {
        let term = FocusedWindow {
            address: "0xabc123".to_owned(),
            class: "kitty".to_owned(),
        };
        assert_eq!(
            paste_dispatch_command(DispatchSyntax::Lua, &term).unwrap(),
            r#"dispatch hl.dsp.send_shortcut({ mods = "CTRL_SHIFT", key = "v", window = "address:0xabc123" })"#
        );
        assert_eq!(
            paste_dispatch_command(DispatchSyntax::Classic, &term).unwrap(),
            "dispatch sendshortcut CTRL_SHIFT, v, address:0xabc123"
        );

        let browser = FocusedWindow {
            address: "0x111222".to_owned(),
            class: "firefox".to_owned(),
        };
        assert_eq!(
            paste_dispatch_command(DispatchSyntax::Lua, &browser).unwrap(),
            r#"dispatch hl.dsp.send_shortcut({ mods = "CTRL", key = "v", window = "address:0x111222" })"#
        );
    }
}
