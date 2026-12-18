//! Windows: each plugin runs in its own Job Object with kill-on-close. The process starts
//! suspended and is assigned before its first instruction, so no child it starts escapes the job;
//! if Flash dies, the OS closes the job handle and the job ends the whole tree. The box helper's job
//! also allows one process, caps its committed memory and shuts it out of the shared UI.

use std::ffi::c_void;
use std::io;
use std::mem::{align_of, offset_of, size_of};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::{ChildExt, CommandExt};
use std::process::{Child, ChildStdin, Command};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::api::BoxConfinement;

// Process Creation Flags.
const CREATE_SUSPENDED: u32 = 0x0000_0004;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
// JOBOBJECTINFOCLASS and the limit flags, from the SetInformationJobObject,
// JOBOBJECT_BASIC_LIMIT_INFORMATION and JOBOBJECT_BASIC_UI_RESTRICTIONS pages.
pub(super) const JOB_OBJECT_BASIC_UI_RESTRICTIONS: i32 = 4;
pub(super) const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
const JOB_OBJECT_LIMIT_PROCESS_MEMORY: u32 = 0x0000_0100;
const JOB_OBJECT_UILIMIT_HANDLES: u32 = 0x0000_0001;
const JOB_OBJECT_UILIMIT_READCLIPBOARD: u32 = 0x0000_0002;
const JOB_OBJECT_UILIMIT_WRITECLIPBOARD: u32 = 0x0000_0004;
const JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS: u32 = 0x0000_0008;
const JOB_OBJECT_UILIMIT_DISPLAYSETTINGS: u32 = 0x0000_0010;
const JOB_OBJECT_UILIMIT_GLOBALATOMS: u32 = 0x0000_0020;
const JOB_OBJECT_UILIMIT_DESKTOP: u32 = 0x0000_0040;
const JOB_OBJECT_UILIMIT_EXITWINDOWS: u32 = 0x0000_0080;
// The box helper only speaks over its pipes, so it is refused every UI path out of its job.
const BOX_UI_RESTRICTIONS: u32 = JOB_OBJECT_UILIMIT_HANDLES
    | JOB_OBJECT_UILIMIT_READCLIPBOARD
    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
    | JOB_OBJECT_UILIMIT_GLOBALATOMS
    | JOB_OBJECT_UILIMIT_DESKTOP
    | JOB_OBJECT_UILIMIT_EXITWINDOWS;

#[repr(C)]
pub(super) struct BasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    pub(super) limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    pub(super) active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
#[expect(clippy::struct_field_names, reason = "the field names of winnt.h")]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
pub(super) struct ExtendedLimitInformation {
    pub(super) basic_limit_information: BasicLimitInformation,
    io_info: IoCounters,
    pub(super) process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[repr(C)]
pub(super) struct BasicUiRestrictions {
    pub(super) ui_restrictions_class: u32,
}

// The x64 layout of the winnt.h structs (LARGE_INTEGER is 8-byte aligned, SIZE_T and ULONG_PTR are
// 8 bytes); a wrong declaration fails the build, which windows-check runs on the Mac.
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(size_of::<BasicLimitInformation>() == 64);
    assert!(align_of::<BasicLimitInformation>() == 8);
    assert!(offset_of!(BasicLimitInformation, per_process_user_time_limit) == 0);
    assert!(offset_of!(BasicLimitInformation, per_job_user_time_limit) == 8);
    assert!(offset_of!(BasicLimitInformation, limit_flags) == 16);
    assert!(offset_of!(BasicLimitInformation, minimum_working_set_size) == 24);
    assert!(offset_of!(BasicLimitInformation, maximum_working_set_size) == 32);
    assert!(offset_of!(BasicLimitInformation, active_process_limit) == 40);
    assert!(offset_of!(BasicLimitInformation, affinity) == 48);
    assert!(offset_of!(BasicLimitInformation, priority_class) == 56);
    assert!(offset_of!(BasicLimitInformation, scheduling_class) == 60);
    assert!(size_of::<IoCounters>() == 48);
    assert!(align_of::<IoCounters>() == 8);
    assert!(offset_of!(IoCounters, read_operation_count) == 0);
    assert!(offset_of!(IoCounters, write_operation_count) == 8);
    assert!(offset_of!(IoCounters, other_operation_count) == 16);
    assert!(offset_of!(IoCounters, read_transfer_count) == 24);
    assert!(offset_of!(IoCounters, write_transfer_count) == 32);
    assert!(offset_of!(IoCounters, other_transfer_count) == 40);
    assert!(size_of::<ExtendedLimitInformation>() == 144);
    assert!(align_of::<ExtendedLimitInformation>() == 8);
    assert!(offset_of!(ExtendedLimitInformation, basic_limit_information) == 0);
    assert!(offset_of!(ExtendedLimitInformation, io_info) == 64);
    assert!(offset_of!(ExtendedLimitInformation, process_memory_limit) == 112);
    assert!(offset_of!(ExtendedLimitInformation, job_memory_limit) == 120);
    assert!(offset_of!(ExtendedLimitInformation, peak_process_memory_used) == 128);
    assert!(offset_of!(ExtendedLimitInformation, peak_job_memory_used) == 136);
    assert!(size_of::<BasicUiRestrictions>() == 4);
    assert!(align_of::<BasicUiRestrictions>() == 4);
};

