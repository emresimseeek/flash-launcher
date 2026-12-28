//! Defensive OS-level containment applied inside `flash-box` before reading untrusted input.
//!
//! On macOS the helper binary is confined by the App Sandbox in its code signature, and on Windows
//! the host places it inside a restricted Job Object. On Linux the helper confines itself before
//! spawning any worker threads or reading stdin, using safe crate wrappers (`rustix`, `landlock`,
//! `seccompiler`) with zero `unsafe` code:
//!
//! 1. `RLIMIT_CORE = 0` and `PR_SET_DUMPABLE = 0` (no core dumps, blocks same-UID `ptrace` attach).
//! 2. `PR_SET_NO_NEW_PRIVS = 1` (required for unprivileged Landlock/seccomp; blocks privilege gain).
//! 3. Landlock up to the newest ABI the kernel supports (denies all filesystem access, TCP/UDP
//!    bind/connect, pathname Unix sockets, abstract Unix sockets, and cross-domain signals).
//!    On kernels without Landlock (`RulesetStatus::NotEnforced`), containment degrades explicitly
//!    and reports `level=degraded_no_landlock` to stderr so the host never assumes file isolation
//!    that is not active. Any unexpected failure of a supported rule aborts the helper.
//! 4. `RLIMIT_NOFILE` capped at [`MAX_OPEN_FILES`] (after Landlock drops its temporary ruleset fd).
//! 5. Two stacked seccomp-bpf filters: `clone3` returns `ENOSYS` so glibc falls back cleanly to
//!    `clone(CLONE_THREAD)` for Wasmtime helper threads, and a deny list returns `EPERM` for
//!    process creation, `exec*`, sockets, `ptrace`, cross-process memory/fd calls, cross-process
//!    signals, mounts, namespaces, keyring, BPF, `io_uring`, kernel modules, SysV/POSIX IPC, and
//!    privilege/clock mutation syscalls. `mmap`/`mprotect`/`madvise`/`brk`, `memfd_create`, signal
//!    delivery/return, futexes, clocks, and `getrandom` remain allowed for Wasmtime.
//!
//! Why `RLIMIT_AS` and `RLIMIT_NPROC` are not set:
//! - On 64-bit Linux, Wasmtime defaults to a 4 GiB `memory_reservation` plus a 32 MiB
//!   `memory_guard_size` per linear memory (up to 8 memories in `SumMemoryLimiter`), which is
//!   unbacked virtual address space. `RLIMIT_AS` caps virtual address space rather than RSS, so
//!   capping it to a plugin memory budget fails Wasmtime's initial `mmap` with `ENOMEM`. Guest
//!   memory is bounded instead by `SumMemoryLimiter`, instance/table caps, bounded stdio buffers,
//!   and (when launched inside one) an external cgroup v2 `memory.max` scope.
//! - `RLIMIT_NPROC` counts processes and threads across the entire real UID (the user's whole
//!   desktop session), not just this helper; the seccomp `fork`/`vfork`/`clone`/`clone3` rules
//!   enforce the per-process no-new-process policy without breaking helper threads.

/// Structured stderr prefix read by `flash-plugin-host` to learn the active containment level.
pub const SANDBOX_REPORT_PREFIX: &str = "flash-box-sandbox:";

/// Maximum open file descriptors permitted after Landlock setup on Linux.
///
/// The helper inherits stdin (0), stdout (1), and stderr (2), and may allocate anonymous memory
/// descriptors via `memfd_create` for Wasmtime copy-on-write memory initialization.
#[cfg(target_os = "linux")]
const MAX_OPEN_FILES: u64 = 32;

/// Summary of the containment controls active in this helper process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxLevel {
    /// All requested Linux controls (including full Landlock ABI support) are enforced.
    Full,
    /// Landlock is enforced, but the running kernel lacks some newer ABI features.
    PartialAbi,
    /// Landlock is unsupported or disabled in the kernel; seccomp, `no_new_privs`, `dumpable=0`,
    /// and rlimits are enforced.
    DegradedNoLandlock,
    /// Non-Linux target where OS confinement is applied outside the helper process.
    External,
}

impl SandboxLevel {
    /// Stable wire token emitted on stderr.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::PartialAbi => "partial_abi",
            Self::DegradedNoLandlock => "degraded_no_landlock",
            Self::External => "external",
        }
    }
}

