import AppKit
import Foundation

/// What enforcing Focus did to one app.
public enum FocusEnforcement: Equatable, Sendable {
    /// Asked to quit; it is reopened when the session ends.
    case terminated(FocusRestoreApp)
    /// Refused to quit (or is not quittable), so it was hidden instead.
    case hidden(name: String)
    /// Not running any more, or Flash itself.
    case skipped
}

/// The system side of Focus: quitting, hiding and reopening apps. Faked in the logic tests and in
/// `--system-runner record` launches, so neither ever quits a real app.
@MainActor
public protocol FocusAppControl: AnyObject {
    /// The front app's bundle id, read when a session starts or a snooze ends.
    func frontmostBundleID() -> String?
    /// Asks the app to quit, the way ⌘Q does (an unsaved document still asks), else hides it.
    func enforce(bundleID: String) -> FocusEnforcement
    /// Opens an app Focus closed, without taking focus from what the user is doing now.
    func relaunch(_ app: FocusRestoreApp)
}

/// Live `FocusAppControl` over `NSWorkspace` and `NSRunningApplication`.
@MainActor
public final class WorkspaceFocusAppControl: FocusAppControl {
    private let ownBundleID: String?

    public init(ownBundleID: String? = Bundle.main.bundleIdentifier) {
        self.ownBundleID = ownBundleID
    }

    public func frontmostBundleID() -> String? {
        NSWorkspace.shared.frontmostApplication?.bundleIdentifier
    }

    public func enforce(bundleID: String) -> FocusEnforcement {
        // Only regular apps: agents and UI services (Spotlight, password sheets, the screenshot
        // overlay) come to the front too, and quitting them would break the system.
        guard bundleID != ownBundleID,
            let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).first,
            app.activationPolicy == .regular
        else { return .skipped }
        let name = app.localizedName ?? bundleID
        // `terminate()` sends the same quit request as ⌘Q, so the app may still ask about unsaved
        // work (true only means the request went out); `forceTerminate()` would lose that work.
        if app.terminate() {
            return .terminated(
                FocusRestoreApp(
                    appID: bundleID, launchPath: app.bundleURL?.path(percentEncoded: false) ?? "", name: name))
        }
        app.hide()
        return .hidden(name: name)
    }

    public func relaunch(_ app: FocusRestoreApp) {
        let url: URL?
        if !app.launchPath.isEmpty {
            url = URL(fileURLWithPath: app.launchPath)
        } else {
            url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: app.appID)
        }
        guard let url else { return }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = false
        NSWorkspace.shared.openApplication(at: url, configuration: configuration) { _, _ in }
    }
}

/// Records instead of acting, for tests and `--system-runner record` launches.
@MainActor
public final class RecordingFocusAppControl: FocusAppControl {
    public var front: String?
    /// Bundle ids that refuse to quit, so `enforce` hides them instead.
    public var refusesQuit: Set<String> = []
    public private(set) var enforced: [String] = []
    public private(set) var relaunched: [FocusRestoreApp] = []

    public init(front: String? = nil) {
        self.front = front
    }

    public func frontmostBundleID() -> String? { front }

    public func enforce(bundleID: String) -> FocusEnforcement {
        enforced.append(bundleID)
        if refusesQuit.contains(bundleID) {
            return .hidden(name: bundleID)
        }
        return .terminated(
            FocusRestoreApp(appID: bundleID, launchPath: "/Applications/\(bundleID).app", name: bundleID))
    }

    public func relaunch(_ app: FocusRestoreApp) {
        relaunched.append(app)
    }
}

/// The tools a session may switch on with it. Each pair reads whether the tool is on and turns it
/// on or off, so Focus switches off only what it switched on.
@MainActor
public struct FocusPairing {
    public var isDimmerOn: @MainActor () -> Bool
    public var setDimmer: @MainActor (Bool) -> Void
    public var isAmbientOn: @MainActor () -> Bool
    public var setAmbient: @MainActor (Bool) -> Void
    public var isPomodoroOn: @MainActor () -> Bool
    public var setPomodoro: @MainActor (Bool) -> Void

    public init(
        isDimmerOn: @escaping @MainActor () -> Bool = { false },
        setDimmer: @escaping @MainActor (Bool) -> Void = { _ in },
        isAmbientOn: @escaping @MainActor () -> Bool = { false },
        setAmbient: @escaping @MainActor (Bool) -> Void = { _ in },
        isPomodoroOn: @escaping @MainActor () -> Bool = { false },
        setPomodoro: @escaping @MainActor (Bool) -> Void = { _ in }
    ) {
        self.isDimmerOn = isDimmerOn
        self.setDimmer = setDimmer
        self.isAmbientOn = isAmbientOn
        self.setAmbient = setAmbient
        self.isPomodoroOn = isPomodoroOn
        self.setPomodoro = setPomodoro
    }
}

/// A tool Focus can switch on with a session.
public enum FocusPairedTool: String, Sendable, CaseIterable {
    case dimmer, ambient, pomodoro
}
