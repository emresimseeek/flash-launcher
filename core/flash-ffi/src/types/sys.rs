//! C-compatible types for system tools: processes, audio devices, timers, pomodoro and keep awake.

use super::core::FlashTextRef;
use super::lists::FlashListKind;
use super::status::FlashStr;

/// One running process passed to `flash_processes_set` (64 bytes, align 8); readers stride by
/// `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashProcessRecord {
    /// Process id in `2..=INT32_MAX`.
    pub pid: u32,
    /// Number of listening TCP ports at `ports`, at most 32.
    pub port_count: u32,
    /// Start time in microseconds since the Unix epoch; paired with `pid` as the identity.
    pub start_us: u64,
    /// Physical memory footprint in bytes.
    pub footprint_bytes: u64,
    /// Display name (non-empty): the app's name, else the process name.
    pub name: FlashStr,
    /// Bundle id (macOS) or AUMID; may be empty.
    pub icon_key: FlashStr,
    /// Listening TCP ports; may be NULL when `port_count` is 0.
    pub ports: *const u16,
}

/// Direction bit of `FlashAudioDeviceRecord.directions`: supports audio output.
pub const FLASH_AUDIO_DIRECTION_OUTPUT: u32 = 1;
/// Direction bit of `FlashAudioDeviceRecord.directions`: supports audio input.
pub const FLASH_AUDIO_DIRECTION_INPUT: u32 = 2;
/// Flag bit of `FlashAudioDeviceRecord.flags`: current default output device.
pub const FLASH_AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT: u32 = 1;
/// Flag bit of `FlashAudioDeviceRecord.flags`: current default input device.
pub const FLASH_AUDIO_DEVICE_FLAG_DEFAULT_INPUT: u32 = 2;

/// How an audio device connects to the machine. Append-only; unknown values read as `Unknown`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashAudioTransport {
    /// Unknown or newer than this build.
    Unknown = 0,
    /// Built-in speakers or microphone.
    BuiltIn = 1,
    /// USB audio device.
    Usb = 2,
    /// Bluetooth classic or LE audio device.
    Bluetooth = 3,
    /// `AirPlay` receiver.
    AirPlay = 4,
    /// HDMI or `DisplayPort` audio.
    Display = 5,
    /// Virtual audio driver.
    Virtual = 6,
    /// Aggregate or multi-output device.
    Aggregate = 7,
    /// Any other transport.
    Other = 8,
}

/// One audio device passed to `flash_audio_devices_set` (48 bytes, align 8); readers stride by
/// `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashAudioDeviceRecord {
    /// Persistent device id; non-empty and unique across the feed.
    pub uid: FlashStr,
    /// Human-readable device name; non-empty.
    pub name: FlashStr,
    /// Bitmask of `FLASH_AUDIO_DIRECTION_*`; non-zero.
    pub directions: u32,
    /// A `FlashAudioTransport` value; unknown values read as `Unknown`.
    pub transport: u32,
    /// Bitmask of `FLASH_AUDIO_DEVICE_FLAG_*`.
    pub flags: u32,
}

/// Timer record kind: a countdown timer.
pub const FLASH_TIMER_KIND_TIMER: u32 = 1;
/// Timer record kind: the pomodoro.
pub const FLASH_TIMER_KIND_POMODORO: u32 = 2;
/// Timer record kind: keep awake.
pub const FLASH_TIMER_KIND_KEEP_AWAKE: u32 = 3;

/// Timer record state: running.
pub const FLASH_TIMER_STATE_RUNNING: u32 = 1;
/// Timer record state: paused.
pub const FLASH_TIMER_STATE_PAUSED: u32 = 2;

/// Pomodoro phase: focus round (0 for non-pomodoro records).
pub const FLASH_TIMER_PHASE_FOCUS: u32 = 1;
/// Pomodoro phase: short break.
pub const FLASH_TIMER_PHASE_SHORT_BREAK: u32 = 2;
/// Pomodoro phase: long break.
pub const FLASH_TIMER_PHASE_LONG_BREAK: u32 = 3;

/// Timer record flag: keep awake also prevents display idle sleep.
pub const FLASH_TIMER_FLAG_KEEP_DISPLAY: u32 = 1;

/// `flash_timer_edit` operation: pause.
pub const FLASH_TIMER_EDIT_PAUSE: u32 = 1;
/// `flash_timer_edit` operation: resume.
pub const FLASH_TIMER_EDIT_RESUME: u32 = 2;
/// `flash_timer_edit` operation: stop / cancel.
pub const FLASH_TIMER_EDIT_STOP: u32 = 3;
/// `flash_timer_edit` operation: skip pomodoro phase.
pub const FLASH_TIMER_EDIT_SKIP: u32 = 4;