/// Active containment report produced by [`apply_sandbox`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SandboxReport {
    /// Overall containment level.
    pub level: SandboxLevel,
    /// Landlock ruleset enforcement status token.
    pub landlock: &'static str,
    /// Effective `RLIMIT_NOFILE` applied, if set by this module.
    pub nofile: Option<u64>,
}

impl SandboxReport {
    /// Formats the single stderr status line parsed by `flash-plugin-host`.
    #[must_use]
    pub fn format_line(self) -> String {
        match self.nofile {
            Some(nofile) => format!(
                "{SANDBOX_REPORT_PREFIX} level={} landlock={} seccomp=applied no_new_privs=1 dumpable=0 core=0 nofile={nofile}",
                self.level.as_str(),
                self.landlock,
            ),
            None => format!(
                "{SANDBOX_REPORT_PREFIX} level={} landlock={} seccomp=external",
                self.level.as_str(),
                self.landlock,
            ),
        }
    }
}

/// Applies OS-level self-confinement before reading untrusted input or starting threads.
///
/// On Linux this emits one `flash-box-sandbox:` status line to stderr so the host always knows
/// whether Landlock is active or degraded. On failure of any supported control, returns `Err` so
/// the caller exits immediately instead of running unconfined.
pub fn apply_sandbox() -> Result<SandboxReport, String> {
    let report = platform::apply()?;
    if matches!(
        report.level,
        SandboxLevel::Full | SandboxLevel::PartialAbi | SandboxLevel::DegradedNoLandlock
    ) {
        eprintln!("{}", report.format_line());
    }
    Ok(report)
}

