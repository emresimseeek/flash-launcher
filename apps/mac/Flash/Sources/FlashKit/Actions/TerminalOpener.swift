import AppKit
import Foundation

/// Route used to open a terminal tab, window, or command.
public enum TerminalOpenRoute: String, Sendable, Equatable {
    case service
    case folder
    case url
    case file
    case itermURL = "iterm_url"
}

/// Low-level OS bridge behind `LiveTerminalOpener`; faked in logic tests.
@MainActor
public protocol TerminalSystemBridge: AnyObject {
    func isRunning(bundleID: String) -> Bool
    func performService(_ name: String, folder: String) -> Bool
    func applicationURL(bundleID: String) -> URL?
    func open(_ urls: [URL], withApplicationAt appURL: URL, done: @escaping @MainActor (Bool) -> Void)
    func openURL(_ url: URL, done: @escaping @MainActor (Bool) -> Void)
}

/// Live `TerminalSystemBridge` backed by AppKit Services and `NSWorkspace`.
@MainActor
public final class SystemTerminalBridge: TerminalSystemBridge {
    public init() {}

    public func isRunning(bundleID: String) -> Bool {
        !NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).isEmpty
    }

    public func performService(_ name: String, folder: String) -> Bool {
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }
        pasteboard.declareTypes([.string], owner: nil)
        pasteboard.setString(folder, forType: .string)
        return NSPerformService(name, pasteboard)
    }

    public func applicationURL(bundleID: String) -> URL? {
        NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID)
    }

    public func open(_ urls: [URL], withApplicationAt appURL: URL, done: @escaping @MainActor (Bool) -> Void) {
        let config = NSWorkspace.OpenConfiguration()
        config.activates = true
        NSWorkspace.shared.open(urls, withApplicationAt: appURL, configuration: config) { _, error in
            let ok = error == nil
            Task { @MainActor in done(ok) }
        }
    }

    public func openURL(_ url: URL, done: @escaping @MainActor (Bool) -> Void) {
        let config = NSWorkspace.OpenConfiguration()
        config.activates = true
        NSWorkspace.shared.open(url, configuration: config) { _, error in
            let ok = error == nil
            Task { @MainActor in done(ok) }
        }
    }
}

/// Opens a terminal tab, window, or command; replaced by `RecordingTerminalOpener` under `--system-runner record`.
@MainActor
public protocol TerminalOpener: AnyObject {
    func open(
        terminalID: String, kind: String, folder: String, profile: String, command: String,
        done: @escaping @MainActor (String?) -> Void
    )
    func cleanupScripts()
}

extension TerminalOpener {
    /// Parses the 5-line structured payload from `Action::OpenTerminal` and dispatches to `open(...)`.
    public func open(payload: String, done: @escaping @MainActor (String?) -> Void) {
        let parts = payload.split(separator: "\n", maxSplits: 4, omittingEmptySubsequences: false)
        let terminalID = parts.count > 0 ? String(parts[0]) : ""
        let kind = parts.count > 1 ? String(parts[1]) : "window"
        let folder = parts.count > 2 ? String(parts[2]) : ""
        let profile = parts.count > 3 ? String(parts[3]) : ""
        let command = parts.count > 4 ? String(parts[4]) : ""
        open(terminalID: terminalID, kind: kind, folder: folder, profile: profile, command: command, done: done)
    }
}

/// Live macOS terminal opener for Terminal, iTerm, Ghostty, and Warp.
@MainActor
public final class LiveTerminalOpener: TerminalOpener {
    private static let runDirName = "run"
    private static let dirPermissions = 0o700
    private static let scriptPermissions = 0o700

    private let bridge: TerminalSystemBridge
    private let dataDirectory: URL
    private let log: LogSink

    public init(bridge: TerminalSystemBridge = SystemTerminalBridge(), dataDirectory: URL, log: LogSink) {
        self.bridge = bridge
        self.dataDirectory = dataDirectory
        self.log = log
    }

    public func open(
        terminalID: String, kind: String, folder: String, profile: String, command: String,
        done: @escaping @MainActor (String?) -> Void
    ) {
        let resolvedFolder =
            folder.isEmpty ? FileManager.default.homeDirectoryForCurrentUser.path(percentEncoded: false) : folder
        if !command.isEmpty {
            openWithCommand(terminalID: terminalID, folder: resolvedFolder, command: command, done: done)
            return
        }
        if terminalID == "warp" {
            openWarp(kind: kind, folder: resolvedFolder, done: done)
            return
        }
        guard let spec = Self.terminalSpec(for: terminalID) else {
            log.write(.error, "terminal open failed: unknown id")
            done("Could not open terminal")
            return
        }
        let serviceName = kind == "tab" ? spec.tabService : spec.windowService
        // Only invoke NSPerformService when the terminal is already running so cold-launching
        // never blocks the main thread past the show budget.
        if bridge.isRunning(bundleID: spec.bundleID),
            bridge.performService(serviceName, folder: resolvedFolder)
        {
            log.write(.info, "terminal route=service kind=\(kind)")
            done(nil)
            return
        }
        openFolderWithApp(spec: spec, folder: resolvedFolder, done: done)
    }

