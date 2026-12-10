import Carbon
import CoreServices
import Foundation

/// Outcome of sending an Apple event through `AppleEventChannel`.
public enum SendOutcome: Equatable, Sendable {
    case sent(AppleEventReply)
    case denied
    case notRunning
    case didNotStart
    case failed(Int32)
}

/// Sends Apple events on a serial utility queue, enforcing the running-app check and hidden
/// background launch policy so Flash never activates or opens a windowed app unexpectedly.
@MainActor
public final class AppleEventChannel {
    /// Bounds a cold hidden launch (System Events or Notes) on a busy Mac so the action fails
    /// cleanly instead of staying pending indefinitely.
    public static let hiddenStartDeadline: Duration = .seconds(10)

    private let platform: AppleEventPlatform
    private let scheduler: Scheduler
    private let systemQueue = DispatchQueue(label: "flash.system.events", qos: .utility)
    // Dedicated serial queue for object reads so a first-use consent dialog never blocks
    // Sleep, Eject All, or other system commands on `flash.system.events`.
    private let appObjectsQueue = DispatchQueue(label: "flash.appobjects", qos: .utility)
    // Dedicated serial queue for Apple Notes so multi-event reads never stall system commands while
    // preserving strict per-event ordering for Notes reads and mutations.
    private let notesQueue = DispatchQueue(label: "flash.automation.notes", qos: .utility)

    public init(platform: AppleEventPlatform, scheduler: Scheduler) {
        self.platform = platform
        self.scheduler = scheduler
    }

    /// Whether at least one process with `bundleID` is currently running.
    public func isRunning(bundleID: String) -> Bool {
        platform.isRunning(bundleID: bundleID)
    }

    /// Sends `request`. If the target is a stopped bundle app, it is started hidden only when
    /// `startsWithoutWindow` is true; otherwise `.notRunning` is returned without sending.
    public func send(
        _ request: AppleEventRequest,
        startsWithoutWindow: Bool = false,
        hides: Bool = false,
        addsToRecentItems: Bool = true,
        done: @escaping @MainActor (SendOutcome) -> Void
    ) {
        if let bundleID = request.target.bundleID, !platform.isRunning(bundleID: bundleID) {
            guard startsWithoutWindow else {
                done(.notRunning)
                return
            }
            startHiddenIfNeeded(bundleID: bundleID, hides: hides, addsToRecentItems: addsToRecentItems) {
                [weak self] started in
                guard let self, started else {
                    done(.didNotStart)
                    return
                }
                self.dispatchSend(request, afterStart: true, done: done)
            }
            return
        }
        dispatchSend(request, afterStart: false, done: done)
    }

    /// Starts a target hidden if it is not already running, bounded by `hiddenStartDeadline`.
    public func startHiddenIfNeeded(
        bundleID: String,
        hides: Bool = false,
        addsToRecentItems: Bool = true,
        done: @escaping @MainActor (Bool) -> Void
    ) {
        if platform.isRunning(bundleID: bundleID) {
            done(true)
            return
        }
        var settled = false
        let timer = scheduler.schedule(after: Self.hiddenStartDeadline) {
            guard !settled else { return }
            settled = true
            done(false)
        }
        platform.startHidden(bundleID: bundleID, hides: hides, addsToRecentItems: addsToRecentItems) { started in
            guard !settled else { return }
            settled = true
            timer.cancel()
            done(started)
        }
    }

    private func dispatchSend(
        _ request: AppleEventRequest, afterStart: Bool, done: @escaping @MainActor (SendOutcome) -> Void
    ) {
        let platform = self.platform
        let targetQueue: DispatchQueue =
            switch request.queue {
            case .system: systemQueue
            case .appObjects: appObjectsQueue
            case .notes: notesQueue
            }
        targetQueue.async {
            let reply = platform.send(request)
            Task { @MainActor in
                switch reply.status {
                case 0:
                    done(.sent(reply))
                case Int32(errAEEventNotPermitted):
                    done(.denied)
                case Int32(procNotFound), Int32(connectionInvalid):
                    // A freshly launched agent may not yet accept Apple events when openApplication
                    // returns; report a clear start failure instead of a bare OSStatus.
                    done(afterStart ? .didNotStart : .failed(reply.status))
                default:
                    done(.failed(reply.status))
                }
            }
        }
    }
}
