import AppKit
import Foundation

/// OS file operations behind file actions; faked in logic tests.
@MainActor
public protocol FileOperations: AnyObject {
    /// Moves `url` to Trash; completion gets nil on success or the `NSError` code on failure.
    func recycle(_ url: URL, completion: @escaping @MainActor (Int?) -> Void)
    /// Duplicates `url` beside itself; completion gets nil on success or the `NSError` code.
    func duplicate(_ url: URL, completion: @escaping @MainActor (Int?) -> Void)
    func urlsForApplications(toOpen url: URL) -> [URL]
    func defaultApplicationURL(toOpen url: URL) -> URL?
    func applicationURL(withBundleIdentifier bundleID: String) -> URL?
    func open(_ urls: [URL], withApplicationAt appURL: URL, completion: @escaping @MainActor (Bool) -> Void)
    func displayName(atPath path: String) -> String
}

/// Live file operations backed by `NSWorkspace` and `FileManager`.
@MainActor
public final class WorkspaceFileOperations: FileOperations {
    public init() {}

    public func recycle(_ url: URL, completion: @escaping @MainActor (Int?) -> Void) {
        NSWorkspace.shared.recycle([url]) { _, error in
            let code = (error as NSError?)?.code
            Task { @MainActor in completion(code) }
        }
    }

    public func duplicate(_ url: URL, completion: @escaping @MainActor (Int?) -> Void) {
        NSWorkspace.shared.duplicate([url]) { _, error in
            let code = (error as NSError?)?.code
            Task { @MainActor in completion(code) }
        }
    }

    public func urlsForApplications(toOpen url: URL) -> [URL] {
        NSWorkspace.shared.urlsForApplications(toOpen: url)
    }

    public func defaultApplicationURL(toOpen url: URL) -> URL? {
        NSWorkspace.shared.urlForApplication(toOpen: url)
    }

    public func applicationURL(withBundleIdentifier bundleID: String) -> URL? {
        NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID)
    }

    public func open(_ urls: [URL], withApplicationAt appURL: URL, completion: @escaping @MainActor (Bool) -> Void) {
        let config = NSWorkspace.OpenConfiguration()
        config.activates = true
        NSWorkspace.shared.open(urls, withApplicationAt: appURL, configuration: config) { _, error in
            let ok = error == nil
            Task { @MainActor in completion(ok) }
        }
    }

    public func displayName(atPath path: String) -> String {
        FileManager.default.displayName(atPath: path)
    }
}

/// Performs file actions; replaced by `RecordingFileActions` under `--system-runner record`.
@MainActor
public protocol FileActionPerformer: AnyObject {
    func moveToTrash(path: String, done: @escaping @MainActor (_ status: String?, _ succeeded: Bool) -> Void)
    func duplicate(path: String, done: @escaping @MainActor (String?) -> Void)
    func openInTerminal(path: String, done: @escaping @MainActor (String?) -> Void)
    func open(_ path: String, withApplicationAt appURL: URL, done: @escaping @MainActor (String?) -> Void)
}

/// Live file actions using `FileOperations`.
@MainActor
public final class LiveFileActions: FileActionPerformer {
    public static let terminalBundleID = "com.apple.Terminal"

    private let operations: FileOperations
    private let log: LogSink

    public init(operations: FileOperations, log: LogSink) {
        self.operations = operations
        self.log = log
    }

    public func moveToTrash(
        path: String, done: @escaping @MainActor (_ status: String?, _ succeeded: Bool) -> Void
    ) {
        operations.recycle(URL(filePath: path)) { [log] errorCode in
            if let errorCode {
                log.write(.error, "file action trash failed code=\(errorCode)")
                done("Could not move to Trash", false)
            } else {
                log.write(.info, "file action trash ok")
                done("Moved to Trash", true)
            }
        }
    }

