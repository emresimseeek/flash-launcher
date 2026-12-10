//! C-compatible program outcome and completion payload types.

use super::FlashStr;

/// How a core-managed program run ended. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashProgramOutcome {
    /// Exited normally; `exit_code` holds the code (0 is success).
    Exited = 0,
    /// Ended on Unix by a signal Flash did not send; `exit_code` holds the signal number.
    Signalled = 1,
    /// Killed at its deadline with its process group or job.
    TimedOut = 2,
    /// The program could not be started (missing or refused).
    NotStarted = 3,
    /// The runner's concurrent limit was reached; nothing started.
    Busy = 4,
    /// This row's run is still alive; nothing started.
    AlreadyRunning = 5,
    /// Stopped by `flash_program_cancel` or leaving the output scope.
    Cancelled = 6,
    /// Stopped with its tree because captured output reached its byte cap.
    OutputCapped = 7,
}

/// Payload for `FLASH_EVENT_KIND_PROGRAM_DONE`, 40 bytes, align 8. Borrowed for the callback only.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashProgramDone {
    /// `sizeof(FlashProgramDone)` (40).
    pub struct_size: u32,
    /// A `FlashProgramOutcome` value.
    pub outcome: u32,
    /// The run id written by `flash_program_run`.
    pub run_id: u64,
    /// `FLASH_PLUGIN_*` of the row that started the run.
    pub plugin: u32,
    /// Exit code or signal number when applicable; 0 otherwise.
    pub exit_code: i32,
    /// Core-formatted status words for the run, borrowed for the callback only; empty when the
    /// plugin has none. Read only when `struct_size >= 40`.
    pub message: FlashStr,
}

impl FlashProgramDone {
    /// Builds a borrowed FFI payload referencing `done.message` for the duration of the callback.
    #[must_use]
    pub fn from_done(done: &flash_core::ProgramDone) -> Self {
        let message = if done.message.is_empty() {
            FlashStr {
                ptr: std::ptr::null(),
                len: 0,
            }
        } else {
            FlashStr {
                ptr: done.message.as_ptr(),
                len: done.message.len(),
            }
        };
        Self {
            struct_size: u32::try_from(std::mem::size_of::<Self>()).unwrap_or(40),
            outcome: done.outcome as u32,
            run_id: done.run_id,
            plugin: u32::from(done.plugin),
            exit_code: done.exit_code,
            message,
        }
    }
}

const _: () = assert!(std::mem::size_of::<FlashProgramDone>() == 40);
const _: () = assert!(std::mem::align_of::<FlashProgramDone>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashProgramDone, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashProgramDone, outcome) == 4);
const _: () = assert!(std::mem::offset_of!(FlashProgramDone, run_id) == 8);
const _: () = assert!(std::mem::offset_of!(FlashProgramDone, plugin) == 16);
const _: () = assert!(std::mem::offset_of!(FlashProgramDone, exit_code) == 20);
const _: () = assert!(std::mem::offset_of!(FlashProgramDone, message) == 24);
const _: () =
    assert!(FlashProgramOutcome::Exited as u32 == flash_core::ProgramOutcome::Exited as u32);
const _: () =
    assert!(FlashProgramOutcome::Cancelled as u32 == flash_core::ProgramOutcome::Cancelled as u32);
const _: () = assert!(
    FlashProgramOutcome::OutputCapped as u32 == flash_core::ProgramOutcome::OutputCapped as u32
);
