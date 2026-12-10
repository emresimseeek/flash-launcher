import AppKit
import Foundation

/// One running application instance, behind a protocol so logic tests can fake termination and
/// hiding without acting on real processes.
@MainActor
public protocol RunningAppHandle: AnyObject {
    var processIdentifier: pid_t { get }
    var bundleIdentifier: String? { get }
    var localizedName: String? { get }
    var bundleURL: URL? { get }
    var isRegular: Bool { get }
    var isHidden: Bool { get }
    var isTerminated: Bool { get }
    @discardableResult func terminate() -> Bool
    @discardableResult func forceTerminate() -> Bool
    @discardableResult func hide() -> Bool
    @discardableResult func unhide() -> Bool
    @discardableResult func activate() -> Bool
    /// Invokes `onTerminated` on the main actor once `isTerminated` turns true; returns a token
    /// that stops observation when released.
    func observeTerminated(_ onTerminated: @escaping @MainActor () -> Void) -> AnyObject?
}

extension RunningAppHandle {
    public var localizedName: String? { nil }
    @discardableResult public func unhide() -> Bool { false }
    @discardableResult public func activate() -> Bool { false }
}

/// Live wrapper over `NSRunningApplication`.
@MainActor
public final class SystemRunningAppHandle: RunningAppHandle {
    private let app: NSRunningApplication

    public init(_ app: NSRunningApplication) {
        self.app = app
    }

    public var processIdentifier: pid_t { app.processIdentifier }
    public var bundleIdentifier: String? { app.bundleIdentifier }
    public var localizedName: String? { app.localizedName }
    public var bundleURL: URL? { app.bundleURL }
    public var isRegular: Bool { app.activationPolicy == .regular }
    public var isHidden: Bool { app.isHidden }
    public var isTerminated: Bool { app.isTerminated }

    @discardableResult
    public func terminate() -> Bool { app.terminate() }

    @discardableResult
    public func forceTerminate() -> Bool { app.forceTerminate() }

    @discardableResult
    public func hide() -> Bool { app.hide() }

    @discardableResult
    public func unhide() -> Bool { app.unhide() }

    @discardableResult
    public func activate() -> Bool { app.activate(options: []) }

    public func observeTerminated(_ onTerminated: @escaping @MainActor () -> Void) -> AnyObject? {
        app.observe(\.isTerminated, options: [.new]) { app, _ in
            guard app.isTerminated else { return }
            Task { @MainActor in onTerminated() }
        }
    }
}

/// Queries running applications on demand; never observes workspace notifications at idle.
@MainActor
public protocol RunningApps: AnyObject {
    func instances(of bundleID: String) -> [any RunningAppHandle]
    func instance(for pid: pid_t) -> (any RunningAppHandle)?
    func allRunning() -> [any RunningAppHandle]
    var currentProcessIdentifier: pid_t { get }
}

extension RunningApps {
    public func instance(for pid: pid_t) -> (any RunningAppHandle)? {
        allRunning().first { $0.processIdentifier == pid }
    }
}

/// Live `RunningApps` backed by `NSRunningApplication` and `NSWorkspace`.
@MainActor
public final class SystemRunningApps: RunningApps {
    public init() {}

    public func instances(of bundleID: String) -> [any RunningAppHandle] {
        NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).map(SystemRunningAppHandle.init)
    }

    public func instance(for pid: pid_t) -> (any RunningAppHandle)? {
        NSRunningApplication(processIdentifier: pid).map(SystemRunningAppHandle.init)
    }

    public func allRunning() -> [any RunningAppHandle] {
        NSWorkspace.shared.runningApplications.map(SystemRunningAppHandle.init)
    }

    public var currentProcessIdentifier: pid_t {
        ProcessInfo.processInfo.processIdentifier
    }
}

/// Performs row actions on applications; replaced by `RecordingAppActions` under
/// `--system-runner record`.
@MainActor
public protocol AppActionPerformer: AnyObject {
    func quit(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void)
    func forceQuit(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void)
    func hide(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void)
    func hide(pid: pid_t, name: String, done: @escaping @MainActor (String?) -> Void)
    func restart(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void)
    func showPackageContents(revealPath: String, done: @escaping @MainActor (String?) -> Void)
    func moveToTrash(revealPath: String, done: @escaping @MainActor (String?) -> Void)
    @discardableResult func quitInstance(_ instance: any RunningAppHandle) -> Bool
    @discardableResult func forceQuitInstance(_ instance: any RunningAppHandle) -> Bool
}

extension AppActionPerformer {
    public func hide(pid: pid_t, name: String, done: @escaping @MainActor (String?) -> Void) {
        done(nil)
    }

    @discardableResult public func quitInstance(_ instance: any RunningAppHandle) -> Bool {
        instance.terminate()
    }

    @discardableResult public func forceQuitInstance(_ instance: any RunningAppHandle) -> Bool {
        instance.forceTerminate()
    }
}

/// Live implementation of application row actions.
@MainActor
public final class LiveAppActions: AppActionPerformer {
    /// An app showing a save dialog waits for the user; Flash must not reopen it under that dialog.
    public static let restartQuitTimeout: Duration = .seconds(10)

    private let runningApps: RunningApps
    private let performer: ActionPerformer
    private let fileOperations: FileOperations
    private let scheduler: Scheduler
    private let log: LogSink

    public init(
        runningApps: RunningApps, performer: ActionPerformer, fileOperations: FileOperations,
        scheduler: Scheduler, log: LogSink
    ) {
        self.runningApps = runningApps
        self.performer = performer
        self.fileOperations = fileOperations
        self.scheduler = scheduler
        self.log = log
    }

