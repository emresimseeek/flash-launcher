//! Opens the Windows notification center for the top bar's bell: the system's own Win+N
//! shortcut, sent as input.

use std::mem::size_of;

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_N, VK_RWIN, VK_SHIFT,
};

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Opens the notification center with Win+N. A modifier still held from the click (Shift, Ctrl,
/// Alt or the other Windows key) is released first, so the chord is exactly Win+N.
#[must_use]
pub fn notification_center() -> bool {
    let mut inputs = Vec::with_capacity(10);
    for vk in [VK_SHIFT, VK_CONTROL, VK_MENU, VK_RWIN] {
        // SAFETY: a plain read of the key state.
        if unsafe { GetAsyncKeyState(i32::from(vk.0)) } < 0 {
            inputs.push(key(vk, true));
        }
    }
    inputs.extend([
        key(VK_LWIN, false),
        key(VK_N, false),
        key(VK_N, true),
        key(VK_LWIN, true),
    ]);
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(40);
    // SAFETY: `inputs` holds initialised keyboard inputs and outlives the call.
    let sent = unsafe { SendInput(&inputs, size) };
    usize::try_from(sent).is_ok_and(|n| n == inputs.len())
}
