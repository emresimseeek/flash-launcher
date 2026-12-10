import AppKit

/// Triggers an Apple Shortcuts catalog refresh whenever the Shortcuts app deactivates or quits.
@MainActor
public final class AppleShortcutsWatcher {
    public static let shortcutsBundleID = "com.apple.shortcuts"

    private let center: NotificationCenter
    private let log: LogSink
    private let onRefresh: @MainActor () -> Void
    private var observers: [NSObjectProtocol] = []

    public init(
        notificationCenter: NotificationCenter,
        log: LogSink,
        onRefresh: @escaping @MainActor () -> Void
    ) {
        self.center = notificationCenter
        self.log = log
        self.onRefresh = onRefresh
        let names: [(NSNotification.Name, String)] = [
            (NSWorkspace.didDeactivateApplicationNotification, "deactivate"),
            (NSWorkspace.didTerminateApplicationNotification, "terminate"),
        ]
        for (name, trigger) in names {
            let token = center.addObserver(forName: name, object: nil, queue: .main) { [weak self] note in
                let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
                let bundleID = app?.bundleIdentifier
                MainActor.assumeIsolated {
                    self?.handle(bundleID: bundleID, trigger: trigger)
                }
            }
            observers.append(token)
        }
    }

    private func handle(bundleID: String?, trigger: String) {
        guard bundleID == Self.shortcutsBundleID else { return }
        log.write(.info, "apple shortcuts refresh triggered: \(trigger)")
        onRefresh()
    }

    public func stop() {
        for token in observers {
            center.removeObserver(token)
        }
        observers.removeAll()
    }
}
