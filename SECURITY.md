# Security Policy

## Supported versions

Security fixes are applied to the `main` branch and included in the next release.

## Reporting a vulnerability

Please do not open a public GitHub issue for security vulnerabilities.

Instead, use GitHub's private vulnerability reporting on this repository ("Security" tab -> "Report a vulnerability").
If you cannot use it, email security@flashlauncher.app.

Please include as much of the following as you can:

- A clear description of the issue and potential impact
- Steps to reproduce or a minimal proof of concept
- Affected components (for example `core/`, `apps/mac/`, `apps/windows/`, or `sdk/`)
- Any suggested mitigation or fix, if you have one

## Response process

- We aim to acknowledge reports within 72 hours.
- Once confirmed, we will work on a fix and coordinate disclosure timing with you before publishing an advisory.

## Sandboxed plugin helper containment (`flash-box`)

WebAssembly box plugins run inside the `flash-box` helper process with Wasmtime's `SumMemoryLimiter`,
epoch CPU watchdog, and an allowlisted WASI 0.2 subset. Underneath Wasmtime, OS containment is:

- **macOS:** App Sandbox applied by the helper's code signature.
- **Windows:** Job Object with kill-on-close, single active process limit, committed memory limit,
  and UI restrictions.
- **Linux:** self-confinement installed inside `flash-box` for both `compile` and `run` before
  reading untrusted input or starting threads: `RLIMIT_CORE = 0`, `PR_SET_DUMPABLE = 0`,
  `PR_SET_NO_NEW_PRIVS = 1`, Landlock targeting the newest ABI supported by the kernel (denying all
  filesystem access, TCP/UDP bind/connect, pathname and abstract Unix sockets, and cross-domain
  signals), `RLIMIT_NOFILE` capped at 32, and two stacked seccomp-bpf filters (`clone3` returns
  `ENOSYS` so glibc falls back to `clone(CLONE_THREAD)` for helper threads; a deny list returns
  `EPERM` for process creation, `exec*`, sockets, `ptrace`, cross-process memory/fd and signal
  calls, mounts, namespaces, keyring, BPF, `io_uring`, kernel modules, SysV/POSIX IPC, and
  privilege/clock mutations). `flash-box` emits one `flash-box-sandbox:` status line on stderr so
  `flash-plugin-host` distinguishes full Landlock enforcement, partial ABI enforcement, and older
  kernels without Landlock (`degraded_no_landlock`). Any unexpected failure of a supported rule
  exits non-zero instead of continuing unconfined. `RLIMIT_AS` is not set because Wasmtime reserves
  large unbacked virtual address ranges (4 GiB plus guard pages per linear memory on 64-bit);
  memory is bounded by `SumMemoryLimiter`, instance/table limits, bounded stdio buffers, and
  optional external cgroup v2 `memory.max` limits. `RLIMIT_NPROC` is not set because it is
  per-UID and counts threads across the user session; seccomp enforces the no-new-process policy.