/// One active timer, pomodoro, or keep-awake entry in a `FLASH_LIST_KIND_TIMERS` block
/// (120 bytes, align 8); readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashTimerRecord {
    /// Stable numeric id (passed to `flash_timer_edit`).
    pub id: u64,
    /// End time in Unix ms, or 0 for keep awake until stopped; for a paused item, the end if
    /// resumed now.
    pub ends_at_ms: i64,
    /// Remaining ms (0 for keep awake until stopped).
    pub remaining_ms: i64,
    /// `FLASH_TIMER_KIND_*`.
    pub kind: u32,
    /// `FLASH_TIMER_STATE_*`.
    pub state: u32,
    /// `FLASH_TIMER_PHASE_*` for pomodoro, 0 otherwise.
    pub phase: u32,
    /// 1-based focus round for pomodoro, 0 otherwise.
    pub round: u32,
    /// `FLASH_TIMER_FLAG_*`.
    pub flags: u32,
    /// Title shown in the Timers scope and status menu.
    pub title: FlashTextRef,
    /// Subtitle shown in the Timers scope and status menu.
    pub subtitle: FlashTextRef,
    /// Compact menu-bar / accessory text.
    pub short_text: FlashTextRef,
    /// Icon key (`timers.timer`, `timers.focus`, `timers.break`, `timers.keep_awake`).
    pub icon_key: FlashTextRef,
    /// Notification title when this item ends (empty for keep awake).
    pub alert_title: FlashTextRef,
    /// Notification body when this item ends (empty for keep awake).
    pub alert_body: FlashTextRef,
    /// Primary action verb.
    pub primary_verb: FlashTextRef,
    /// Stop / cancel verb.
    pub stop_verb: FlashTextRef,
    /// Skip verb (pomodoro only; empty otherwise).
    pub skip_verb: FlashTextRef,
}

const _: () = {
    assert!(std::mem::size_of::<FlashProcessRecord>() == 64);
    assert!(std::mem::align_of::<FlashProcessRecord>() == 8);
    assert!(std::mem::offset_of!(FlashProcessRecord, pid) == 0);
    assert!(std::mem::offset_of!(FlashProcessRecord, port_count) == 4);
    assert!(std::mem::offset_of!(FlashProcessRecord, start_us) == 8);
    assert!(std::mem::offset_of!(FlashProcessRecord, footprint_bytes) == 16);
    assert!(std::mem::offset_of!(FlashProcessRecord, name) == 24);
    assert!(std::mem::offset_of!(FlashProcessRecord, icon_key) == 40);
    assert!(std::mem::offset_of!(FlashProcessRecord, ports) == 56);

    assert!(std::mem::size_of::<FlashAudioDeviceRecord>() == 48);
    assert!(std::mem::align_of::<FlashAudioDeviceRecord>() == 8);
    assert!(std::mem::offset_of!(FlashAudioDeviceRecord, uid) == 0);
    assert!(std::mem::offset_of!(FlashAudioDeviceRecord, name) == 16);
    assert!(std::mem::offset_of!(FlashAudioDeviceRecord, directions) == 32);
    assert!(std::mem::offset_of!(FlashAudioDeviceRecord, transport) == 36);
    assert!(std::mem::offset_of!(FlashAudioDeviceRecord, flags) == 40);

    assert!(std::mem::size_of::<FlashTimerRecord>() == 120);
    assert!(std::mem::align_of::<FlashTimerRecord>() == 8);
    assert!(std::mem::size_of::<FlashTimerRecord>() == flash_core::lists::TIMER_RECORD_LEN);
    assert!(FlashListKind::Timers as u32 == flash_core::lists::ListKind::Timers as u32);
    assert!(std::mem::offset_of!(FlashTimerRecord, id) == 0);
    assert!(std::mem::offset_of!(FlashTimerRecord, ends_at_ms) == 8);
    assert!(std::mem::offset_of!(FlashTimerRecord, remaining_ms) == 16);
    assert!(std::mem::offset_of!(FlashTimerRecord, kind) == 24);
    assert!(std::mem::offset_of!(FlashTimerRecord, state) == 28);
    assert!(std::mem::offset_of!(FlashTimerRecord, phase) == 32);
    assert!(std::mem::offset_of!(FlashTimerRecord, round) == 36);
    assert!(std::mem::offset_of!(FlashTimerRecord, flags) == 40);
    assert!(std::mem::offset_of!(FlashTimerRecord, title) == 44);
    assert!(std::mem::offset_of!(FlashTimerRecord, subtitle) == 52);
    assert!(std::mem::offset_of!(FlashTimerRecord, short_text) == 60);
    assert!(std::mem::offset_of!(FlashTimerRecord, icon_key) == 68);
    assert!(std::mem::offset_of!(FlashTimerRecord, alert_title) == 76);
    assert!(std::mem::offset_of!(FlashTimerRecord, alert_body) == 84);
    assert!(std::mem::offset_of!(FlashTimerRecord, primary_verb) == 92);
    assert!(std::mem::offset_of!(FlashTimerRecord, stop_verb) == 100);
    assert!(std::mem::offset_of!(FlashTimerRecord, skip_verb) == 108);
};
