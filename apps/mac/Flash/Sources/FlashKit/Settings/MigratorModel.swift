import AppKit
import FlashCore
import Foundation
import Observation
import UniformTypeIdentifiers

/// State and actions for the M8 30-Second Full Migrator in Settings > Import & Export.
///
/// Privacy invariant: passphrases are kept only in transient in-memory state, cleared immediately
/// after a successful apply or dismiss/detach, and NEVER logged.
@MainActor
@Observable
public final class MigratorModel {
    public static let conflictPolicies: [MigratorConflictPolicy] = MigratorConflictPolicy.allCases

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored public var onDataChanged: (@MainActor () -> Void)?

    public private(set) var formats: [MigratorFormatInfo] = []
    public private(set) var maxFileBytes: UInt64 = 16_777_216
    public var selectedFormat: String = "auto"
    public var conflictPolicy: MigratorConflictPolicy = .skip
    public var include = MigratorCategoryInclude()
    public var passphraseInput: String = ""

    public private(set) var selectedFilePath: String?
    public private(set) var selectedFileName: String?
    public private(set) var pendingContent: String?
    public private(set) var preview: MigratorPreview?
    public private(set) var lastApplyResult: MigratorApplyResult?
    public var showingPreviewSheet: Bool = false

    public var statusMessage: String?
    public var errorMessage: String?
    public var isBusy: Bool = false

    public init(core: CoreClient) {
        self.core = core
        loadFormats()
    }

    public func detach() {
        passphraseInput = ""
        selectedFilePath = nil
        selectedFileName = nil
        pendingContent = nil
        preview = nil
        showingPreviewSheet = false
        core = UnavailableCore()
    }

    /// True when either a file path or in-memory content has been selected for migration.
    public var hasInput: Bool {
        selectedFilePath != nil || pendingContent != nil
    }

    /// Format choices formatted for `StitchMenuPicker`.
    public var formatPickerOptions: [(value: String, label: String)] {
        if formats.isEmpty {
            return [("auto", "Auto-Detect Format")]
        }
        return formats.map { ($0.id, $0.label) }
    }

    /// Whether the current preview has at least one actionable write and does not need a passphrase.
    public var canApplyPreview: Bool {
        guard let preview, !preview.needsPassphrase, !isBusy else { return false }
        return preview.actionableCounts.writableTotal > 0
    }

    /// Loads supported neutral formats from the core.
    public func loadFormats() {
        guard let response = MigratorJSON.formats(from: core) else { return }
        formats = response.formats
        maxFileBytes = response.maxFileBytes
    }

    /// Loads formats once if they have not been fetched yet.
    public func loadFormatsIfNeeded() {
        if formats.isEmpty {
            loadFormats()
        }
    }

