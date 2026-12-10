import AppKit
import CoreServices
import Foundation

/// Writes macOS download quarantine properties onto a saved file; injectable for unit tests.
public protocol QuarantineWriter: Sendable {
    func markDownloaded(at url: URL) throws
}

/// Production quarantine writer using `URLResourceValues.quarantineProperties` (`LSQuarantine.h`).
public struct SystemQuarantineWriter: QuarantineWriter {
    public init() {}

    public func markDownloaded(at url: URL) throws {
        var mutableURL = url
        var values = URLResourceValues()
        values.quarantineProperties = [
            kLSQuarantineAgentNameKey as String: "Flash",
            kLSQuarantineTypeKey as String: kLSQuarantineTypeOtherDownload as String,
            kLSQuarantineTimeStampKey as String: Date(),
        ]
        try mutableURL.setResourceValues(values)
    }
}

/// Copies a plugin's `SAVE_FILE` source to a user-chosen destination and marks it downloaded.
@MainActor
public enum PluginFileSaver {
    /// True while an `NSSavePanel` or `NSOpenPanel` sheet/modal is open so the launcher suppresses
    /// auto-hide on resign-key.
    public internal(set) static var isDialogOpen = false

    /// Parses `--save-to <dir>` from process arguments when timing mode (`--timing-file`) is active.
    public static func saveToOverride(arguments: [String] = ProcessInfo.processInfo.arguments) -> URL? {
        guard arguments.contains("--timing-file"),
            let idx = arguments.firstIndex(of: "--save-to"),
            idx + 1 < arguments.count
        else {
            return nil
        }
        return URL(fileURLWithPath: arguments[idx + 1])
    }

    /// Parses `--pick-files <p1,p2,...>` from process arguments when timing mode (`--timing-file`) is active.
    public static func pickFilesOverride(arguments: [String] = ProcessInfo.processInfo.arguments) -> [String]? {
        guard arguments.contains("--timing-file"),
            let idx = arguments.firstIndex(of: "--pick-files"),
            idx + 1 < arguments.count
        else {
            return nil
        }
        return arguments[idx + 1]
            .split(separator: ",")
            .map { String($0).trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
    }

    /// Copies `sourcePath` to `destinationURL` (replacing any existing file) and applies quarantine
    /// properties off the main thread.
    public nonisolated static func copyAndMark(
        sourcePath: String,
        destinationURL: URL,
        writer: any QuarantineWriter = SystemQuarantineWriter()
    ) throws {
        let src = URL(fileURLWithPath: sourcePath)
        let fm = FileManager.default
        if fm.fileExists(atPath: destinationURL.path) {
            try fm.removeItem(at: destinationURL)
        }
        try fm.copyItem(at: src, to: destinationURL)
        try writer.markDownloaded(at: destinationURL)
    }

    /// Presents `NSOpenPanel` (or returns `--pick-files` override) while keeping the launcher open.
    public static func pickFiles(
        window: NSWindow?,
        allowsMultiple: Bool = true,
        canChooseFiles: Bool = true,
        canChooseDirectories: Bool = false,
        overridePaths: [String]? = nil,
        completion: @escaping @MainActor ([String]) -> Void
    ) {
        if let paths = overridePaths ?? pickFilesOverride() {
            completion(paths)
            return
        }
        let panel = NSOpenPanel()
        panel.canChooseFiles = canChooseFiles
        panel.canChooseDirectories = canChooseDirectories
        panel.allowsMultipleSelection = allowsMultiple
        isDialogOpen = true
        let finish: @MainActor (NSApplication.ModalResponse) -> Void = { response in
            isDialogOpen = false
            guard response == .OK else {
                completion([])
                return
            }
            completion(panel.urls.map { $0.path(percentEncoded: false) })
        }
        if let window {
            panel.beginSheetModal(for: window) { response in
                MainActor.assumeIsolated { finish(response) }
            }
        } else {
            finish(panel.runModal())
        }
    }

    /// Presents `NSSavePanel` (or writes directly to `saveToDirectory` / `--save-to`) and invokes
    /// `completion` on `@MainActor` with true on success.
    public static func save(
        sourcePath: String,
        suggestedName: String,
        window: NSWindow?,
        saveToDirectory: URL? = nil,
        writer: any QuarantineWriter = SystemQuarantineWriter(),
        completion: @escaping @MainActor (Bool) -> Void
    ) {
        if let dir = saveToDirectory ?? saveToOverride() {
            let dest = dir.appendingPathComponent(suggestedName)
            DispatchQueue.global(qos: .userInitiated).async {
                let ok = (try? copyAndMark(sourcePath: sourcePath, destinationURL: dest, writer: writer)) != nil
                DispatchQueue.main.async {
                    MainActor.assumeIsolated { completion(ok) }
                }
            }
            return
        }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = suggestedName
        panel.canCreateDirectories = true
        isDialogOpen = true
        let finish: @MainActor (NSApplication.ModalResponse) -> Void = { response in
            isDialogOpen = false
            guard response == .OK, let dest = panel.url else {
                completion(false)
                return
            }
            DispatchQueue.global(qos: .userInitiated).async {
                let ok = (try? copyAndMark(sourcePath: sourcePath, destinationURL: dest, writer: writer)) != nil
                DispatchQueue.main.async {
                    MainActor.assumeIsolated { completion(ok) }
                }
            }
        }
        if let window {
            panel.beginSheetModal(for: window) { response in
                MainActor.assumeIsolated { finish(response) }
            }
        } else {
            let response = panel.runModal()
            finish(response)
        }
    }
}