    public func cleanupScripts() {
        let dir = runDirectory
        guard let files = try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil) else {
            return
        }
        for file in files where file.pathExtension == "command" {
            try? FileManager.default.removeItem(at: file)
        }
    }

    private var runDirectory: URL {
        dataDirectory.appending(path: Self.runDirName, directoryHint: .isDirectory)
    }

    private func openWithCommand(
        terminalID: String, folder: String, command: String, done: @escaping @MainActor (String?) -> Void
    ) {
        if terminalID == "iterm" {
            var components = URLComponents()
            components.scheme = "iterm2"
            components.path = "/command"
            components.queryItems = [
                URLQueryItem(name: "c", value: command),
                URLQueryItem(name: "d", value: folder),
            ]
            guard let url = components.url else {
                done("Could not open iTerm")
                return
            }
            bridge.openURL(url) { [log] ok in
                log.write(.info, "terminal route=iterm_url ok=\(ok ? 1 : 0)")
                done(ok ? nil : "Could not open iTerm")
            }
            return
        }
        let effectiveID = terminalID == "warp" ? "terminal" : terminalID
        guard let spec = Self.terminalSpec(for: effectiveID),
            let appURL = bridge.applicationURL(bundleID: spec.bundleID)
        else {
            log.write(.error, "terminal open failed: app not found")
            done("Could not open Terminal")
            return
        }
        guard let scriptURL = writeRunScript(command) else {
            log.write(.error, "terminal script write failed")
            done("Could not open \(spec.displayName)")
            return
        }
        bridge.open([scriptURL], withApplicationAt: appURL) { [log] ok in
            log.write(.info, "terminal route=file ok=\(ok ? 1 : 0)")
            done(ok ? nil : "Could not open \(spec.displayName)")
        }
    }

    private func openWarp(kind: String, folder: String, done: @escaping @MainActor (String?) -> Void) {
        let action = kind == "tab" ? "new_tab" : "new_window"
        var components = URLComponents()
        components.scheme = "warp"
        components.host = "action"
        components.path = "/\(action)"
        components.queryItems = [URLQueryItem(name: "path", value: folder)]
        guard let url = components.url else {
            done("Could not open Warp")
            return
        }
        bridge.openURL(url) { [log] ok in
            log.write(.info, "terminal route=url ok=\(ok ? 1 : 0)")
            done(ok ? nil : "Could not open Warp")
        }
    }

    private func openFolderWithApp(
        spec: TerminalSpec, folder: String, done: @escaping @MainActor (String?) -> Void
    ) {
        guard let appURL = bridge.applicationURL(bundleID: spec.bundleID) else {
            log.write(.error, "terminal route=folder app_missing=1")
            done("Could not open \(spec.displayName)")
            return
        }
        bridge.open([URL(filePath: folder)], withApplicationAt: appURL) { [log] ok in
            log.write(.info, "terminal route=folder ok=\(ok ? 1 : 0)")
            done(ok ? nil : "Could not open \(spec.displayName)")
        }
    }

    private func writeRunScript(_ scriptText: String) -> URL? {
        let fm = FileManager.default
        let dir = runDirectory
        do {
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
            try fm.setAttributes(
                [.posixPermissions: Self.dirPermissions], ofItemAtPath: dir.path(percentEncoded: false))
        } catch {
            return nil
        }
        cleanupScripts()
        let name = String(format: "%016llx.command", UInt64.random(in: 0...UInt64.max))
        let fileURL = dir.appending(path: name)
        do {
            try Data(scriptText.utf8).write(to: fileURL, options: .atomic)
            try fm.setAttributes(
                [.posixPermissions: Self.scriptPermissions], ofItemAtPath: fileURL.path(percentEncoded: false))
            return fileURL
        } catch {
            return nil
        }
    }

    private struct TerminalSpec {
        let bundleID: String
        let displayName: String
        let tabService: String
        let windowService: String
    }

    private static func terminalSpec(for id: String) -> TerminalSpec? {
        switch id {
        case "terminal":
            TerminalSpec(
                bundleID: "com.apple.Terminal",
                displayName: "Terminal",
                tabService: "New Terminal Tab at Folder",
                windowService: "New Terminal at Folder")
        case "iterm":
            TerminalSpec(
                bundleID: "com.googlecode.iterm2",
                displayName: "iTerm",
                tabService: "New iTerm2 Tab Here",
                windowService: "New iTerm2 Window Here")
        case "ghostty":
            TerminalSpec(
                bundleID: "com.mitchellh.ghostty",
                displayName: "Ghostty",
                tabService: "New Ghostty Tab Here",
                windowService: "New Ghostty Window Here")
        default:
            nil
        }
    }
}

/// Recording twin for `--system-runner record`: writes `terminal_open` to the timing log and opens nothing.
@MainActor
public final class RecordingTerminalOpener: TerminalOpener {
    private let probe: TimingProbe

    public init(probe: TimingProbe) {
        self.probe = probe
    }

    public func open(
        terminalID: String, kind: String, folder: String, profile: String, command: String,
        done: @escaping @MainActor (String?) -> Void
    ) {
        let route: TerminalOpenRoute
        if !command.isEmpty {
            route = terminalID == "iterm" ? .itermURL : .file
        } else if terminalID == "warp" {
            route = .url
        } else {
            route = .service
        }
        let hasCommand = command.isEmpty ? 0 : 1
        probe.write("terminal_open kind=\(kind) route=\(route.rawValue) command=\(hasCommand)")
        done(nil)
    }

    public func cleanupScripts() {}
}
