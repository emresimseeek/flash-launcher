import AppKit
import Foundation

/// Sleep, display sleep, session switches and Low Power Mode as one stream, so the watchers pause
/// together. Workspace notices come on `NSWorkspace.notificationCenter`; Low Power Mode's notice
/// "is posted on the global dispatch queue. Register for it using the default notification center",
/// so it hops to main before anyone touches a timer.
@MainActor
public final class PowerState {
    public private(set) var isAsleep = false
    public private(set) var areDisplaysAsleep = false
    public private(set) var isSessionActive = true
    public private(set) var isLowPower: Bool
    /// The thermal state is serious or critical: "reduce usage of system resources" (NSProcessInfo.h).
    public private(set) var isHot: Bool

    /// True while nothing should poll.
    public var isPaused: Bool { isAsleep || areDisplaysAsleep || !isSessionActive }

    /// Called on main after each change, with whether this change resumed from a pause.
    public var onChange: (@MainActor (_ resumed: Bool) -> Void)?

    private var observers: [(NotificationCenter, NSObjectProtocol)] = []

    public init(
        workspaceCenter: NotificationCenter, defaultCenter: NotificationCenter = .default,
        readLowPower: @escaping @Sendable () -> Bool = { ProcessInfo.processInfo.isLowPowerModeEnabled },
        readHot: @escaping @Sendable () -> Bool = PowerState.systemIsHot
    ) {
        isLowPower = readLowPower()
        // The thermal notice reaches only a process that read the state before registering for it.
        isHot = readHot()
        let pairs: [(Notification.Name, @MainActor (PowerState) -> Void)] = [
            (NSWorkspace.willSleepNotification, { $0.isAsleep = true }),
            (NSWorkspace.didWakeNotification, { $0.isAsleep = false }),
            (NSWorkspace.screensDidSleepNotification, { $0.areDisplaysAsleep = true }),
            (NSWorkspace.screensDidWakeNotification, { $0.areDisplaysAsleep = false }),
            (NSWorkspace.sessionDidResignActiveNotification, { $0.isSessionActive = false }),
            (NSWorkspace.sessionDidBecomeActiveNotification, { $0.isSessionActive = true }),
        ]
        for (name, apply) in pairs {
            let token = workspaceCenter.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    let was = self.isPaused
                    apply(self)
                    self.onChange?(was && !self.isPaused)
                }
            }
            observers.append((workspaceCenter, token))
        }
        observeGlobal(
            center: defaultCenter, name: .NSProcessInfoPowerStateDidChange, read: readLowPower,
            apply: { state, value in
                guard state.isLowPower != value else { return false }
                state.isLowPower = value
                return true
            })
        observeGlobal(
            center: defaultCenter, name: ProcessInfo.thermalStateDidChangeNotification, read: readHot,
            apply: { state, value in
                guard state.isHot != value else { return false }
                state.isHot = value
                return true
            })
    }

    private func observeGlobal(
        center: NotificationCenter, name: Notification.Name, read: @escaping @Sendable () -> Bool,
        apply: @escaping @MainActor (PowerState, Bool) -> Bool
    ) {
        let token = center.addObserver(forName: name, object: nil, queue: nil) { [weak self] _ in
            let value = read()
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let self, apply(self, value) else { return }
                    self.onChange?(false)
                }
            }
        }
        observers.append((center, token))
    }

    /// Serious or critical, the two states at which the system asks apps to cut their work.
    public nonisolated static func systemIsHot() -> Bool {
        switch ProcessInfo.processInfo.thermalState {
        case .serious, .critical: true
        default: false
        }
    }

    public func stop() {
        for (center, token) in observers {
            center.removeObserver(token)
        }
        observers.removeAll()
    }
}
