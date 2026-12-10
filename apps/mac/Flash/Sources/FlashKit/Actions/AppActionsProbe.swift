import AppKit
import Carbon
import Foundation

/// Timing-mode probe of app actions on one caller-owned process id, never on a bundle id.
@MainActor
enum AppActionsProbe {
    /// Hiding is a window-server change that needs no reply from the app, so a longer wait would
    /// only hide a failure.
    private static let hideDeadline: Duration = .seconds(2)
    /// An unmodified document quits without asking, so only a prompt or a hung app takes longer.
    private static let terminateDeadline: Duration = .seconds(5)
    /// A forced end does not wait for the app to reply.
    private static let forceQuitDeadline: Duration = .seconds(2)
    /// Polling cadence for `isHidden` and `isTerminated` during the probe.
    private static let pollInterval: Duration = .milliseconds(50)

    /// Probes non-prompting TextEdit quit automation permission, hide, unhide and quit/force-quit
    /// on `pid`, writes one `probe app_actions ...` line, and invokes `done`.
    static func run(
        pid: pid_t,
        force: Bool,
        platform: AppleEventPlatform,
        probe: TimingProbe,
        done: @escaping @MainActor () -> Void
    ) {
        let quitRequest = AppleEventRequest(
            eventClass: AEEventClass(kCoreEventClass),
            eventID: AEEventID(kAEQuitApplication),
            target: .bundle("com.apple.TextEdit"),
            waitsForReply: false)
        Task.detached(priority: .utility) {
            let automation = platform.automationPermission(quitRequest, askUserIfNeeded: false)
            await perform(pid: pid, force: force, automation: automation, probe: probe, done: done)
        }
    }

    private static func perform(
        pid: pid_t,
        force: Bool,
        automation: Int32,
        probe: TimingProbe,
        done: @escaping @MainActor () -> Void
    ) async {
        defer {
            probe.flush()
            done()
        }
        guard let app = NSRunningApplication(processIdentifier: pid) else {
            probe.write("probe app_actions automation=\(automation) hide=0 unhide=0 terminate=0 ended_ms=-1")
            return
        }
        _ = app.hide()
        let hid = await wait(until: hideDeadline) { app.isHidden }
        _ = app.unhide()
        let unhid = await wait(until: hideDeadline) { !app.isHidden }
        let start = ContinuousClock.now
        let sent = force ? app.forceTerminate() : app.terminate()
        let deadline = force ? forceQuitDeadline : terminateDeadline
        let ended: Bool
        if sent {
            ended = await wait(until: deadline) { app.isTerminated }
        } else {
            ended = false
        }
        let elapsed = start.duration(to: .now)
        let endedMs = ended ? Int64((elapsed / .milliseconds(1)).rounded()) : -1
        probe.write(
            "probe app_actions automation=\(automation) hide=\(hid ? 1 : 0) unhide=\(unhid ? 1 : 0) terminate=\(ended ? 1 : 0) ended_ms=\(endedMs)"
        )
    }

    private static func wait(until deadline: Duration, condition: @MainActor () -> Bool) async -> Bool {
        let start = ContinuousClock.now
        while !condition() {
            if start.duration(to: .now) >= deadline { return false }
            try? await Task.sleep(for: pollInterval)
        }
        return true
    }
}
