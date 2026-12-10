import AppKit
import FlashCore

/// The workspace calls behind the actions the core decides; the app, never the core, calls the OS.
@MainActor
public protocol ActionPerformer: AnyObject {
    func openApplication(at path: String, completion: @escaping @MainActor @Sendable ((any Error)?) -> Void)
    /// Opens a URL or a file with its default app; false when nothing could open it.
    func open(_ url: URL) -> Bool
    /// Shows the items selected in the Finder without opening them.
    func reveal(_ urls: [URL])
    /// Opens one or more paths in a named application bundle without statting them.
    func open(
        _ urls: [URL], inApplicationAt appURL: URL, mode: OpenInAppMode,
        completion: @escaping @MainActor @Sendable ((any Error)?) -> Void)
}

extension ActionPerformer {
    public func open(
        _ urls: [URL], inApplicationAt appURL: URL, mode: OpenInAppMode,
        completion: @escaping @MainActor @Sendable ((any Error)?) -> Void
    ) {
        completion(nil)
    }
}

/// Opens apps through LaunchServices.
@MainActor
public final class WorkspacePerformer: ActionPerformer {
    public init() {}

    public func openApplication(at path: String, completion: @escaping @MainActor @Sendable ((any Error)?) -> Void) {
        let configuration = NSWorkspace.OpenConfiguration()
        // "Bring the application instance to the foreground. Defaults to YES." Set anyway, because
        // the whole point of Enter is that the app comes to the front.
        configuration.activates = true
        NSWorkspace.shared.openApplication(
            at: URL(filePath: path, directoryHint: .isDirectory), configuration: configuration
        ) {
            _, error in
            // AppKit calls this on a concurrent queue.
            Task { @MainActor in completion(error) }
        }
    }

    public func open(_ url: URL) -> Bool {
        NSWorkspace.shared.open(url)
    }

    public func reveal(_ urls: [URL]) {
        NSWorkspace.shared.activateFileViewerSelecting(urls)
    }

    public func open(
        _ urls: [URL], inApplicationAt appURL: URL, mode: OpenInAppMode,
        completion: @escaping @MainActor @Sendable ((any Error)?) -> Void
    ) {
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        switch mode {
        case .documents:
            NSWorkspace.shared.open(urls, withApplicationAt: appURL, configuration: configuration) { _, error in
                Task { @MainActor in completion(error) }
            }
        case .arguments:
            configuration.createsNewApplicationInstance = true
            configuration.arguments = urls.map { $0.path(percentEncoded: false) }
            NSWorkspace.shared.openApplication(at: appURL, configuration: configuration) { _, error in
                Task { @MainActor in completion(error) }
            }
        }
    }
}

/// Wraps an `ActionPerformer` under `--system-runner record` so `x-apple.systempreferences:`,
/// `shortcuts:`, `obsidian:`, `http:`, and `https:` URLs as well as `open_in_app` calls are written
/// to the timing log without launching external apps.
@MainActor
public final class RecordingPerformer: ActionPerformer {
    private static let recordedSchemes: Set<String> = [
        "x-apple.systempreferences", "shortcuts", "obsidian", "http", "https",
        "tel", "facetime", "facetime-audio", "mailto",
    ]

    private let inner: ActionPerformer
    private let probe: TimingProbe
    private let recordAllUrlOpens: Bool

    public init(inner: ActionPerformer, probe: TimingProbe, recordAllUrlOpens: Bool = false) {
        self.inner = inner
        self.probe = probe
        self.recordAllUrlOpens = recordAllUrlOpens
    }

    public func openApplication(at path: String, completion: @escaping @MainActor @Sendable ((any Error)?) -> Void) {
        inner.openApplication(at: path, completion: completion)
    }

    public func open(_ url: URL) -> Bool {
        if let scheme = url.scheme?.lowercased(), recordAllUrlOpens || Self.recordedSchemes.contains(scheme) {
            probe.write("open_url \(scheme)")
            return true
        }
        return inner.open(url)
    }

    public func reveal(_ urls: [URL]) {
        inner.reveal(urls)
    }

    public func open(
        _ urls: [URL], inApplicationAt appURL: URL, mode: OpenInAppMode,
        completion: @escaping @MainActor @Sendable ((any Error)?) -> Void
    ) {
        probe.write("open_in_app \(mode.rawValue) \(urls.count)")
        completion(nil)
    }
}
