//! How hard folder walks and the indexer work: the thread's quality-of-service class and its
//! policy for cloud files that are not downloaded.
//!
//! A walk that is given a [`Pace`] runs every thread that reads folders at its priority and checks
//! for a change once per folder, so a change reaches a running scan at the next folder each thread
//! takes. A walk without one never touches its threads, so benches and tests keep the thread they
//! were started on.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

/// How hard the file index works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Priority {
    /// Utility class and the walk's usual threads.
    #[default]
    Normal,
    /// Background class and one walking thread.
    Low,
}

/// What one walking thread had applied when it read a folder; recorded only while a test asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadSeen {
    /// Its quality-of-service class as `qos_class_self` reports it, or 0 where the OS has none.
    pub class: u32,
    /// Its dataless-file policy as `getiopolicy_np` reports it at thread scope, or -1.
    pub dataless: i32,
    /// True for a helper thread, false for the thread that called the walk.
    pub is_helper: bool,
}

/// The priority the indexer and its walks follow, shared so a change is seen while a walk runs.
#[derive(Debug, Default)]
pub struct Pace {
    is_low: AtomicBool,
    // A thread policy call that failed, by kind; the core logs each kind once, since this crate
    // has no logging.
    qos_failures: AtomicU64,
    dataless_failures: AtomicU64,
    recording: AtomicBool,
    seen: Mutex<Vec<ThreadSeen>>,
}

impl Pace {
    /// A pace at `priority`.
    #[must_use]
    pub fn new(priority: Priority) -> Pace {
        let pace = Pace::default();
        pace.set(priority);
        pace
    }

    /// The current priority.
    #[must_use]
    pub fn get(&self) -> Priority {
        if self.is_low.load(Ordering::Relaxed) {
            Priority::Low
        } else {
            Priority::Normal
        }
    }

    /// Changes the priority; running walks take it at their next folder.
    pub fn set(&self, priority: Priority) {
        self.is_low
            .store(priority == Priority::Low, Ordering::Relaxed);
    }

    /// Applies `priority` and the no-download policy to the calling thread, counting failures.
    pub fn apply_to_current_thread(&self, priority: Priority) {
        let (qos, dataless) = apply_to_current_thread(priority);
        if !qos {
            self.qos_failures.fetch_add(1, Ordering::Relaxed);
        }
        if !dataless {
            self.dataless_failures.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Failed priority calls and failed dataless-policy calls so far.
    #[must_use]
    pub fn failures(&self) -> (u64, u64) {
        (
            self.qos_failures.load(Ordering::Relaxed),
            self.dataless_failures.load(Ordering::Relaxed),
        )
    }

    /// Starts or stops recording what each walking thread had applied (tests only read it).
    #[doc(hidden)]
    pub fn record(&self, on: bool) {
        self.recording.store(on, Ordering::Relaxed);
    }

    /// What the walking threads had applied, one entry per folder read while recording.
    #[doc(hidden)]
    #[must_use]
    pub fn seen(&self) -> Vec<ThreadSeen> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn note(&self, is_helper: bool) {
        if self.recording.load(Ordering::Relaxed) {
            self.seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(ThreadSeen {
                    class: current_thread_class(),
                    dataless: current_thread_dataless(),
                    is_helper,
                });
        }
    }
}

/// `QOS_CLASS_UTILITY` from `sys/qos.h`.
pub const QOS_CLASS_UTILITY: u32 = 0x11;
/// `QOS_CLASS_BACKGROUND` from `sys/qos.h`.
pub const QOS_CLASS_BACKGROUND: u32 = 0x09;
/// `IOPOL_MATERIALIZE_DATALESS_FILES_OFF` from `sys/resource.h`.
pub const DATALESS_OFF: i32 = 1;

#[cfg(target_os = "macos")]
mod sys {
    // `sys/resource.h`: the I/O type, the thread scope and the "never download" value.
    pub(super) const IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES: i32 = 3;
    pub(super) const IOPOL_SCOPE_THREAD: i32 = 1;

    // Declared here rather than through the libc crate: three calls do not justify a dependency.
    unsafe extern "C" {
        pub(super) fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
        pub(super) fn qos_class_self() -> u32;
        pub(super) fn setiopolicy_np(iotype: i32, scope: i32, policy: i32) -> i32;
        pub(super) fn getiopolicy_np(iotype: i32, scope: i32) -> i32;
    }
}

/// Sets the calling thread's quality-of-service class for `priority` and turns off downloading of cloud files
/// it reads. Returns whether each call succeeded.
#[cfg(target_os = "macos")]
#[must_use]
pub fn apply_to_current_thread(priority: Priority) -> (bool, bool) {
    let class = match priority {
        Priority::Normal => QOS_CLASS_UTILITY,
        Priority::Low => QOS_CLASS_BACKGROUND,
    };
    // SAFETY: no pointers; the call changes only the calling thread's requested class.
    let qos = unsafe { sys::pthread_set_qos_class_self_np(class, 0) } == 0;
    // SAFETY: no pointers; thread scope changes only the calling thread's policy. Reading a folder
    // of a cloud drive must never start its download, and listing names needs no data.
    let dataless = unsafe {
        sys::setiopolicy_np(
            sys::IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
            sys::IOPOL_SCOPE_THREAD,
            DATALESS_OFF,
        )
    } == 0;
    (qos, dataless)
}

/// Windows threads keep their priority until the Windows app adopts its own scheduling calls;
/// the walk's thread count still follows the priority there.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn apply_to_current_thread(priority: Priority) -> (bool, bool) {
    let _ = priority;
    (true, true)
}

/// The calling thread's requested quality-of-service class, or 0 where the OS has none.
#[must_use]
pub fn current_thread_class() -> u32 {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: no arguments; it reads the calling thread's own class.
        unsafe { sys::qos_class_self() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        0
    }
}

#[cfg(target_os = "macos")]
struct RestoreDatalessPolicy(i32);

#[cfg(target_os = "macos")]
impl Drop for RestoreDatalessPolicy {
    fn drop(&mut self) {
        if self.0 >= 0 {
            // SAFETY: restores the calling thread's prior policy value read by `getiopolicy_np`.
            unsafe {
                sys::setiopolicy_np(
                    sys::IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                    sys::IOPOL_SCOPE_THREAD,
                    self.0,
                );
            }
        }
    }
}

/// Runs `f` with cloud-file materialization disabled on the calling thread (`IOPOL_MATERIALIZE_DATALESS_FILES_OFF`),
/// restoring the prior policy on exit.
pub fn with_materialization_off<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: no pointers; queries and temporarily restricts the calling thread's dataless policy.
        let prev = unsafe {
            sys::getiopolicy_np(
                sys::IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                sys::IOPOL_SCOPE_THREAD,
            )
        };
        let _guard = RestoreDatalessPolicy(prev);
        // SAFETY: valid constant policy for the current thread.
        unsafe {
            sys::setiopolicy_np(
                sys::IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                sys::IOPOL_SCOPE_THREAD,
                DATALESS_OFF,
            );
        }
        f()
    }
    #[cfg(not(target_os = "macos"))]
    {
        f()
    }
}

/// The calling thread's dataless-file policy at thread scope, or -1 where the OS has none.
#[must_use]
pub fn current_thread_dataless() -> i32 {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: no pointers; it reads the calling thread's own policy.
        unsafe {
            sys::getiopolicy_np(
                sys::IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                sys::IOPOL_SCOPE_THREAD,
            )
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        -1
    }
}
