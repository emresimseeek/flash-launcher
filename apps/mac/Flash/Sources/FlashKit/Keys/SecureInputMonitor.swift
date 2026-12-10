import Carbon.HIToolbox

/// Secure keyboard entry ("keyboard input will only go to the application with keyboard focus"):
/// the tap sees no keys while it is on, and posted keys could land in a password field. Read on main
/// only ("Not thread safe"), at the moments something may have changed it: an app activation, a
/// click, before the snippet watcher starts. Never on a timer.
@MainActor
public final class SecureInputMonitor {
    private let lane: KeyLane
    private let read: @MainActor () -> Bool
    public private(set) var isOn = false
    /// Called with the new state on each change.
    public var onChange: (@MainActor (Bool) -> Void)?

    public init(lane: KeyLane, read: @escaping @MainActor () -> Bool = { IsSecureEventInputEnabled() }) {
        self.lane = lane
        self.read = read
    }

    public func check() {
        let now = read()
        guard now != isOn else { return }
        isOn = now
        lane.isSecureInputOn.store(now, ordering: .relaxed)
        if !now {
            // Keys typed while it was on never reached the tap: the word before it is stale.
            lane.bumpOther()
        }
        onChange?(now)
    }
}
