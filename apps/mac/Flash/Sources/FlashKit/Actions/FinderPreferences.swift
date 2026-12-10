import AppKit
import CoreFoundation
import Foundation

/// Reads and writes Finder's hidden-files preference; faked in logic tests.
@MainActor
public protocol FinderPreferences: AnyObject {
    func showsHiddenFiles() -> Bool
    func setShowsHiddenFiles(_ show: Bool) -> Bool
    func finderApplicationURL() -> URL?
}

/// Live Finder preferences backed by `CFPreferences` (`com.apple.finder` / `AppleShowAllFiles`).
@MainActor
public final class SystemFinderPreferences: FinderPreferences {
    public static let finderBundleID = "com.apple.finder"
    private static let key = "AppleShowAllFiles" as CFString
    private static let domain = "com.apple.finder" as CFString

    public init() {}

    public func showsHiddenFiles() -> Bool {
        guard let value = CFPreferencesCopyAppValue(Self.key, Self.domain) else { return false }
        if let bool = value as? Bool { return bool }
        if let number = value as? NSNumber { return number.boolValue }
        if let text = value as? String {
            let lower = text.lowercased()
            return lower == "yes" || lower == "true" || lower == "1"
        }
        return false
    }

    public func setShowsHiddenFiles(_ show: Bool) -> Bool {
        let value: CFBoolean = show ? kCFBooleanTrue : kCFBooleanFalse
        CFPreferencesSetAppValue(Self.key, value, Self.domain)
        return CFPreferencesAppSynchronize(Self.domain)
    }

    public func finderApplicationURL() -> URL? {
        NSWorkspace.shared.urlForApplication(withBundleIdentifier: Self.finderBundleID)
    }
}

/// Toggles Finder's hidden-files preference and relaunches Finder with a bounded deadline.
@MainActor
public final class HiddenFilesController {
    /// `terminate()` may return before Finder exits; a busy Finder must not leave Flash waiting.
    public static let finderRelaunchTimeout: Duration = .seconds(10)
    public static let busyFinderText = "Finder is busy; hidden files change when it restarts"

    private let preferences: FinderPreferences
    private let runningApps: RunningApps
    private let performer: ActionPerformer
    private let scheduler: Scheduler
    private let log: LogSink

    public init(
        preferences: FinderPreferences, runningApps: RunningApps, performer: ActionPerformer,
        scheduler: Scheduler, log: LogSink
    ) {
        self.preferences = preferences
        self.runningApps = runningApps
        self.performer = performer
        self.scheduler = scheduler
        self.log = log
    }

    public func toggle(done: @escaping @MainActor (String?) -> Void) {
        let next = !preferences.showsHiddenFiles()
        guard preferences.setShowsHiddenFiles(next) else {
            log.write(.error, "toggle hidden files: preference sync failed")
            done("Could not update Finder preferences")
            return
        }
        let finders = runningApps.instances(of: SystemFinderPreferences.finderBundleID)
        guard !finders.isEmpty else {
            log.write(.info, "toggle hidden files: updated without running Finder")
            done(nil)
            return
        }
        let finderURL = finders.first?.bundleURL ?? preferences.finderApplicationURL()
        var finished = false
        var reopening = false
        var tokens: [AnyObject] = []
        var deadlineWork: (any ScheduledWork)?

        let finish: @MainActor (String?) -> Void = { message in
            guard !finished else { return }
            finished = true
            deadlineWork?.cancel()
            deadlineWork = nil
            tokens.removeAll()
            done(message)
        }

        let reopen: @MainActor () -> Void = { [performer, log] in
            guard !finished, !reopening, finders.allSatisfy(\.isTerminated) else { return }
            reopening = true
            deadlineWork?.cancel()
            deadlineWork = nil
            tokens.removeAll()
            log.write(.info, "toggle hidden files: relaunching Finder")
            guard let path = finderURL?.path(percentEncoded: false) else {
                finish(nil)
                return
            }
            performer.openApplication(at: path) { _ in
                finish(nil)
            }
        }

        for finder in finders {
            if let token = finder.observeTerminated(reopen) {
                tokens.append(token)
            }
        }

        var sent = 0
        for finder in finders where finder.terminate() {
            sent += 1
        }
        guard sent > 0 else {
            finish(Self.busyFinderText)
            return
        }
        if finders.allSatisfy(\.isTerminated) {
            reopen()
            return
        }
        deadlineWork = scheduler.schedule(after: Self.finderRelaunchTimeout) {
            finish(Self.busyFinderText)
        }
    }
}