// Declared here rather than through windows-sys: six kernel32 calls do not justify a dependency.
unsafe extern "system" {
    fn CreateJobObjectW(attributes: *mut c_void, name: *const u16) -> *mut c_void;
    fn SetInformationJobObject(job: *mut c_void, class: i32, info: *mut c_void, len: u32) -> i32;
    fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
    fn TerminateJobObject(job: *mut c_void, exit_code: u32) -> i32;
    fn ResumeThread(thread: *mut c_void) -> u32;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

/// The plugin's Job Object; closing it (drop) ends every process still in it.
#[derive(Debug)]
pub struct KillTarget {
    job: *mut c_void,
}

// SAFETY: a job handle is a kernel handle, usable from any thread; the value only closes it once.
unsafe impl Send for KillTarget {}
// SAFETY: TerminateJobObject on a shared handle is thread-safe in the kernel.
unsafe impl Sync for KillTarget {}

impl Drop for KillTarget {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateJobObjectW and is closed only here.
        unsafe {
            CloseHandle(self.job);
        }
    }
}

/// Starts the child suspended and without a console window.
pub fn prepare(command: &mut Command) {
    command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
}

/// The limits of one plugin's job beyond kill-on-close.
struct JobPolicy {
    /// Extra `JOB_OBJECT_LIMIT_*` flags, with the values they read.
    limit_flags: u32,
    active_process_limit: u32,
    process_memory_limit: usize,
    /// `JOB_OBJECT_UILIMIT_*` flags; zero sets none.
    ui_restrictions: u32,
}

/// Puts the suspended child into a new kill-on-close job, then lets it run. On an error the caller
/// kills the child, which is still suspended.
pub fn contain(child: &Child) -> io::Result<KillTarget> {
    contain_in_job(
        child,
        &JobPolicy {
            limit_flags: 0,
            active_process_limit: 0,
            process_memory_limit: 0,
            ui_restrictions: 0,
        },
    )
}

/// As [`contain`], in a job that also holds the box helper to one process, to the committed memory
/// of `confinement` and away from the clipboard, desktops, global atoms and other processes' windows.
pub fn contain_box(child: &Child, confinement: BoxConfinement) -> io::Result<KillTarget> {
    contain_in_job(
        child,
        &JobPolicy {
            limit_flags: JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_PROCESS_MEMORY,
            active_process_limit: 1,
            process_memory_limit: confinement.process_memory_bytes,
            ui_restrictions: BOX_UI_RESTRICTIONS,
        },
    )
}

