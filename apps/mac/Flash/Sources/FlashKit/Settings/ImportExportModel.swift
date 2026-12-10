import AppKit
import FlashCore
import Foundation
import Observation
import UniformTypeIdentifiers

/// State and actions for Settings > Import & Export.
@MainActor
@Observable
public final class ImportExportModel {
    public struct PendingImport: Identifiable, Equatable {
        public let id = UUID()
        public let source: ImportSource
        public let files: [ImportFile]
        public let preview: ImportPreview
        public let isMacTextReplacements: Bool
    }

    public struct PendingRestore: Identifiable, Equatable {
        public let id = UUID()
        public let data: Data
        public let fileName: String
    }

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored public var onDataChanged: (@MainActor () -> Void)?

    public var pendingImport: PendingImport?
    public var pendingRestore: PendingRestore?
    public var statusMessage: String?
    public var errorMessage: String?
    public var isBusy = false

    public init(core: CoreClient) {
        self.core = core
    }

    public func detach() {
        core = UnavailableCore()
    }

    /// Converts binary macOS property lists to XML before sending to the core.
    nonisolated public static func normalizePlistIfNeeded(_ data: Data, fileName: String) -> Data {
        guard fileName.lowercased().hasSuffix(".plist") else { return data }
        // Binary plists start with "bplist".
        guard data.starts(with: Data("bplist".utf8)) else { return data }
        guard let plist = try? PropertyListSerialization.propertyList(from: data, options: [], format: nil),
            let xml = try? PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0)
        else { return data }
        return xml
    }

    public func previewFiles(source: ImportSource, files: [ImportFile]) {
        errorMessage = nil
        statusMessage = nil
        let normalized = files.map { file in
            ImportFile(name: file.name, bytes: Self.normalizePlistIfNeeded(file.bytes, fileName: file.name))
        }
        do throws(FlashError) {
            let preview = try core.previewImport(source: source, files: normalized)
            let isPlist =
                source == .file
                && normalized.contains { $0.name.lowercased().hasSuffix(".plist") }
            pendingImport = PendingImport(
                source: source, files: normalized, preview: preview, isMacTextReplacements: isPlist)
        } catch {
            errorMessage = error.message
        }
    }

    public func applyPendingImport() {
        guard let pending = pendingImport else { return }
        pendingImport = nil
        errorMessage = nil
        do throws(FlashError) {
            let result = try core.applyImport(source: pending.source, files: pending.files)
            statusMessage = summaryLine(for: result.counts, verb: "Imported")
            onDataChanged?()
        } catch {
            errorMessage = error.message
        }
    }

    public func cancelPendingImport() {
        pendingImport = nil
    }

    public func exportFile(_ kind: ExportKind) throws(FlashError) -> ExportedFile {
        try core.export(kind)
    }

    public func stageRestore(data: Data, fileName: String) {
        errorMessage = nil
        statusMessage = nil
        pendingRestore = PendingRestore(data: data, fileName: fileName)
    }

    public func confirmRestore() {
        guard let pending = pendingRestore else { return }
        pendingRestore = nil
        errorMessage = nil
        do throws(FlashError) {
            let counts = try core.restoreBackup(pending.data)
            var note = summaryLine(for: counts, verb: "Restored")
            if counts.configSkipped > 0 {
                note += " (settings from another OS were skipped)"
            }
            statusMessage = note
            onDataChanged?()
        } catch {
            errorMessage = error.message
        }
    }

    public func cancelRestore() {
        pendingRestore = nil
    }

    private func summaryLine(for counts: ImportCounts, verb: String) -> String {
        var parts = ["\(verb) \(counts.added) items"]
        if counts.duplicates > 0 { parts.append("\(counts.duplicates) duplicates skipped") }
        if counts.withoutKeyword > 0 { parts.append("\(counts.withoutKeyword) without keyword") }
        if counts.invalid > 0 { parts.append("\(counts.invalid) invalid") }
        if counts.overCap > 0 { parts.append("\(counts.overCap) over cap") }
        return parts.joined(separator: ", ") + "."
    }

    // MARK: NSOpenPanel / NSSavePanel helpers

    nonisolated public static let maxImportFiles = 10_000
    nonisolated public static let maxImportBytes = 64 << 20

    public func pickImportFile() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.json, .propertyList, .yaml]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        guard let data = try? Data(contentsOf: url) else {
            errorMessage = "Could not read the selected file."
            return
        }
        previewFiles(source: .file, files: [ImportFile(name: url.lastPathComponent, bytes: data)])
    }

    public func pickTextExpanderCSV() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.commaSeparatedText]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        guard let data = try? Data(contentsOf: url) else {
            errorMessage = "Could not read the selected CSV file."
            return
        }
        previewFiles(source: .textExpanderCsv, files: [ImportFile(name: url.lastPathComponent, bytes: data)])
    }

    public func importAlfredFolder() {
        let defaultFolder = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/Alfred/Alfred.alfredpreferences/snippets")
        let folder: URL?
        if FileManager.default.fileExists(atPath: defaultFolder.path(percentEncoded: false)) {
            folder = defaultFolder
        } else {
            folder = pickFolder(prompt: "Select Alfred Snippets Folder")
        }
        guard let folder else { return }
        loadFolderOffMain(source: .alfred, folder: folder, extensions: ["json", "plist"])
    }

    public func importEspansoFolder() {
        let defaultFolder = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/espanso/match")
        let folder: URL?
        if FileManager.default.fileExists(atPath: defaultFolder.path(percentEncoded: false)) {
            folder = defaultFolder
        } else {
            folder = pickFolder(prompt: "Select Espanso Match Folder")
        }
        guard let folder else { return }
        loadFolderOffMain(source: .espanso, folder: folder, extensions: ["yml", "yaml"])
    }

    private func loadFolderOffMain(source: ImportSource, folder: URL, extensions: Set<String>) {
        isBusy = true
        errorMessage = nil
        statusMessage = nil
        Task(priority: .utility) {
            let result = await Task.detached(priority: .utility) {
                Self.collectFiles(in: folder, extensions: extensions)
            }.value
            self.isBusy = false
            switch result {
            case .success(let files):
                self.previewFiles(source: source, files: files)
            case .failure(let message):
                self.errorMessage = message.text
            }
        }
    }

    public func saveExport(_ kind: ExportKind) {
        errorMessage = nil
        statusMessage = nil
        do {
            let exported = try core.export(kind)
            let panel = NSSavePanel()
            panel.allowedContentTypes = [.json]
            panel.nameFieldStringValue = exported.fileName
            guard panel.runModal() == .OK, let url = panel.url else { return }
            try Data(exported.bytes.utf8).write(to: url, options: .atomic)
            statusMessage = "Exported to \(url.lastPathComponent)."
        } catch let error as FlashError {
            errorMessage = error.message
        } catch {
            errorMessage = "Could not write the export file."
        }
    }

    public func pickRestoreBackup() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        guard let data = try? Data(contentsOf: url) else {
            errorMessage = "Could not read the backup file."
            return
        }
        stageRestore(data: data, fileName: url.lastPathComponent)
    }

    private func pickFolder(prompt: String) -> URL? {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.treatsFilePackagesAsDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = prompt
        return panel.runModal() == .OK ? panel.url : nil
    }

    private struct FolderReadError: Error, Sendable {
        let text: String
    }

    nonisolated private static func collectFiles(
        in folder: URL, extensions: Set<String>
    ) -> Result<[ImportFile], FolderReadError> {
        guard
            let enumerator = FileManager.default.enumerator(
                at: folder, includingPropertiesForKeys: [.isRegularFileKey], options: [.skipsHiddenFiles])
        else { return .success([]) }
        let basePath = folder.path(percentEncoded: false)
        var out: [ImportFile] = []
        var totalBytes = 0
        for case let url as URL in enumerator {
            guard extensions.contains(url.pathExtension.lowercased()) else { continue }
            if out.count >= maxImportFiles {
                return .failure(
                    FolderReadError(text: "Too many files in the selected folder (limit \(maxImportFiles))."))
            }
            guard let data = try? Data(contentsOf: url) else { continue }
            let full = url.path(percentEncoded: false)
            let rel =
                full.hasPrefix(basePath + "/") ? String(full.dropFirst(basePath.count + 1)) : url.lastPathComponent
            let normalized = normalizePlistIfNeeded(data, fileName: rel)
            totalBytes += normalized.count
            if totalBytes > maxImportBytes {
                return .failure(FolderReadError(text: "Selected folder exceeds the 64 MiB import limit."))
            }
            out.append(ImportFile(name: rel, bytes: normalized))
        }
        return .success(out)
    }
}
