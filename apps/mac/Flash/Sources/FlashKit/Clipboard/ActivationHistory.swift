/// The apps that were in front at some point since the clipboard watcher's last check. The front app
/// alone can be wrong: a user who copies in an ignored app and switches away within the poll interval
/// would otherwise have the copy credited to the app they switched to.
@MainActor
public final class ActivationHistory {
    /// More switches than this inside one tick are not a person; the oldest are dropped.
    public static let capacity = 16
    public private(set) var bundleIDs: [String] = []

    public init() {}

    public func activated(_ bundleID: String?) {
        guard let bundleID else { return }
        bundleIDs.append(bundleID)
        if bundleIDs.count > Self.capacity {
            bundleIDs.removeFirst(bundleIDs.count - Self.capacity)
        }
    }

    /// The apps since the last check. The newest one stays for the next check: it is still in
    /// front, so a copy made in it before a quick switch is still credited to it, while an app the
    /// user left before the last check no longer counts.
    public func drain() -> [String] {
        let seen = bundleIDs
        if let newest = bundleIDs.last {
            bundleIDs.removeAll(keepingCapacity: true)
            bundleIDs.append(newest)
        }
        return seen
    }
}
