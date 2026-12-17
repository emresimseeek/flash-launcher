import Darwin
import Foundation

/// Thread-safe handle for cancelling a worktree terminal process group without PID-reuse races.
final class SparksTerminalHandle: @unchecked Sendable {
    private let lock = NSLock()
    private var pid: pid_t?
    private var cancelled = false
    private var timedOut = false

    /// Attaches a newly spawned process group leader (`pgid == pid`).
    /// Returns `false` if cancellation already occurred before attach.
    func attach(_ childPid: pid_t) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if cancelled {
            return false
        }
        pid = childPid
        return true
    }

    /// Terminates the entire child process group (`SIGTERM`, escalating to `SIGKILL` after a short grace).
    func cancel(timedOut: Bool = false) {
        let targetPid: pid_t?
        lock.lock()
        cancelled = true
        if timedOut { self.timedOut = true }
        targetPid = pid
        lock.unlock()

        guard let targetPid, targetPid > 0 else { return }
        _ = Darwin.kill(-targetPid, SIGTERM)
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + .milliseconds(200)) { [weak self] in
            guard let self else { return }
            self.lock.lock()
            let stillActive = self.pid == targetPid
            self.lock.unlock()
            if stillActive {
                _ = Darwin.kill(-targetPid, SIGKILL)
            }
        }
    }

    var wasTimedOut: Bool {
        lock.lock()
        defer { lock.unlock() }
        return timedOut
    }

    /// Marks the process as reaped so delayed `SIGKILL` escalation can never target a recycled PID.
    func markReaped(_ childPid: pid_t) {
        lock.lock()
        if pid == childPid {
            pid = nil
        }
        lock.unlock()
    }
}

/// Runs a single bounded `/bin/zsh -lc <command>` inside its own POSIX process group on a GCD
/// background queue so blocking pipe I/O never occupies Swift's cooperative thread pool and
/// cancel/timeout reliably terminates the entire descendant process tree.
enum SparksTerminalRunner {
    static func run(
        command: String,
        cwd: String,
        maxBytes: Int,
        chunkBytes: Int,
        handle: SparksTerminalHandle,
        completion: @escaping @Sendable (String) -> Void
    ) {
        DispatchQueue.global(qos: .userInitiated).async {
            let output = executeSync(
                command: command,
                cwd: cwd,
                maxBytes: maxBytes,
                chunkBytes: chunkBytes,
                handle: handle
            )
            completion(output)
        }
    }

    private static func executeSync(
        command: String,
        cwd: String,
        maxBytes: Int,
        chunkBytes: Int,
        handle: SparksTerminalHandle
    ) -> String {
        var pipeFds: [Int32] = [-1, -1]
        guard Darwin.pipe(&pipeFds) == 0 else {
            return "[failed to launch command]\n"
        }
        let readFd = pipeFds[0]
        let writeFd = pipeFds[1]
        _ = Darwin.fcntl(readFd, F_SETFD, FD_CLOEXEC)
        _ = Darwin.fcntl(writeFd, F_SETFD, FD_CLOEXEC)

        let devNullFd = Darwin.open("/dev/null", O_RDONLY | O_CLOEXEC)
        guard devNullFd >= 0 else {
            _ = Darwin.close(readFd)
            _ = Darwin.close(writeFd)
            return "[failed to launch command]\n"
        }

        var fileActions: posix_spawn_file_actions_t?
        guard posix_spawn_file_actions_init(&fileActions) == 0 else {
            _ = Darwin.close(devNullFd)
            _ = Darwin.close(readFd)
            _ = Darwin.close(writeFd)
            return "[failed to launch command]\n"
        }
        defer { posix_spawn_file_actions_destroy(&fileActions) }

        posix_spawn_file_actions_adddup2(&fileActions, devNullFd, STDIN_FILENO)
        posix_spawn_file_actions_adddup2(&fileActions, writeFd, STDOUT_FILENO)
        posix_spawn_file_actions_adddup2(&fileActions, writeFd, STDERR_FILENO)
        posix_spawn_file_actions_addchdir_np(&fileActions, cwd)

        var attr: posix_spawnattr_t?
        guard posix_spawnattr_init(&attr) == 0 else {
            _ = Darwin.close(devNullFd)
            _ = Darwin.close(readFd)
            _ = Darwin.close(writeFd)
            return "[failed to launch command]\n"
        }
        defer { posix_spawnattr_destroy(&attr) }

        let flags = Int16(POSIX_SPAWN_SETPGROUP | POSIX_SPAWN_CLOEXEC_DEFAULT)
        posix_spawnattr_setflags(&attr, flags)
        posix_spawnattr_setpgroup(&attr, 0)

        let argvStrings = ["/bin/zsh", "-lc", command]
        var cArgv: [UnsafeMutablePointer<CChar>?] = argvStrings.map { strdup($0) } + [nil]
        defer {
            for p in cArgv {
                if let p { free(p) }
            }
        }

        let envStrings = ProcessInfo.processInfo.environment.map { "\($0.key)=\($0.value)" }
        var cEnvp: [UnsafeMutablePointer<CChar>?] = envStrings.map { strdup($0) } + [nil]
        defer {
            for p in cEnvp {
                if let p { free(p) }
            }
        }

        var childPid: pid_t = 0
        let spawnErr = posix_spawn(&childPid, "/bin/zsh", &fileActions, &attr, &cArgv, &cEnvp)
        _ = Darwin.close(devNullFd)
        _ = Darwin.close(writeFd)

        guard spawnErr == 0, childPid > 0 else {
            _ = Darwin.close(readFd)
            return "[failed to launch command]\n"
        }

        guard handle.attach(childPid) else {
            // Close read end BEFORE waiting so a cancelled child writing to the pipe cannot deadlock.
            _ = Darwin.close(readFd)
            _ = Darwin.kill(-childPid, SIGTERM)
            _ = Darwin.kill(-childPid, SIGKILL)
            reap(childPid)
            return ""
        }

        var buffer = Data()
        var truncated = false
        var chunk = [UInt8](repeating: 0, count: max(chunkBytes, 1))
        while true {
            let n = chunk.withUnsafeMutableBytes { ptr in
                Darwin.read(readFd, ptr.baseAddress, ptr.count)
            }
            if n < 0 {
                if errno == EINTR { continue }
                break
            }
            if n == 0 { break }
            if buffer.count < maxBytes {
                let remaining = maxBytes - buffer.count
                let take = min(n, remaining)
                buffer.append(contentsOf: chunk[0..<take])
                if n > remaining { truncated = true }
            } else {
                truncated = true
            }
        }
        _ = Darwin.close(readFd)
        reap(childPid)
        handle.markReaped(childPid)

        var output = String(decoding: buffer, as: UTF8.self)
        if truncated {
            output += "\n[output truncated at 64 KiB]\n"
        }
        if handle.wasTimedOut {
            output += "\n[command timed out]\n"
        }
        return output
    }

    private static func reap(_ pid: pid_t) {
        var status: Int32 = 0
        while Darwin.waitpid(pid, &status, 0) < 0 {
            if errno == EINTR { continue }
            break
        }
    }
}