    public func quit(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) {
        let instances = runningApps.instances(of: bundleID)
        guard !instances.isEmpty else {
            done("\(name) is no longer running")
            return
        }
        var sent = 0
        for instance in instances where quitInstance(instance) {
            sent += 1
        }
        log.write(.info, "app action quit instances=\(instances.count) sent=\(sent)")
        done(sent > 0 ? nil : "Could not quit \(name)")
    }

    public func forceQuit(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) {
        let instances = runningApps.instances(of: bundleID)
        guard !instances.isEmpty else {
            done("\(name) is no longer running")
            return
        }
        var sent = 0
        for instance in instances where forceQuitInstance(instance) {
            sent += 1
        }
        log.write(.info, "app action force_quit instances=\(instances.count) sent=\(sent)")
        done(sent > 0 ? nil : "Could not force quit \(name)")
    }

    public func hide(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) {
        let instances = runningApps.instances(of: bundleID)
        guard !instances.isEmpty else {
            done("\(name) is no longer running")
            return
        }
        var sent = 0
        for instance in instances where instance.hide() {
            sent += 1
        }
        log.write(.info, "app action hide instances=\(instances.count) sent=\(sent)")
        done(sent > 0 ? nil : "Could not hide \(name)")
    }

    public func hide(pid: pid_t, name: String, done: @escaping @MainActor (String?) -> Void) {
        guard let instance = runningApps.instance(for: pid), !instance.isTerminated else {
            done("That app is no longer running")
            return
        }
        let sent = instance.hide() ? 1 : 0
        log.write(.info, "app action hide instances=1 sent=\(sent)")
        done(sent > 0 ? nil : "Could not hide \(name)")
    }

    public func restart(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) {
        let instances = runningApps.instances(of: bundleID)
        guard let targetURL = instances.first?.bundleURL else {
            done("\(name) is no longer running")
            return
        }
        let targetPath = targetURL.path(percentEncoded: false)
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

        let checkAllTerminated: @MainActor () -> Void = { [performer, log] in
            guard !finished, !reopening, instances.allSatisfy(\.isTerminated) else { return }
            reopening = true
            deadlineWork?.cancel()
            deadlineWork = nil
            tokens.removeAll()
            log.write(.info, "app action restart reopening instances=\(instances.count)")
            performer.openApplication(at: targetPath) { error in
                finish(error == nil ? nil : "Could not restart \(name)")
            }
        }

        for instance in instances {
            if let token = instance.observeTerminated(checkAllTerminated) {
                tokens.append(token)
            }
        }

        var sent = 0
        for instance in instances where quitInstance(instance) {
            sent += 1
        }
        log.write(.info, "app action restart instances=\(instances.count) sent=\(sent)")
        guard sent > 0 else {
            finish("Could not restart \(name)")
            return
        }
        if instances.allSatisfy(\.isTerminated) {
            checkAllTerminated()
            return
        }
        deadlineWork = scheduler.schedule(after: Self.restartQuitTimeout) {
            finish("\(name) did not quit, so it was not restarted")
        }
    }

    public func showPackageContents(revealPath: String, done: @escaping @MainActor (String?) -> Void) {
        let contentsURL = URL(filePath: revealPath).appendingPathComponent("Contents", isDirectory: true)
        let opened = performer.open(contentsURL)
        log.write(.info, "app action package_contents opened=\(opened ? 1 : 0)")
        done(opened ? nil : "Could not open package contents")
    }

    public func moveToTrash(revealPath: String, done: @escaping @MainActor (String?) -> Void) {
        let url = URL(filePath: revealPath)
        fileOperations.recycle(url) { [log] errorCode in
            if let errorCode {
                log.write(.error, "app action trash failed code=\(errorCode)")
                done("Could not move to Trash")
            } else {
                log.write(.info, "app action trash ok")
                done("Moved to Trash")
            }
        }
    }
}

/// Writes `app_action <kind> instances=<n>` to the timing log and touches no process.
@MainActor
public final class RecordingAppActions: AppActionPerformer {
    private let runningApps: RunningApps
    private let probe: TimingProbe

    public init(runningApps: RunningApps, probe: TimingProbe) {
        self.runningApps = runningApps
        self.probe = probe
    }

    public func quit(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) {
        let count = runningApps.instances(of: bundleID).count
        probe.write("app_action quit instances=\(count)")
        done(nil)
    }

    public func forceQuit(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) {
        let count = runningApps.instances(of: bundleID).count
        probe.write("app_action force_quit instances=\(count)")
        done(nil)
    }

    public func hide(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) {
        let count = runningApps.instances(of: bundleID).count
        probe.write("app_action hide instances=\(count)")
        done(nil)
    }

    public func hide(pid: pid_t, name: String, done: @escaping @MainActor (String?) -> Void) {
        let count = runningApps.instance(for: pid) == nil ? 0 : 1
        probe.write("app_action hide instances=\(count)")
        done(nil)
    }

    public func restart(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) {
        let count = runningApps.instances(of: bundleID).count
        probe.write("app_action restart instances=\(count)")
        done(nil)
    }

    public func showPackageContents(revealPath: String, done: @escaping @MainActor (String?) -> Void) {
        probe.write("app_action show_package_contents instances=0")
        done(nil)
    }

    public func moveToTrash(revealPath: String, done: @escaping @MainActor (String?) -> Void) {
        probe.write("app_action uninstall instances=0")
        done(nil)
    }
}
