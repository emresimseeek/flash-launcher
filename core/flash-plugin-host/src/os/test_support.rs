//! OS calls only tests make, compiled only with the `test-hooks` feature.

#[cfg(unix)]
pub use unix_support::pid_gone;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use unix_support::reset_sigpipe_default;
#[cfg(windows)]
pub use windows_support::{
    JobLimits, ProcessWatch, job_handle_inherits, job_limits, own_job_limits,
};

#[cfg(unix)]
mod unix_support {
    use std::os::raw::c_int;
    use std::time::{Duration, Instant};

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    const SIGPIPE: c_int = 13;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    const SIG_DFL: usize = 0;
    const ESRCH: i32 = 3;

    unsafe extern "C" {
        fn kill(pid: i32, sig: c_int) -> c_int;
        // `void (*signal(int, void (*)(int)))(int)`: a handler is a pointer-sized value.
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        fn signal(sig: c_int, handler: usize) -> usize;
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    /// Puts SIGPIPE back to its default disposition, as in an app that links Flash, for the whole
    /// process: only a test binary of its own may call it.
    pub fn reset_sigpipe_default() {
        // SAFETY: SIG_DFL is the documented default handler value; no Rust code relies on the
        // ignored disposition the runtime set.
        unsafe {
            signal(SIGPIPE, SIG_DFL);
        }
    }

    /// Polls until `pid` no longer exists (`kill(pid, 0)` gives ESRCH) or `within` passes; a zombie
    /// still exists. True when it is gone.
    #[must_use]
    pub fn pid_gone(pid: i32, within: Duration) -> bool {
        let end = Instant::now() + within;
        loop {
            // SAFETY: signal 0 only checks that the process exists.
            let status = unsafe { kill(pid, 0) };
            if status != 0 && std::io::Error::last_os_error().raw_os_error() == Some(ESRCH) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(windows)]
mod windows_support {
    use std::ffi::c_void;
    use std::time::Duration;

    use crate::os::KillTarget;
    use crate::os::windows::{
        BasicUiRestrictions, ExtendedLimitInformation, JOB_OBJECT_BASIC_UI_RESTRICTIONS,
        JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
    };

    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;
    const HANDLE_FLAG_INHERIT: u32 = 0x0000_0001;

    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn GetHandleInformation(handle: *mut c_void, flags: *mut u32) -> i32;
        fn QueryInformationJobObject(
            job: *mut c_void,
            class: i32,
            info: *mut c_void,
            len: u32,
            returned: *mut u32,
        ) -> i32;
    }

    /// A process opened while it is alive, so a later wait cannot reach a process that reused its
    /// pid.
    pub struct ProcessWatch(*mut c_void);

    impl ProcessWatch {
        /// Opens `pid` for waiting; `None` when it is already gone.
        #[must_use]
        pub fn open(pid: u32) -> Option<ProcessWatch> {
            // SAFETY: no pointers in; the handle is owned by the returned value.
            let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
            (!handle.is_null()).then_some(ProcessWatch(handle))
        }

        /// True when the process ended within `within`.
        #[must_use]
        pub fn wait(&self, within: Duration) -> bool {
            let ms = u32::try_from(within.as_millis()).unwrap_or(u32::MAX - 1);
            // SAFETY: the handle is open and owned by self.
            unsafe { WaitForSingleObject(self.0, ms) == WAIT_OBJECT_0 }
        }
    }

    impl Drop for ProcessWatch {
        fn drop(&mut self) {
            // SAFETY: the handle is open and owned by self, closed once here.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    /// Whether the job handle could be inherited by a child process; a failed query is an error,
    /// never a quiet "no".
    pub fn job_handle_inherits(target: &KillTarget) -> std::io::Result<bool> {
        let mut flags = 0u32;
        // SAFETY: the job handle is open for the borrow; `flags` is a valid out pointer.
        let ok = unsafe { GetHandleInformation(target.raw(), &raw mut flags) } != 0;
        if !ok {
            return Err(std::io::Error::last_os_error());
        }
        Ok(flags & HANDLE_FLAG_INHERIT != 0)
    }

    /// The limits a job holds its processes to, as the OS reports them.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct JobLimits {
        /// `JOB_OBJECT_LIMIT_*` flags in effect.
        pub limit_flags: u32,
        /// Simultaneously active processes allowed.
        pub active_process_limit: u32,
        /// Committed bytes one process may hold.
        pub process_memory_limit: usize,
        /// `JOB_OBJECT_UILIMIT_*` flags in effect.
        pub ui_restrictions: u32,
    }

    /// Reads the extended limits and the UI restrictions of the job.
    pub fn job_limits(target: &KillTarget) -> std::io::Result<JobLimits> {
        limits_of(target.raw())
    }

    /// Reads the limits of the job the calling process runs in, for a child that reports its own.
    pub fn own_job_limits() -> std::io::Result<JobLimits> {
        // A null job handle names the calling process's own job.
        limits_of(std::ptr::null_mut())
    }

    fn limits_of(job: *mut c_void) -> std::io::Result<JobLimits> {
        // SAFETY: an all-zero struct is a valid out value for the query to fill.
        let mut limits: ExtendedLimitInformation = unsafe { std::mem::zeroed() };
        query(job, JOB_OBJECT_EXTENDED_LIMIT_INFORMATION, &mut limits)?;
        let mut ui = BasicUiRestrictions {
            ui_restrictions_class: 0,
        };
        query(job, JOB_OBJECT_BASIC_UI_RESTRICTIONS, &mut ui)?;
        Ok(JobLimits {
            limit_flags: limits.basic_limit_information.limit_flags,
            active_process_limit: limits.basic_limit_information.active_process_limit,
            process_memory_limit: limits.process_memory_limit,
            ui_restrictions: ui.ui_restrictions_class,
        })
    }

    fn query<T>(job: *mut c_void, class: i32, info: &mut T) -> std::io::Result<()> {
        let len = u32::try_from(size_of::<T>()).unwrap_or(u32::MAX);
        // SAFETY: `job` is a job handle the caller keeps open for the call, or null for the
        // caller's own job; `info` is a live struct of the class's documented layout, `len` is its
        // size, and NULL skips the returned length.
        let ok = unsafe {
            QueryInformationJobObject(
                job,
                class,
                std::ptr::from_mut(info).cast(),
                len,
                std::ptr::null_mut(),
            )
        } != 0;
        if !ok {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}
