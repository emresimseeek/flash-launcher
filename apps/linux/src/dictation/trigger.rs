//! Pure press/release trigger state machine mirroring `DictationTrigger.swift`.
//!
//! Kept free of audio, clocks, and GTK so every transition for `toggle`, `hold`,
//! and `double_tap` is directly unit-testable with plain millisecond timestamps.

use super::DictationTriggerMode;

/// `DictationMetrics.swift`: `doubleTapWindowMs` (400 ms).
pub const DOUBLE_TAP_WINDOW_MS: i64 = 400;

/// What one hotkey event asks of the recorder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerEffect {
    None,
    Start,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerPhase {
    Idle,
    /// Double-tap: first press seen at this timestamp, waiting for the second.
    Armed {
        at_ms: i64,
    },
    Recording,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DictationTrigger {
    pub mode: DictationTriggerMode,
    pub double_tap_window_ms: i64,
    phase: TriggerPhase,
}

impl DictationTrigger {
    pub const fn new(mode: DictationTriggerMode) -> Self {
        Self {
            mode,
            double_tap_window_ms: DOUBLE_TAP_WINDOW_MS,
            phase: TriggerPhase::Idle,
        }
    }

    pub const fn phase(self) -> TriggerPhase {
        self.phase
    }

    /// Hotkey went down.
    pub fn press(&mut self, now_ms: i64) -> TriggerEffect {
        match (self.phase, self.mode) {
            (TriggerPhase::Recording, DictationTriggerMode::Hold) => {
                // Ignore key auto-repeat while held down.
                TriggerEffect::None
            }
            (TriggerPhase::Recording, _) => {
                self.phase = TriggerPhase::Idle;
                TriggerEffect::Stop
            }
            (TriggerPhase::Idle, DictationTriggerMode::DoubleTap) => {
                self.phase = TriggerPhase::Armed { at_ms: now_ms };
                TriggerEffect::None
            }
            (TriggerPhase::Armed { at_ms }, DictationTriggerMode::DoubleTap) => {
                if now_ms.saturating_sub(at_ms) <= self.double_tap_window_ms {
                    self.phase = TriggerPhase::Recording;
                    TriggerEffect::Start
                } else {
                    self.phase = TriggerPhase::Armed { at_ms: now_ms };
                    TriggerEffect::None
                }
            }
            (TriggerPhase::Idle | TriggerPhase::Armed { .. }, _) => {
                self.phase = TriggerPhase::Recording;
                TriggerEffect::Start
            }
        }
    }

    /// Hotkey came up; only `hold` stops on release.
    pub fn release(&mut self) -> TriggerEffect {
        if self.mode == DictationTriggerMode::Hold && self.phase == TriggerPhase::Recording {
            self.phase = TriggerPhase::Idle;
            TriggerEffect::Stop
        } else {
            TriggerEffect::None
        }
    }

    /// Start triggered from the launcher or menu, where there is no key to hold or double-tap.
    pub fn start_directly(&mut self) -> TriggerEffect {
        if self.phase == TriggerPhase::Recording {
            TriggerEffect::None
        } else {
            self.phase = TriggerPhase::Recording;
            TriggerEffect::Start
        }
    }

    /// Resets after Stop, Cancel, or error.
    pub fn reset(&mut self) {
        self.phase = TriggerPhase::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_mode_starts_and_stops_on_press_and_ignores_release() {
        let mut t = DictationTrigger::new(DictationTriggerMode::Toggle);
        assert_eq!(t.press(0), TriggerEffect::Start);
        assert_eq!(t.release(), TriggerEffect::None);
        assert_eq!(t.press(500), TriggerEffect::Stop);
        assert_eq!(t.phase(), TriggerPhase::Idle);
    }

    #[test]
    fn hold_mode_ignores_repeat_and_stops_on_release() {
        let mut t = DictationTrigger::new(DictationTriggerMode::Hold);
        assert_eq!(t.press(100), TriggerEffect::Start);
        assert_eq!(t.press(150), TriggerEffect::None);
        assert_eq!(t.release(), TriggerEffect::Stop);
        assert_eq!(t.release(), TriggerEffect::None);
    }

    #[test]
    fn double_tap_respects_window_and_rearms_when_late() {
        let mut t = DictationTrigger::new(DictationTriggerMode::DoubleTap);
        assert_eq!(t.press(1000), TriggerEffect::None);
        assert_eq!(t.phase(), TriggerPhase::Armed { at_ms: 1000 });
        assert_eq!(t.press(1450), TriggerEffect::None);
        assert_eq!(t.phase(), TriggerPhase::Armed { at_ms: 1450 });
        assert_eq!(t.press(1750), TriggerEffect::Start);
        assert_eq!(t.press(2500), TriggerEffect::Stop);
    }

    #[test]
    fn direct_start_and_reset() {
        let mut t = DictationTrigger::new(DictationTriggerMode::DoubleTap);
        assert_eq!(t.start_directly(), TriggerEffect::Start);
        assert_eq!(t.start_directly(), TriggerEffect::None);
        t.reset();
        assert_eq!(t.phase(), TriggerPhase::Idle);
    }
}
