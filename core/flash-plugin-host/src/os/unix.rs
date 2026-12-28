//! unix: each plugin leads its own process group, so one signal ends it and every descendant that
//! stayed in the group.

use std::io;
use std::os::raw::c_int;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::api::BoxConfinement;

// `sys/signal.h` and `sys/errno.h`; the same values on macOS and Linux (x86_64/aarch64/arm/riscv64).
const SIGINT: c_int = 2;
const SIGKILL: c_int = 9;
#[cfg(target_os = "linux")]
const SIGPIPE: c_int = 13;
const SIGTERM: c_int = 15;
const ESRCH: i32 = 3;
#[cfg(target_os = "linux")]
const SIG_DFL: usize = 0;
#[cfg(target_os = "linux")]
const SIG_IGN: usize = 1;
#[cfg(target_os = "linux")]
const SIG_ERR: usize = usize::MAX;
#[cfg(target_os = "macos")]
const F_SETNOSIGPIPE: c_int = 73;

// Declared here rather than through the libc crate: three calls do not justify a dependency.
unsafe extern "C" {
    fn kill(pid: i32, sig: c_int) -> c_int;
    fn setsid() -> i32;
    fn signal(sig: c_int, handler: usize) -> usize;
    // Variadic, as in `sys/fcntl.h`: Apple arm64 passes variadic arguments on the stack, so a
    // fixed declaration would hand the flag over in a register fcntl never reads.
    #[cfg(target_os = "macos")]
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
}

static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);
static SIGNAL_HANDLER_INIT: Once = Once::new();

extern "C" fn handle_shutdown_signal(_sig: c_int) {
    SHUTDOWN_REQUESTED.store(true, Ordering::Release);
}

/// Installs an async-signal-safe `SIGINT`/`SIGTERM` handler and returns a flag set to `true` when
/// termination is requested. Idempotent.
#[must_use]
pub fn install_shutdown_signal_handler() -> &'static AtomicBool {
    SIGNAL_HANDLER_INIT.call_once(|| {
        let handler = handle_shutdown_signal as *const () as usize;
        // SAFETY: `handle_shutdown_signal` is an `extern "C" fn(c_int)` that only performs an
        // async-signal-safe `AtomicBool::store` and touches no locks, heap memory, or stdio.
        unsafe {
            let _ = signal(SIGINT, handler);
            let _ = signal(SIGTERM, handler);
        }
    });
    &SHUTDOWN_REQUESTED
}

/// The process group to kill: the plugin's pid, since it leads its own group.
#[derive(Debug)]
pub struct KillTarget {
    pgid: i32,
}

/// Makes the child lead a new session and process group (`pgid == pid`) with no controlling
/// terminal, so interactive shells never enable job control and every descendant stays in the
/// group that [`KillTarget::kill_tree`] terminates.
pub fn prepare(command: &mut Command) {
    // SAFETY: `setsid` is async-signal-safe (POSIX signal-safety) and takes no pointers; the
    // freshly forked child has a unique pid and is not a process group leader, so `setsid` puts
    // it in its own session and process group (`pgid == pid`) without a controlling tty.
    unsafe {
        command.pre_exec(|| {
            if setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// The kill target of a child started from a prepared command.
pub fn contain(child: &Child) -> io::Result<KillTarget> {
    let pgid = i32::try_from(child.id()).map_err(|_| io::Error::other("pid out of range"))?;
    Ok(KillTarget { pgid })
}

/// As [`contain`]: on macOS the box helper is confined by the App Sandbox its signature carries,
/// and on Windows by a Job Object with process, memory and UI limits. On Linux the host provides
/// process-group containment (`setsid` + `kill(-pgid, SIGKILL)`) while `flash-box` confines itself
/// at startup before reading untrusted input or starting threads (`no_new_privs`, `dumpable=0`,
/// `RLIMIT_CORE=0`, bounded `RLIMIT_NOFILE`, Landlock, and seccomp-bpf) and reports its active
/// level on stderr (`flash-box-sandbox:`).
pub fn contain_box(child: &Child, confinement: BoxConfinement) -> io::Result<KillTarget> {
    let _ = confinement;
    contain(child)
}

impl KillTarget {
    /// SIGKILL to the whole group. A group that is already gone is fine. Never called once the
    /// leader is reaped, so the pgid cannot name a reused process.
    pub fn kill_tree(&self) -> io::Result<()> {
        if self.pgid <= 1 {
            return Ok(());
        }
        // SAFETY: no pointers; a negative pid addresses the group this child leads.
        let status = unsafe { kill(-self.pgid, SIGKILL) };
        if status == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ESRCH) {
            Ok(())
        } else {
            Err(error)
        }
    }

    /// The group id, for tests.
    #[must_use]
    pub fn pgid(&self) -> i32 {
        self.pgid
    }
}

/// Stops a write into `stdin` after the plugin died from raising SIGPIPE; the write fails with
/// EPIPE instead.
#[cfg(target_os = "macos")]
pub fn guard_sigpipe(stdin: &ChildStdin) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let fd = stdin.as_raw_fd();
    // SAFETY: `fd` is the open write end owned by `stdin` for the whole call; F_SETNOSIGPIPE takes
    // one int argument and touches no memory.
    let status = unsafe { fcntl(fd, F_SETNOSIGPIPE, 1 as c_int) };
    if status == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Linux has no per-descriptor `F_SETNOSIGPIPE` (and `MSG_NOSIGNAL` applies only to sockets).
/// Rust binaries start with `SIGPIPE` ignored, so a write to a dead plugin pipe returns `EPIPE`;
/// if a host reset `SIGPIPE` to `SIG_DFL`, install `SIG_IGN` while leaving any custom handler
/// intact. Spawned children have `SIGPIPE` reset to `SIG_DFL` by `std::process::Command`.
#[cfg(target_os = "linux")]
pub fn guard_sigpipe(stdin: &ChildStdin) -> io::Result<()> {
    let _ = stdin;
    // SAFETY: `signal(SIGPIPE, SIG_IGN)` uses the standard constant handler value and touches no
    // memory; if a custom handler (neither `SIG_DFL` nor `SIG_IGN`) was installed, it is restored
    // immediately.
    let prev = unsafe { signal(SIGPIPE, SIG_IGN) };
    if prev == SIG_ERR {
        return Err(io::Error::last_os_error());
    }
    if prev != SIG_DFL && prev != SIG_IGN {
        // SAFETY: `prev` is the exact function pointer just returned by `signal(SIGPIPE, ...)`.
        let restored = unsafe { signal(SIGPIPE, prev) };
        if restored == SIG_ERR {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Other unix targets have no per-descriptor guard and keep Rust's default ignored disposition.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn guard_sigpipe(stdin: &ChildStdin) -> io::Result<()> {
    let _ = stdin;
    Ok(())
}