    public func duplicate(path: String, done: @escaping @MainActor (String?) -> Void) {
        operations.duplicate(URL(filePath: path)) { [log] errorCode in
            if let errorCode {
                log.write(.error, "file action duplicate failed code=\(errorCode)")
                done("Could not duplicate")
            } else {
                log.write(.info, "file action duplicate ok")
                done("Duplicated")
            }
        }
    }

    public func openInTerminal(path: String, done: @escaping @MainActor (String?) -> Void) {
        guard let terminalURL = operations.applicationURL(withBundleIdentifier: Self.terminalBundleID) else {
            log.write(.error, "file action open_in_terminal: Terminal not found")
            done("Terminal could not be found")
            return
        }
        operations.open([URL(filePath: path)], withApplicationAt: terminalURL) { [log] ok in
            log.write(.info, "file action open_in_terminal ok=\(ok ? 1 : 0)")
            done(ok ? nil : "Could not open in Terminal")
        }
    }

    public func open(_ path: String, withApplicationAt appURL: URL, done: @escaping @MainActor (String?) -> Void) {
        operations.open([URL(filePath: path)], withApplicationAt: appURL) { [log] ok in
            log.write(.info, "file action open_with ok=\(ok ? 1 : 0)")
            done(ok ? nil : "Could not open with that app")
        }
    }
}

/// Writes `file_action <kind>` to the timing log and touches no files.
@MainActor
public final class RecordingFileActions: FileActionPerformer {
    private let probe: TimingProbe

    public init(probe: TimingProbe) {
        self.probe = probe
    }

    public func moveToTrash(
        path: String, done: @escaping @MainActor (_ status: String?, _ succeeded: Bool) -> Void
    ) {
        probe.write("file_action trash")
        done("Moved to Trash", true)
    }

    public func duplicate(path: String, done: @escaping @MainActor (String?) -> Void) {
        probe.write("file_action duplicate")
        done("Duplicated")
    }

    public func openInTerminal(path: String, done: @escaping @MainActor (String?) -> Void) {
        probe.write("file_action open_in_terminal")
        done(nil)
    }

    public func open(_ path: String, withApplicationAt appURL: URL, done: @escaping @MainActor (String?) -> Void) {
        probe.write("file_action open_with")
        done(nil)
    }
}

/// Presents the system share picker for a file; faked in logic tests.
@MainActor
public protocol SharePickerPresenter: AnyObject {
    /// Shows the picker anchored at `rect` in `view`. `onFinish` receives `true` when the user
    /// chose a service and `false` when the picker was dismissed without choosing.
    func show(
        for url: URL, relativeTo rect: NSRect, of view: NSView,
        onFinish: @escaping @MainActor (_ didChooseService: Bool) -> Void)
    /// Dismisses an open picker without invoking `onFinish`.
    func close()
}

extension SharePickerPresenter {
    public func close() {}
}

/// Live share picker backed by `NSSharingServicePicker`.
@MainActor
public final class SystemSharePicker: NSObject, SharePickerPresenter, NSSharingServicePickerDelegate {
    private var activePicker: NSSharingServicePicker?
    private var onFinish: (@MainActor (_ didChooseService: Bool) -> Void)?

    public override init() {
        super.init()
    }

    public func show(
        for url: URL, relativeTo rect: NSRect, of view: NSView,
        onFinish: @escaping @MainActor (_ didChooseService: Bool) -> Void
    ) {
        self.onFinish = onFinish
        let picker = NSSharingServicePicker(items: [url])
        picker.delegate = self
        activePicker = picker
        picker.show(relativeTo: rect, of: view, preferredEdge: .minY)
    }

    public func close() {
        let picker = activePicker
        activePicker = nil
        onFinish = nil
        picker?.close()
    }

    public nonisolated func sharingServicePicker(
        _ sharingServicePicker: NSSharingServicePicker, didChoose service: NSSharingService?
    ) {
        let chose = service != nil
        MainActor.assumeIsolated {
            let finish = self.onFinish
            self.onFinish = nil
            self.activePicker = nil
            finish?(chose)
        }
    }
}