fn contain_in_job(child: &Child, policy: &JobPolicy) -> io::Result<KillTarget> {
    // SAFETY: NULL attributes give a default descriptor and a handle that cannot be inherited, so
    // no plugin keeps the job alive after Flash dies; NULL name makes it unnamed.
    let job = unsafe { CreateJobObjectW(std::ptr::null_mut(), std::ptr::null()) };
    if job.is_null() {
        return Err(io::Error::last_os_error());
    }
    let target = KillTarget { job };
    // SAFETY: an all-zero struct is a valid "no limits" value; the policy's fields are then set.
    let mut info: ExtendedLimitInformation = unsafe { std::mem::zeroed() };
    info.basic_limit_information.limit_flags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | policy.limit_flags;
    info.basic_limit_information.active_process_limit = policy.active_process_limit;
    info.process_memory_limit = policy.process_memory_limit;
    set_job_information(&target, JOB_OBJECT_EXTENDED_LIMIT_INFORMATION, &mut info)?;
    if policy.ui_restrictions != 0 {
        let mut ui = BasicUiRestrictions {
            ui_restrictions_class: policy.ui_restrictions,
        };
        set_job_information(&target, JOB_OBJECT_BASIC_UI_RESTRICTIONS, &mut ui)?;
    }
    // SAFETY: both handles are open for the call; the child handle has the rights Command gives.
    let assigned = unsafe { AssignProcessToJobObject(target.job, child.as_raw_handle()) };
    if assigned == 0 {
        return Err(io::Error::last_os_error());
    }
    let thread = child.main_thread_handle();
    // SAFETY: the borrowed main-thread handle is open for the call.
    let resumed = unsafe { ResumeThread(thread.as_raw_handle()) };
    if resumed == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(target)
}

/// Sets one information class on the job; `info` must be the struct that class documents.
fn set_job_information<T>(target: &KillTarget, class: i32, info: &mut T) -> io::Result<()> {
    let len = u32::try_from(size_of::<T>()).unwrap_or(u32::MAX);
    // SAFETY: the job handle is open while target lives; `info` is a live struct of the class's
    // documented layout and `len` is its size.
    let set =
        unsafe { SetInformationJobObject(target.job, class, std::ptr::from_mut(info).cast(), len) };
    if set == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl KillTarget {
    /// Ends every process in the job; ending an empty job is fine.
    pub fn kill_tree(&self) -> io::Result<()> {
        // SAFETY: the job handle is open while self lives.
        let ok = unsafe { TerminateJobObject(self.job, 1) };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn raw(&self) -> *mut c_void {
        self.job
    }
}

/// Windows raises no SIGPIPE: a write to a dead child's pipe fails with a broken-pipe error.
pub fn guard_sigpipe(stdin: &ChildStdin) -> io::Result<()> {
    let _ = stdin;
    Ok(())
}

static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);
static CTRL_HANDLER_INIT: Once = Once::new();

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}

unsafe extern "system" fn handle_console_ctrl(ctrl_type: u32) -> i32 {
    // CTRL_C_EVENT (0), CTRL_BREAK_EVENT (1), CTRL_CLOSE_EVENT (2), CTRL_SHUTDOWN_EVENT (6).
    if matches!(ctrl_type, 0 | 1 | 2 | 6) {
        SHUTDOWN_REQUESTED.store(true, Ordering::Release);
        1
    } else {
        0
    }
}

/// Installs a Windows console control handler (`Ctrl+C`, `Ctrl+Break`, `Close`, `Shutdown`) and
/// returns a flag set to `true` when termination is requested. Idempotent.
#[must_use]
pub fn install_shutdown_signal_handler() -> &'static AtomicBool {
    CTRL_HANDLER_INIT.call_once(|| {
        // SAFETY: `handle_console_ctrl` only sets an `AtomicBool` and returns a Win32 `BOOL`.
        unsafe {
            let _ = SetConsoleCtrlHandler(Some(handle_console_ctrl), 1);
        }
    });
    &SHUTDOWN_REQUESTED
}
