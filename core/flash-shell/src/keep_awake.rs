//! Keep Awake: a top bar switch that keeps the display and the system on while it is held.
//!
//! `SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED)` holds the
//! request for the calling thread until the same thread calls it again with `ES_CONTINUOUS` alone,
//! so every hold and release runs on the UI thread that owns the bar. Windows drops the request
//! with the thread, so a crash or exit releases it too; [`Awake`] also releases on drop, on a
//! switch-off and when the chip is turned off in settings.
//!
//! The switch logic is pure and tested on every OS; only [`Awake::apply`] calls Windows.

/// `ES_CONTINUOUS`: the state lasts until the next call that clears it.
pub const ES_CONTINUOUS: u32 = 0x8000_0000;
/// `ES_DISPLAY_REQUIRED`: keep the display on.
pub const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
/// `ES_SYSTEM_REQUIRED`: keep the system out of sleep.
pub const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;

/// The flags that hold the machine awake.
pub const HOLD: u32 = ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED;
/// The flags that give the hold back.
pub const RELEASE: u32 = ES_CONTINUOUS;

/// What to tell Windows after a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// Nothing changed.
    None,
    /// Start holding.
    Hold,
    /// Stop holding.
    Release,
}

impl Call {
    /// The flags for `SetThreadExecutionState`, if a call is due.
    #[must_use]
    pub fn flags(self) -> Option<u32> {
        match self {
            Self::None => None,
            Self::Hold => Some(HOLD),
            Self::Release => Some(RELEASE),
        }
    }
}

/// The switch.
#[derive(Debug, Default)]
pub struct Awake {
    held: bool,
}

impl Awake {
    /// Whether the machine is held awake now.
    #[must_use]
    pub fn held(&self) -> bool {
        self.held
    }

    /// Flips the switch.
    pub fn toggle(&mut self) -> Call {
        self.set(!self.held)
    }

    /// Sets the switch to `on`.
    pub fn set(&mut self, on: bool) -> Call {
        if on == self.held {
            return Call::None;
        }
        self.held = on;
        if on { Call::Hold } else { Call::Release }
    }

    /// Flips the switch and tells Windows; returns whether it is held now. A refused hold leaves
    /// the switch off.
    pub fn toggle_now(&mut self) -> bool {
        let call = self.toggle();
        if !apply(call) && call == Call::Hold {
            self.held = false;
        }
        self.held
    }

    /// Sets the switch to `on` and tells Windows.
    pub fn set_now(&mut self, on: bool) {
        let call = self.set(on);
        if !apply(call) && call == Call::Hold {
            self.held = false;
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if self.held {
            self.held = false;
            let _ = apply(Call::Release);
        }
    }
}

/// Tells Windows about `call` for this thread; `true` when nothing was due or the call worked.
#[must_use]
pub fn apply(call: Call) -> bool {
    let Some(flags) = call.flags() else {
        return true;
    };
    set_state(flags).is_some()
}

/// Sets this thread's execution state to `flags`; the previous state, or `None` if Windows
/// refused (elsewhere `flags` comes back, as nothing is held).
#[cfg(windows)]
#[expect(unsafe_code, reason = "SetThreadExecutionState")]
#[must_use]
pub fn set_state(flags: u32) -> Option<u32> {
    use windows::Win32::System::Power::{EXECUTION_STATE, SetThreadExecutionState};
    // SAFETY: a plain flag call for this thread; a zero return means it failed.
    let previous = unsafe { SetThreadExecutionState(EXECUTION_STATE(flags)) }.0;
    (previous != 0).then_some(previous)
}

/// Sets this thread's execution state to `flags`; the previous state, or `None` if Windows
/// refused (elsewhere `flags` comes back, as nothing is held).
#[cfg(not(windows))]
#[must_use]
pub fn set_state(flags: u32) -> Option<u32> {
    Some(flags)
}

#[cfg(test)]
#[path = "keep_awake_tests.rs"]
mod tests;
