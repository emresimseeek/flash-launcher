import Carbon
import CoreServices
import Foundation

/// Mapped result of an Automation consent check or prompt.
public enum ConsentState: Equatable, Sendable {
    case allowed
    case notAsked
    case denied
    case notRunning
    case noAnswer
    case failed(Int32)

    public init(status: Int32) {
        switch status {
        case 0: self = .allowed
        case Int32(errAEEventWouldRequireUserConsent): self = .notAsked
        case Int32(errAEEventNotPermitted): self = .denied
        case Int32(procNotFound): self = .notRunning
        default: self = .failed(status)
        }
    }

    /// Value written into the launch-time `automation ...` probe line.
    public var probeToken: String {
        switch self {
        case .allowed: return "0"
        case .notAsked: return "\(Int32(errAEEventWouldRequireUserConsent))"
        case .denied: return "\(Int32(errAEEventNotPermitted))"
        case .notRunning: return "\(Int32(procNotFound))"
        case .noAnswer: return "none"
        case .failed(let code): return "\(code)"
        }
    }

    /// Stable lowercase token for logs and timing lines (never contains target names).
    public var logName: String {
        switch self {
        case .allowed: return "allowed"
        case .notAsked: return "not_asked"
        case .denied: return "denied"
        case .notRunning: return "not_running"
        case .noAnswer: return "no_answer"
        case .failed: return "failed"
        }
    }
}

/// One completed consent read or ask, with its wall-clock duration in milliseconds.
public struct ConsentReading: Equatable, Sendable {
    public var state: ConsentState
    public var durationMilliseconds: Int

    public init(state: ConsentState, durationMilliseconds: Int) {
        self.state = state
        self.durationMilliseconds = durationMilliseconds
    }
}

/// Timing-mode override for `--automation-override`; answers without calling macOS.
public enum AutomationOverride: String, Equatable, Sendable {
    case allowed
    case notAsked = "not_asked"
    case denied

    public var state: ConsentState {
        switch self {
        case .allowed: return .allowed
        case .notAsked: return .notAsked
        case .denied: return .denied
        }
    }
}

/// Reads and asks for macOS Automation consent off the main thread, with deadlines and
/// single-flight deduplication per (target, event, ask) key so a hung system call never stalls
/// other targets or spawns duplicate blocked threads.
@MainActor
public final class ConsentReader {
    /// Local consent reads normally complete in milliseconds; 2 s bounds how long Settings > App
    /// Actions shows "Checking..." if macOS fails to answer.
    public static let consentReadDeadline: Duration = .seconds(2)
    /// Prompting asks are user-paced while the system dialog is on screen; 120 s only prevents a
    /// row from staying stuck on "Waiting for macOS..." if the call never returns.
    public static let consentAskDeadline: Duration = .seconds(120)

    private struct CallKey: Hashable {
        var target: AppleEventTarget
        var eventClass: AEEventClass
        var eventID: AEEventID
        var ask: Bool
    }

    private enum Flight {
        case inFlight(
            startedAt: UInt64,
            timer: (any ScheduledWork)?,
            waiters: [@MainActor (ConsentReading) -> Void]
        )
        case abandoned
    }

    private let platform: AppleEventPlatform
    private let scheduler: Scheduler
    private let log: LogSink
    private let override: AutomationOverride?
    /// Concurrent queue so a hung consent call for one target never blocks reads for another.
    private let queue = DispatchQueue(label: "flash.automation", qos: .utility, attributes: .concurrent)
    private var flights: [CallKey: Flight] = [:]
    public private(set) var lateAnswerCount = 0

    public init(
        platform: AppleEventPlatform, scheduler: Scheduler, log: LogSink,
        override: AutomationOverride? = nil
    ) {
        self.platform = platform
        self.scheduler = scheduler
        self.log = log
        self.override = override
    }

    /// Reads consent without prompting.
    public func read(_ request: AppleEventRequest, done: @escaping @MainActor (ConsentReading) -> Void) {
        perform(request, ask: false, deadline: Self.consentReadDeadline, done: done)
    }

