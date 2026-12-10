//! System tools FFI exports: processes feed, audio devices feed, timer list and timer edit.

use flash_core::Error;
use flash_core::plugins::audio::{AudioDeviceRecord, AudioTransport, MAX_AUDIO_DEVICES};
use flash_core::plugins::processes::{MAX_PROCESS_PORTS, MAX_PROCESSES, ProcessRecord};

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{
    FlashAudioDeviceRecord, FlashCore, FlashError, FlashListHeader, FlashProcessRecord, FlashStatus,
};

const PROCESS_RECORD_SIZE: usize = std::mem::size_of::<FlashProcessRecord>();
const AUDIO_RECORD_SIZE: usize = std::mem::size_of::<FlashAudioDeviceRecord>();

unsafe fn read_process_records(
    records: *const FlashProcessRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<ProcessRecord>, Error> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if records.is_null() {
        return Err(Error::InvalidArgument { what: "records" });
    }
    if record_size < PROCESS_RECORD_SIZE {
        return Err(Error::InvalidArgument {
            what: "record_size",
        });
    }
    if count > MAX_PROCESSES {
        return Err(Error::InvalidArgument {
            what: "too many process records",
        });
    }
    let base = records.cast::<u8>();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let offset = i.checked_mul(record_size).ok_or(Error::InvalidArgument {
            what: "record_size",
        })?;
        // SAFETY: caller guarantees `count * record_size` readable bytes at `records`.
        let raw = unsafe {
            base.add(offset)
                .cast::<FlashProcessRecord>()
                .read_unaligned()
        };
        let port_count = raw.port_count as usize;
        if port_count > MAX_PROCESS_PORTS {
            return Err(Error::InvalidArgument {
                what: "too many ports on a process record",
            });
        }
        let ports = if port_count == 0 {
            Vec::new()
        } else {
            if raw.ports.is_null() {
                return Err(Error::InvalidArgument { what: "ports" });
            }
            // SAFETY: caller guarantees `port_count` readable `u16` values at `raw.ports`.
            unsafe { std::slice::from_raw_parts(raw.ports, port_count) }.to_vec()
        };
        // SAFETY: caller guarantees `name` and `icon_key` are readable for their lengths.
        let name = unsafe { str_arg(raw.name.ptr, raw.name.len, "name") }?.to_owned();
        // SAFETY: caller guarantees `icon_key` is readable for its length.
        let icon_key =
            unsafe { str_arg(raw.icon_key.ptr, raw.icon_key.len, "icon_key") }?.to_owned();
        out.push(ProcessRecord {
            pid: raw.pid,
            start_us: raw.start_us,
            footprint_bytes: raw.footprint_bytes,
            name,
            icon_key,
            ports,
        });
    }
    Ok(out)
}

unsafe fn read_audio_records(
    records: *const FlashAudioDeviceRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<AudioDeviceRecord>, Error> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if records.is_null() {
        return Err(Error::InvalidArgument { what: "records" });
    }
    if record_size < AUDIO_RECORD_SIZE {
        return Err(Error::InvalidArgument {
            what: "record_size",
        });
    }
    if count > MAX_AUDIO_DEVICES {
        return Err(Error::InvalidArgument {
            what: "too many audio devices",
        });
    }
    let base = records.cast::<u8>();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let offset = i.checked_mul(record_size).ok_or(Error::InvalidArgument {
            what: "record_size",
        })?;
        // SAFETY: caller guarantees `count * record_size` readable bytes at `records`.
        let raw = unsafe {
            base.add(offset)
                .cast::<FlashAudioDeviceRecord>()
                .read_unaligned()
        };
        // SAFETY: caller guarantees `uid` and `name` are readable for their lengths.
        let uid = unsafe { str_arg(raw.uid.ptr, raw.uid.len, "uid") }?.to_owned();
        // SAFETY: caller guarantees `name` is readable for its length.
        let name = unsafe { str_arg(raw.name.ptr, raw.name.len, "name") }?.to_owned();
        out.push(AudioDeviceRecord {
            uid,
            name,
            directions: raw.directions,
            transport: AudioTransport::from_u32(raw.transport),
            flags: raw.flags,
        });
    }
    Ok(out)
}

/// Replaces the running process list with `count` records read `record_size` bytes apart.
///
/// `count` 0 empties the list (`records` may then be NULL). A non-empty feed posts
/// `FLASH_EVENT_KIND_RESULTS_STALE`; an empty feed posts nothing. Validation failures leave the
/// previous list intact. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `records` must be NULL or point to `count * record_size`
/// readable bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_processes_set(
    core: *const FlashCore,
    records: *const FlashProcessRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: caller guarantees the record array per this function's contract.
        let parsed = unsafe { read_process_records(records, count, record_size) }?;
        core.set_processes(parsed)
    };
    // SAFETY: caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Replaces the audio device list with `count` records read `record_size` bytes apart.
///
/// `count` 0 empties the list (`records` may then be NULL). A non-empty feed posts
/// `FLASH_EVENT_KIND_RESULTS_STALE`; an empty feed posts nothing. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `records` must be NULL or point to `count * record_size`
/// readable bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_audio_devices_set(
    core: *const FlashCore,
    records: *const FlashAudioDeviceRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: caller guarantees the record array per this function's contract.
        let parsed = unsafe { read_audio_records(records, count, record_size) }?;
        core.set_audio_devices(&parsed)
    };
    // SAFETY: caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes every running or paused timer, pomodoro and keep-awake entry in end order as a
/// `FLASH_LIST_KIND_TIMERS` block of `FlashTimerRecord`s to `*out_list`; free with
/// `flash_list_free`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_timer_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointers per this function's contract.
    unsafe { list_export(core, out_list, out_err, flash_core::Core::timer_list) }
}

/// Applies `edit` (`FLASH_TIMER_EDIT_*`) to timer, pomodoro, or keep-awake entry `id`.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_timer_edit(
    core: *const FlashCore,
    id: u64,
    edit: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        core.timer_edit(id, edit)
    };
    // SAFETY: caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
