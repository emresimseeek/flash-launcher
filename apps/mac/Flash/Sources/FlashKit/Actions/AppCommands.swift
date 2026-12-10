import AppKit
import Foundation

/// App-wide system commands: Quit All Apps, Show Desktop, Unhide All Apps.
@MainActor
public protocol AppCommander: AnyObject {
    func quitAllApps() -> Int
    func showDesktop()
    func unhideAllApps()
}

/// Live `AppCommander` backed by `RunningApps`, `NSWorkspace.hideOtherApplications` and
/// `NSApp.unhideAllApplications`.
@MainActor
public final class SystemAppCommander: AppCommander {
    public static let finderBundleID = "com.apple.finder"

    private let runningApps: RunningApps
    private let hideOthers: @MainActor () -> Void
    private let unhideAll: @MainActor () -> Void

    public init(
        runningApps: RunningApps = SystemRunningApps(),
        hideOthers: @escaping @MainActor () -> Void = { NSWorkspace.shared.hideOtherApplications() },
        unhideAll: @escaping @MainActor () -> Void = { NSApp.unhideAllApplications(nil) }
    ) {
        self.runningApps = runningApps
        self.hideOthers = hideOthers
        self.unhideAll = unhideAll
    }

    /// Sends `terminate()` to every regular running app except Flash itself and Finder.
    public func quitAllApps() -> Int {
        let ownPID = runningApps.currentProcessIdentifier
        var sent = 0
        for app in runningApps.allRunning() {
            guard app.isRegular else { continue }
            guard app.processIdentifier != ownPID else { continue }
            if app.bundleIdentifier?.lowercased() == Self.finderBundleID { continue }
            if app.terminate() {
                sent += 1
            }
        }
        return sent
    }

    public func showDesktop() {
        hideOthers()
    }

    public func unhideAllApps() {
        unhideAll()
    }
}
