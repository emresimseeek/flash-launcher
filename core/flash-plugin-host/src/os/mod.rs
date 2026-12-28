//! Every OS call of the host, and the only module of the crate allowed to hold `unsafe`.
//!
//! - macOS: `F_SETNOSIGPIPE` on each pipe Flash writes (Flash is a static library inside an app
//!   whose SIGPIPE is at its default, so a write to a dead plugin would kill Flash), and the
//!   process-group kill.
//! - Linux: process-group kill, plus ensuring `SIGPIPE` is ignored rather than left at `SIG_DFL`
//!   (Linux pipes have no `F_SETNOSIGPIPE`). The `flash-box` helper confines itself at startup
//!   before reading untrusted input or spawning threads (`PR_SET_NO_NEW_PRIVS`, `PR_SET_DUMPABLE=0`,
//!   `RLIMIT_CORE=0`, bounded `RLIMIT_NOFILE`, Landlock up to the kernel's newest supported ABI,
//!   and a seccomp-bpf deny list with `clone3 -> ENOSYS` fallback), and reports its active level
//!   to the host on stderr (`flash-box-sandbox:`).
//! - Windows: a Job Object with kill-on-close per process, assigned while the process is suspended;
//!   the box helper's job also caps its processes, its committed memory and its UI access.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::{
    KillTarget, contain, contain_box, guard_sigpipe, install_shutdown_signal_handler, prepare,
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{
    KillTarget, contain, contain_box, guard_sigpipe, install_shutdown_signal_handler, prepare,
};

#[cfg(feature = "test-hooks")]
pub mod test_support;

/// Overwrites every byte of `buf` with zero using volatile writes followed by a compiler fence so
/// the compiler cannot elide or reorder the wipe before the buffer is freed.
pub fn wipe(buf: &mut [u8]) {
    for byte in buf.iter_mut() {
        // SAFETY: `byte` is a valid, aligned, uniquely borrowed pointer to one byte in `buf`.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}