/// Runs runtime checks proving the active sandbox blocks file opens, sockets, and child processes
/// while still allowing helper threads (test-hooks only).
#[cfg(all(target_os = "linux", any(test, feature = "test-hooks")))]
pub fn probe_containment(readable_file: &std::path::Path) -> Result<String, String> {
    platform::probe(readable_file)
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::{SandboxLevel, SandboxReport};

    #[expect(
        clippy::unnecessary_wraps,
        reason = "the Linux version of this function can fail"
    )]
    pub(super) fn apply() -> Result<SandboxReport, String> {
        Ok(SandboxReport {
            level: SandboxLevel::External,
            landlock: "external",
            nofile: None,
        })
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::collections::BTreeMap;

    use landlock::{
        ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, Ruleset, RulesetAttr,
        RulesetStatus, Scope,
    };
    use rustix::process::{
        DumpableBehavior, Resource, Rlimit, getrlimit, set_dumpable_behavior, setrlimit,
    };
    use rustix::thread::set_no_new_privs;
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
        SeccompRule, TargetArch, apply_filter_all_threads,
    };

    use super::{MAX_OPEN_FILES, SandboxLevel, SandboxReport};

    const TARGET_ABI: ABI = ABI::V10;

    pub(super) fn apply() -> Result<SandboxReport, String> {
        // 1. Disable core dumps and same-UID ptrace attach.
        setrlimit(
            Resource::Core,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        )
        .map_err(|e| format!("sandbox: setrlimit(RLIMIT_CORE=0) failed: {e}"))?;
        set_dumpable_behavior(DumpableBehavior::NotDumpable)
            .map_err(|e| format!("sandbox: prctl(PR_SET_DUMPABLE=0) failed: {e}"))?;

        // 2. Forbid privilege gain across exec; required for unprivileged Landlock and seccomp.
        set_no_new_privs(true)
            .map_err(|e| format!("sandbox: prctl(PR_SET_NO_NEW_PRIVS=1) failed: {e}"))?;

        // 3. Apply Landlock before lowering RLIMIT_NOFILE because creating a ruleset uses a temp fd.
        let (level, landlock_state) = apply_landlock()?;

        // 4. Cap open file descriptors without failing if the parent imposed an even lower hard cap.
        let current_nofile = getrlimit(Resource::Nofile);
        let nofile_cap = current_nofile
            .maximum
            .map_or(MAX_OPEN_FILES, |hard| hard.min(MAX_OPEN_FILES));
        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(nofile_cap),
                maximum: Some(nofile_cap),
            },
        )
        .map_err(|e| format!("sandbox: setrlimit(RLIMIT_NOFILE={nofile_cap}) failed: {e}"))?;

        // 5. Install seccomp-bpf filters before any worker thread starts.
        apply_seccomp()?;

        Ok(SandboxReport {
            level,
            landlock: landlock_state,
            nofile: Some(nofile_cap),
        })
    }

    fn apply_landlock() -> Result<(SandboxLevel, &'static str), String> {
        let ruleset = Ruleset::default()
            .set_compatibility(CompatLevel::BestEffort)
            .handle_access(AccessFs::from_all(TARGET_ABI))
            .map_err(|e| format!("sandbox: landlock handle_access(fs) failed: {e}"))?
            .handle_access(AccessNet::from_all(TARGET_ABI))
            .map_err(|e| format!("sandbox: landlock handle_access(net) failed: {e}"))?
            .scope(Scope::from_all(TARGET_ABI))
            .map_err(|e| format!("sandbox: landlock scope failed: {e}"))?
            .create()
            .map_err(|e| format!("sandbox: landlock create failed: {e}"))?;

        // No path/port rules are added: every handled filesystem, network, and IPC scope right
        // is denied by default while inherited stdio descriptors keep working.
        let status = ruleset
            .restrict_self()
            .map_err(|e| format!("sandbox: landlock restrict_self failed: {e}"))?;

        match status.ruleset {
            RulesetStatus::FullyEnforced => Ok((SandboxLevel::Full, "fully_enforced")),
            RulesetStatus::PartiallyEnforced => {
                Ok((SandboxLevel::PartialAbi, "partially_enforced"))
            }
            RulesetStatus::NotEnforced => Ok((SandboxLevel::DegradedNoLandlock, "not_enforced")),
        }
    }

    fn apply_seccomp() -> Result<(), String> {
        let arch = target_arch();

        // Stacked filter 1: return ENOSYS for clone3 so glibc falls back to clone(CLONE_THREAD).
        // Returning EPERM instead causes pthread_create to abort without trying clone(2).
        let mut clone3_rules = BTreeMap::new();
        clone3_rules.insert(libc::SYS_clone3, Vec::new());
        let clone3_filter: BpfProgram = SeccompFilter::new(
            clone3_rules,
            SeccompAction::Allow,
            SeccompAction::Errno(u32::try_from(libc::ENOSYS).unwrap_or(38)),
            arch,
        )
        .map_err(|e| format!("sandbox: seccomp clone3 filter build failed: {e}"))?
        .try_into()
        .map_err(|e| format!("sandbox: seccomp clone3 BPF compile failed: {e}"))?;

        // Stacked filter 2: deny list returning EPERM. Because clone3 is absent here, this filter
        // returns Allow for clone3 and lets the ENOSYS filter win deterministically.
        let eperm = u32::try_from(libc::EPERM).unwrap_or(1);
        let deny_rules = build_deny_rules()?;
        let deny_filter: BpfProgram = SeccompFilter::new(
            deny_rules,
            SeccompAction::Allow,
            SeccompAction::Errno(eperm),
            arch,
        )
        .map_err(|e| format!("sandbox: seccomp deny filter build failed: {e}"))?
        .try_into()
        .map_err(|e| format!("sandbox: seccomp deny BPF compile failed: {e}"))?;

        apply_filter_all_threads(&deny_filter)
            .map_err(|e| format!("sandbox: seccomp deny filter apply failed: {e}"))?;
        apply_filter_all_threads(&clone3_filter)
            .map_err(|e| format!("sandbox: seccomp clone3 filter apply failed: {e}"))?;
        Ok(())
    }

    #[cfg(target_arch = "x86_64")]
    const fn target_arch() -> TargetArch {
        TargetArch::x86_64
    }

    #[cfg(target_arch = "aarch64")]
    const fn target_arch() -> TargetArch {
        TargetArch::aarch64
    }

    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    fn target_arch() -> TargetArch {
        compile_error!("unsupported Linux architecture for flash-box seccomp filter");
    }

    fn build_deny_rules() -> Result<BTreeMap<i64, Vec<SeccompRule>>, String> {
        let mut rules: BTreeMap<i64, Vec<SeccompRule>> = BTreeMap::new();
        for &syscall in DENIED_SYSCALLS {
            rules.insert(syscall, Vec::new());
        }

        // Allow clone(2) only when creating a thread in this process (CLONE_THREAD set) and
        // without any namespace creation flags.
        let clone_thread = u64::try_from(libc::CLONE_THREAD).unwrap_or(0x0001_0000);
        let mut clone_deny = Vec::new();
        clone_deny.push(
            SeccompRule::new(vec![
                SeccompCondition::new(
                    0,
                    SeccompCmpArgLen::Qword,
                    SeccompCmpOp::MaskedEq(clone_thread),
                    0,
                )
                .map_err(|e| format!("sandbox: clone thread condition failed: {e}"))?,
            ])
            .map_err(|e| format!("sandbox: clone thread rule failed: {e}"))?,
        );
        for &ns_flag in CLONE_FORBIDDEN_FLAGS {
            clone_deny.push(
                SeccompRule::new(vec![
                    SeccompCondition::new(
                        0,
                        SeccompCmpArgLen::Qword,
                        SeccompCmpOp::MaskedEq(ns_flag),
                        ns_flag,
                    )
                    .map_err(|e| format!("sandbox: clone flag condition failed: {e}"))?,
                ])
                .map_err(|e| format!("sandbox: clone flag rule failed: {e}"))?,
            );
        }
        rules.insert(libc::SYS_clone, clone_deny);
        Ok(rules)
    }

    const CLONE_FORBIDDEN_FLAGS: &[u64] = &[
        0x0002_0000, // CLONE_NEWNS
        0x0200_0000, // CLONE_NEWCGROUP
        0x0400_0000, // CLONE_NEWUTS
        0x0800_0000, // CLONE_NEWIPC
        0x1000_0000, // CLONE_NEWUSER
        0x2000_0000, // CLONE_NEWPID
        0x4000_0000, // CLONE_NEWNET
        0x0000_0080, // CLONE_NEWTIME
    ];

    const DENIED_SYSCALLS: &[i64] = &[
        // Process execution and legacy fork variants (clone/clone3 handled separately).
        libc::SYS_execve,
        libc::SYS_execveat,
        #[cfg(target_arch = "x86_64")]
        libc::SYS_fork,
        #[cfg(target_arch = "x86_64")]
        libc::SYS_vfork,
        // All socket and network operations; helper communicates solely over inherited stdio pipes.
        libc::SYS_socket,
        libc::SYS_socketpair,
        libc::SYS_bind,
        libc::SYS_connect,
        libc::SYS_listen,
        libc::SYS_accept,
        libc::SYS_accept4,
        libc::SYS_sendto,
        libc::SYS_recvfrom,
        libc::SYS_sendmsg,
        libc::SYS_recvmsg,
        libc::SYS_sendmmsg,
        libc::SYS_recvmmsg,
        libc::SYS_getsockopt,
        libc::SYS_setsockopt,
        libc::SYS_getsockname,
        libc::SYS_getpeername,
        libc::SYS_shutdown,
        // Debugging, cross-process memory/fd access, and tracing.
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        libc::SYS_process_madvise,
        libc::SYS_process_mrelease,
        libc::SYS_kcmp,
        libc::SYS_pidfd_open,
        libc::SYS_pidfd_getfd,
        libc::SYS_pidfd_send_signal,
        libc::SYS_userfaultfd,
        libc::SYS_perf_event_open,
        // Cross-process signals (tgkill stays available for self-abort).
        libc::SYS_kill,
        libc::SYS_tkill,
        libc::SYS_rt_sigqueueinfo,
        libc::SYS_rt_tgsigqueueinfo,
        // Mounts, namespaces, chroot, and swap.
        libc::SYS_mount,
        libc::SYS_umount2,
        libc::SYS_mount_setattr,
        libc::SYS_move_mount,
        libc::SYS_open_tree,
        libc::SYS_fsopen,
        libc::SYS_fsconfig,
        libc::SYS_fsmount,
        libc::SYS_fspick,
        libc::SYS_pivot_root,
        libc::SYS_chroot,
        libc::SYS_unshare,
        libc::SYS_setns,
        libc::SYS_swapon,
        libc::SYS_swapoff,
        // Keyring, BPF, and io_uring.
        libc::SYS_add_key,
        libc::SYS_request_key,
        libc::SYS_keyctl,
        libc::SYS_bpf,
        libc::SYS_io_uring_setup,
        libc::SYS_io_uring_enter,
        libc::SYS_io_uring_register,
        // Kernel modules, kexec, reboot, accounting, quotas, and nested Landlock mutations.
        libc::SYS_init_module,
        libc::SYS_finit_module,
        libc::SYS_delete_module,
        libc::SYS_kexec_load,
        libc::SYS_kexec_file_load,
        libc::SYS_reboot,
        libc::SYS_acct,
        libc::SYS_quotactl,
        libc::SYS_quotactl_fd,
        libc::SYS_landlock_create_ruleset,
        libc::SYS_landlock_add_rule,
        libc::SYS_landlock_restrict_self,
        // File-handle bypass and filesystem notification watchers.
        libc::SYS_personality,
        libc::SYS_open_by_handle_at,
        libc::SYS_name_to_handle_at,
        libc::SYS_fanotify_init,
        libc::SYS_fanotify_mark,
        #[cfg(target_arch = "x86_64")]
        libc::SYS_inotify_init,
        libc::SYS_inotify_init1,
        libc::SYS_inotify_add_watch,
        // Credentials, capabilities, host/time state, and console/syslog.
        libc::SYS_setuid,
        libc::SYS_setgid,
        libc::SYS_setreuid,
        libc::SYS_setregid,
        libc::SYS_setresuid,
        libc::SYS_setresgid,
        libc::SYS_setfsuid,
        libc::SYS_setfsgid,
        libc::SYS_setgroups,
        libc::SYS_capset,
        libc::SYS_sethostname,
        libc::SYS_setdomainname,
        libc::SYS_settimeofday,
        libc::SYS_clock_settime,
        libc::SYS_adjtimex,
        libc::SYS_clock_adjtime,
        libc::SYS_syslog,
        libc::SYS_vhangup,
        // SysV IPC and POSIX message queues.
        libc::SYS_shmget,
        libc::SYS_shmat,
        libc::SYS_shmctl,
        libc::SYS_semget,
        libc::SYS_semop,
        libc::SYS_semtimedop,
        libc::SYS_semctl,
        libc::SYS_msgget,
        libc::SYS_msgsnd,
        libc::SYS_msgrcv,
        libc::SYS_msgctl,
        libc::SYS_mq_open,
        libc::SYS_mq_timedsend,
        libc::SYS_mq_timedreceive,
        libc::SYS_mq_notify,
        libc::SYS_mq_getsetattr,
        libc::SYS_mq_unlink,
    ];

    #[cfg(any(test, feature = "test-hooks"))]
    pub(super) fn probe(readable_file: &std::path::Path) -> Result<String, String> {
        use rustix::process::dumpable_behavior;
        use rustix::thread::no_new_privs;

        let file_open_errno = std::fs::File::open(readable_file)
            .err()
            .and_then(|e| e.raw_os_error());
        let socket_errno = std::net::TcpStream::connect("127.0.0.1:9")
            .err()
            .and_then(|e| e.raw_os_error());
        let spawn_errno = std::process::Command::new("/bin/true")
            .status()
            .err()
            .and_then(|e| e.raw_os_error());
        let thread_ok = std::thread::spawn(|| 42u32)
            .join()
            .is_ok_and(|val| val == 42);
        let nnp = no_new_privs().map_err(|e| format!("probe no_new_privs failed: {e}"))?;
        let dumpable = dumpable_behavior().map_err(|e| format!("probe dumpable failed: {e}"))?;
        let core = getrlimit(Resource::Core).current;
        let nofile = getrlimit(Resource::Nofile).current;

        let payload = serde_json::json!({
            "file_open_errno": file_open_errno,
            "socket_errno": socket_errno,
            "spawn_errno": spawn_errno,
            "thread_ok": thread_ok,
            "no_new_privs": nnp,
            "not_dumpable": dumpable == DumpableBehavior::NotDumpable,
            "core_limit": core,
            "nofile_limit": nofile,
        });
        serde_json::to_string(&payload).map_err(|e| format!("probe encode failed: {e}"))
    }
}