    /// Opens an `NSOpenPanel` for selecting any launcher export, archive, CSV, or `.flashbackup`.
    public func pickFile() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.item]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        setInputFile(path: url.path(percentEncoded: false), autoPreview: true, openSheet: true)
    }

    /// Stages a local file path as the migrator input and optionally runs a dry-run preview.
    public func setInputFile(path: String, autoPreview: Bool = true, openSheet: Bool = false) {
        selectedFilePath = path
        selectedFileName = URL(fileURLWithPath: path).lastPathComponent
        pendingContent = nil
        lastApplyResult = nil
        errorMessage = nil
        statusMessage = nil
        if autoPreview {
            _ = runPreview(openSheet: openSheet)
        } else {
            preview = nil
        }
    }

    /// Stages raw UTF-8 archive content (useful for pasted payloads and hermetic tests).
    public func setInputContent(
        _ content: String, label: String = "Archive Content", autoPreview: Bool = true, openSheet: Bool = false
    ) {
        pendingContent = content
        selectedFilePath = nil
        selectedFileName = label
        lastApplyResult = nil
        errorMessage = nil
        statusMessage = nil
        if autoPreview {
            _ = runPreview(openSheet: openSheet)
        } else {
            preview = nil
        }
    }

    /// Updates format selection and refreshes the active preview if an input is loaded.
    public func setFormat(_ format: String) {
        selectedFormat = format
        refreshPreviewIfLoaded()
    }

    /// Updates conflict policy and refreshes the active preview if an input is loaded.
    public func setConflictPolicy(_ policy: MigratorConflictPolicy) {
        conflictPolicy = policy
        refreshPreviewIfLoaded()
    }

    /// Updates a single category inclusion switch and refreshes the active preview if loaded.
    public func setInclude(
        snippets: Bool? = nil,
        quicklinks: Bool? = nil,
        aliases: Bool? = nil,
        hotkeys: Bool? = nil,
        windowLayouts: Bool? = nil
    ) {
        if let snippets { include.snippets = snippets }
        if let quicklinks { include.quicklinks = quicklinks }
        if let aliases { include.aliases = aliases }
        if let hotkeys { include.hotkeys = hotkeys }
        if let windowLayouts { include.windowLayouts = windowLayouts }
        refreshPreviewIfLoaded()
    }

    /// Re-runs preview when an input is already staged so counts and conflicts stay live.
    public func refreshPreviewIfLoaded() {
        guard hasInput else { return }
        _ = runPreview(openSheet: showingPreviewSheet)
    }

    /// Runs `{"op": "preview", ...}` against the core for the currently staged input.
    @discardableResult
    public func runPreview(passphrase: String? = nil, openSheet: Bool = false) -> MigratorPreview? {
        errorMessage = nil
        guard let payload = buildCommandJSON(op: "preview", passphrase: passphrase) else {
            errorMessage = "Choose a migration file first."
            return nil
        }
        isBusy = true
        defer { isBusy = false }
        do throws(FlashError) {
            let raw = try core.migratorCommandJSON(payload)
            guard let decoded = MigratorJSON.decode(MigratorPreview.self, raw) else {
                errorMessage = "Could not decode migration preview."
                return nil
            }
            preview = decoded
            if openSheet {
                showingPreviewSheet = true
            }
            return decoded
        } catch {
            preview = nil
            errorMessage = error.message
            return nil
        }
    }

    /// Runs `{"op": "apply", ...}` against the core, wipes transient passphrase state, and reloads settings.
    @discardableResult
    public func applyMigration(passphrase: String? = nil) -> MigratorApplyResult? {
        errorMessage = nil
        guard let payload = buildCommandJSON(op: "apply", passphrase: passphrase) else {
            errorMessage = "Choose a migration file first."
            return nil
        }
        isBusy = true
        defer { isBusy = false }
        do throws(FlashError) {
            let raw = try core.migratorCommandJSON(payload)
            guard let decoded = MigratorJSON.decode(MigratorApplyResult.self, raw) else {
                errorMessage = "Could not decode migration result."
                return nil
            }
            passphraseInput = ""
            lastApplyResult = decoded
            preview = nil
            showingPreviewSheet = false
            statusMessage = Self.formatApplySummary(decoded)
            onDataChanged?()
            return decoded
        } catch {
            errorMessage = error.message
            return nil
        }
    }

    /// Dismisses the preview modal and clears any typed passphrase.
    public func cancelPreview() {
        showingPreviewSheet = false
        passphraseInput = ""
    }

    /// Clears the staged file, preview, transient passphrase, and inline messages.
    public func clearSelection() {
        selectedFilePath = nil
        selectedFileName = nil
        pendingContent = nil
        preview = nil
        passphraseInput = ""
        showingPreviewSheet = false
        errorMessage = nil
    }

    /// Concise human-readable summary of a completed migration apply result.
    public static func formatApplySummary(_ result: MigratorApplyResult) -> String {
        var clauses: [String] = []
        let importedTotal = result.imported.total
        if importedTotal > 0 {
            let detail = result.imported.summaryParts.joined(separator: ", ")
            clauses.append(
                importedTotal == 1 ? "Imported 1 item (\(detail))" : "Imported \(importedTotal) items (\(detail))")
        }
        let overwrittenTotal = result.overwritten.total
        if overwrittenTotal > 0 {
            let detail = result.overwritten.summaryParts.joined(separator: ", ")
            clauses.append("overwrote \(overwrittenTotal) (\(detail))")
        }
        let skippedTotal = result.skipped.total
        if skippedTotal > 0 {
            clauses.append("skipped \(skippedTotal)")
        }
        if clauses.isEmpty {
            return "No items were changed."
        }
        var summary = clauses.joined(separator: "; ") + "."
        if !result.warnings.isEmpty {
            let suffix = result.warnings.count == 1 ? "1 warning" : "\(result.warnings.count) warnings"
            summary += " (\(suffix))"
        }
        return summary
    }

    private func buildCommandJSON(op: String, passphrase: String?) -> String? {
        var fields: [String: Any] = [
            "format": selectedFormat,
            "conflict_policy": conflictPolicy.rawValue,
            "include": include.jsonDictionary,
        ]
        if let path = selectedFilePath {
            fields["path"] = path
        } else if let content = pendingContent {
            fields["content"] = content
        } else {
            return nil
        }
        let secret = passphrase ?? passphraseInput
        if !secret.isEmpty {
            fields["passphrase"] = secret
        }
        return MigratorJSON.command(op, fields)
    }
}