    /// Asks macOS for consent, showing the system dialog if not yet decided.
    public func ask(_ request: AppleEventRequest, done: @escaping @MainActor (ConsentReading) -> Void) {
        perform(request, ask: true, deadline: Self.consentAskDeadline, done: done)
    }

    /// Reads every probe-line event without prompting and formats the launch `automation ...` line.
    public func probeLine(done: @escaping @MainActor (String) -> Void) {
        let features = AutomationTarget.probeFeatures
        guard !features.isEmpty else {
            done("automation")
            return
        }
        var results = [String?](repeating: nil, count: features.count)
        var remaining = features.count
        for (index, feature) in features.enumerated() {
            read(feature.request) { reading in
                results[index] = "\(feature.eventName)=\(reading.state.probeToken)"
                remaining -= 1
                if remaining == 0 {
                    let tokens = results.compactMap { $0 }.joined(separator: " ")
                    done("automation \(tokens)")
                }
            }
        }
    }

    private func perform(
        _ request: AppleEventRequest, ask: Bool, deadline: Duration,
        done: @escaping @MainActor (ConsentReading) -> Void
    ) {
        if let override {
            let reading = ConsentReading(state: override.state, durationMilliseconds: 0)
            log.write(.info, "automation read state=\(reading.state.logName) ms=0")
            done(reading)
            return
        }
        if let bundleID = request.target.bundleID, !platform.isRunning(bundleID: bundleID) {
            let reading = ConsentReading(state: .notRunning, durationMilliseconds: 0)
            log.write(.info, "automation read state=\(reading.state.logName) ms=0")
            done(reading)
            return
        }
        let key = CallKey(
            target: request.target, eventClass: request.eventClass, eventID: request.eventID, ask: ask)
        if let existing = flights[key] {
            switch existing {
            case .inFlight(let startedAt, let timer, var waiters):
                waiters.append(done)
                flights[key] = .inFlight(startedAt: startedAt, timer: timer, waiters: waiters)
            case .abandoned:
                let reading = ConsentReading(state: .noAnswer, durationMilliseconds: 0)
                log.write(.info, "automation read state=\(reading.state.logName) ms=0")
                done(reading)
            }
            return
        }

        let startedAt = uptimeNanoseconds()
        let timer = scheduler.schedule(after: deadline) { [weak self] in
            self?.finishTimedOut(key: key)
        }
        flights[key] = .inFlight(startedAt: startedAt, timer: timer, waiters: [done])

        let platform = self.platform
        queue.async { [weak self] in
            let status = platform.automationPermission(request, askUserIfNeeded: ask)
            Task { @MainActor [weak self] in
                self?.finishAnswered(key: key, status: status)
            }
        }
    }

    private func finishTimedOut(key: CallKey) {
        guard case .inFlight(let startedAt, _, let waiters) = flights[key] else { return }
        flights[key] = .abandoned
        let elapsed = Int((uptimeNanoseconds() - startedAt) / 1_000_000)
        let reading = ConsentReading(state: .noAnswer, durationMilliseconds: elapsed)
        log.write(.info, "automation read state=\(reading.state.logName) ms=\(elapsed)")
        for waiter in waiters {
            waiter(reading)
        }
    }

    private func finishAnswered(key: CallKey, status: Int32) {
        guard let flight = flights.removeValue(forKey: key) else { return }
        switch flight {
        case .inFlight(let startedAt, let timer, let waiters):
            timer?.cancel()
            let elapsed = Int((uptimeNanoseconds() - startedAt) / 1_000_000)
            let reading = ConsentReading(state: ConsentState(status: status), durationMilliseconds: elapsed)
            log.write(.info, "automation read state=\(reading.state.logName) ms=\(elapsed)")
            for waiter in waiters {
                waiter(reading)
            }
        case .abandoned:
            lateAnswerCount += 1
            log.write(.info, "automation late answers=\(lateAnswerCount)")
        }
    }
}
