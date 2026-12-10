import AppKit
import Darwin
import Foundation

/// Low-level process identity check and signal delivery; faked in logic tests.
public protocol ProcessSignals: AnyObject, Sendable {
    var currentPID: pid_t { get }
    func startTimeUs(for pid: pid_t) -> UInt64?
    func sendSignal(_ signal: Int32, to pid: pid_t) -> Int32
}

/// Live `ProcessSignals` backed by `libproc` and `kill(2)`.
public final class SystemProcessSignals: ProcessSignals {
    public init() {}

    public var currentPID: pid_t { getpid() }

    public func startTimeUs(for pid: pid_t) -> UInt64? {
        LibprocProcessTable.startTimeUs(for: pid)
    }

    public func sendSignal(_ signal: Int32, to pid: pid_t) -> Int32 {
        if Darwin.kill(pid, signal) == 0 { return 0 }
        return errno
    }
}

/// Outcome of one end-process attempt.
public enum ProcessEndOutcome: Equatable, Sendable {
    case ok
    case gone
    case eperm
    case failed(Int32)
}

/// Ends a running process identified by `"<pid>.<start_us>"`; replaced by `RecordingProcessEnder`
/// under `--system-runner record`.
@MainActor
public protocol ProcessEnding: AnyObject {
    func end(
        identity: String,
        name: String,
        force: Bool,
        done: @escaping @MainActor (_ statusText: String?, _ shouldReload: Bool) -> Void
    )
}

/// Ends a process cleanly (app `terminate()` or `SIGTERM`) or forcefully (`forceTerminate()` or
/// `SIGKILL`) after verifying pid range and start-time identity, then waits up to `endWaitTimeout`
/// before triggering a list reload.
@MainActor
public final class ProcessEnder: ProcessEnding {
    /// A SIGTERM handler that saves state takes a moment; reloading at once would flicker the row.
    public static let endWaitTimeout: Duration = .seconds(2)
    /// Polling cadence while waiting for the process to exit after a signal or terminate.
    public static let endPollInterval: Duration = .milliseconds(100)

    private let signals: ProcessSignals
    private let runningApps: RunningApps
    private let appActions: AppActionPerformer
    private let scheduler: Scheduler
    private let log: LogSink

    public init(
        signals: ProcessSignals,
        runningApps: RunningApps,
        appActions: AppActionPerformer,
        scheduler: Scheduler,
        log: LogSink
    ) {
        self.signals = signals
        self.runningApps = runningApps
        self.appActions = appActions
        self.scheduler = scheduler
        self.log = log
    }

    public static func parseIdentity(_ identity: String) -> (pid: pid_t, startUs: UInt64)? {
        let parts = identity.split(separator: ".", maxSplits: 1, omittingEmptySubsequences: false)
        guard parts.count == 2,
            let rawPid = Int64(parts[0]),
            rawPid >= 2,
            rawPid <= Int64(Int32.max),
            let startUs = UInt64(parts[1])
        else { return nil }
        return (pid_t(rawPid), startUs)
    }

    public func end(
        identity: String,
        name: String,
        force: Bool,
        done: @escaping @MainActor (_ statusText: String?, _ shouldReload: Bool) -> Void
    ) {
        guard let parsed = Self.parseIdentity(identity), parsed.pid != signals.currentPID else {
            done("Could not end \(name)", false)
            return
        }
        guard let currentStart = signals.startTimeUs(for: parsed.pid), currentStart == parsed.startUs else {
            log.write(.info, "process_end via=signal kind=\(force ? "force" : "quit") result=gone")
            done("\(name) has already ended", true)
            return
        }

        if let app = runningApps.instance(for: parsed.pid), app.isRegular {
            let sent =
                force
                ? appActions.forceQuitInstance(app)
                : appActions.quitInstance(app)
            if !sent {
                log.write(.info, "process_end via=app kind=\(force ? "force" : "quit") result=gone")
                done("\(name) has already ended", true)
                return
            }
            log.write(.info, "process_end via=app kind=\(force ? "force" : "quit") result=ok")
            waitForExit(pid: parsed.pid, startUs: parsed.startUs, remaining: Self.endWaitTimeout) {
                done(nil, true)
            }
            return
        }

        let err = signals.sendSignal(force ? SIGKILL : SIGTERM, to: parsed.pid)
        let kindWord = force ? "force" : "quit"
        switch err {
        case 0:
            log.write(.info, "process_end via=signal kind=\(kindWord) result=ok")
            waitForExit(pid: parsed.pid, startUs: parsed.startUs, remaining: Self.endWaitTimeout) {
                done(nil, true)
            }
        case ESRCH:
            log.write(.info, "process_end via=signal kind=\(kindWord) result=gone")
            done("\(name) has already ended", true)
        case EPERM:
            log.write(.info, "process_end via=signal kind=\(kindWord) result=eperm")
            done("You can't end \(name)", false)
        default:
            log.write(.info, "process_end via=signal kind=\(kindWord) result=errno=\(err)")
            done("Could not end \(name)", false)
        }
    }

    private func waitForExit(
        pid: pid_t,
        startUs: UInt64,
        remaining: Duration,
        onDone: @escaping @MainActor () -> Void
    ) {
        if signals.startTimeUs(for: pid) != startUs || remaining <= .zero {
            onDone()
            return
        }
        let step = min(Self.endPollInterval, remaining)
        // Retain self while polling so callers that drop their reference after invoking `end`
        // still receive their completion callback.
        scheduler.schedule(after: step) {
            self.waitForExit(pid: pid, startUs: startUs, remaining: remaining - step, onDone: onDone)
        }
    }
}

/// Records `process_end via=<signal|app> kind=<quit|force> pid=<n>` to the timing file without
/// signalling or terminating any process.
@MainActor
public final class RecordingProcessEnder: ProcessEnding {
    private let runningApps: RunningApps
    private let probe: TimingProbe

    public init(runningApps: RunningApps, probe: TimingProbe) {
        self.runningApps = runningApps
        self.probe = probe
    }

    public func end(
        identity: String,
        name: String,
        force: Bool,
        done: @escaping @MainActor (_ statusText: String?, _ shouldReload: Bool) -> Void
    ) {
        guard let parsed = ProcessEnder.parseIdentity(identity) else {
            done("Could not end \(name)", false)
            return
        }
        let via = (runningApps.instance(for: parsed.pid)?.isRegular == true) ? "app" : "signal"
        let kind = force ? "force" : "quit"
        probe.write("process_end via=\(via) kind=\(kind) pid=\(parsed.pid)")
        done(nil, false)
    }
}
