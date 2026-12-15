import AppKit
import FlashCore
import Foundation
import Observation

/// Observable state for the compact System-Wide Selection AI Palette.
/// Captures highlighted text from any app, presents ordered 1-keystroke presets + recent
/// translate languages + ad-hoc prompt, streams live results via fast Quick-AI routing,
/// and applies core-shared `clean_replacement` before Replace / Insert Below / Copy.
@MainActor
@Observable
public final class AiSelectionPaletteModel {
    /// Canonical preset ordering for Selection AI (built-ins first, followed by custom presets).
    public static let builtinOrder: [String] = [
        AiBuiltinCommand.fixSpelling,
        AiBuiltinCommand.improveWriting,
        AiBuiltinCommand.makeConcise,
        AiBuiltinCommand.professionalTone,
        AiBuiltinCommand.friendlyTone,
        AiBuiltinCommand.translate,
        AiBuiltinCommand.summarize,
        AiBuiltinCommand.explainSimply,
        AiBuiltinCommand.findBugs,
    ]

    public static let defaultTranslateLanguages = ["English", "Turkish", "German"]
    private static let recentLanguagesDefaultsKey = "flash.ai.selection.recentTranslateLanguages"

    public enum LastAction: Equatable, Sendable {
        case preset(command: AiCommand, argument: String)
        case adHoc(String)
    }

    @ObservationIgnored public let ai: AiController
    @ObservationIgnored private let defaults: UserDefaults?

    public var selection: String
    public var sourceApp: String
    public var targetBundleID: String?
    public var customPrompt = ""
    public var translateLanguage = ""
    public var showsTranslateInput = false
    public var presets: [AiCommand] = []
    public var selectedPresetID: String?
    public var recentTranslateLanguages: [String]
    public var model: AiModelInfo?
    public private(set) var streamID: UInt64?
    public private(set) var lastAction: LastAction?
    public var statusText: String?
    public var isCopied = false

    @ObservationIgnored public var onReplace: (@MainActor (_ text: String, _ bundleID: String?) -> Void)?
    @ObservationIgnored public var onInsertBelow:
        (@MainActor (_ original: String, _ insertion: String, _ bundleID: String?) -> Void)?
    @ObservationIgnored public var onContinueInChat: (@MainActor (AiChat) -> Void)?
    @ObservationIgnored public var onClose: (@MainActor () -> Void)?
    @ObservationIgnored public var onOpenSettings: (@MainActor () -> Void)?

    public init(
        ai: AiController,
        selection: String,
        sourceApp: String = "",
        targetBundleID: String? = nil,
        defaults: UserDefaults? = .standard
    ) {
        self.ai = ai
        self.selection = selection
        self.sourceApp = sourceApp
        self.targetBundleID = targetBundleID
        self.defaults = defaults
        let saved = defaults?.stringArray(forKey: Self.recentLanguagesDefaultsKey) ?? []
        self.recentTranslateLanguages =
            saved.isEmpty ? Self.defaultTranslateLanguages : Array(saved.prefix(AiMetrics.recentLanguagesLimit))
        reloadPresets()
    }

    /// Orders built-in presets in canonical Selection AI order, appending custom presets after them.
    public static func orderedPresets(from commands: [AiCommand]) -> [AiCommand] {
        let rank = Dictionary(uniqueKeysWithValues: builtinOrder.enumerated().map { ($0.element, $0.offset) })
        let builtins =
            commands
            .filter(\.isBuiltin)
            .sorted { lhs, rhs in
                let lRank = rank[lhs.id] ?? Int.max
                let rRank = rank[rhs.id] ?? Int.max
                if lRank != rRank { return lRank < rRank }
                return lhs.title.localizedCaseInsensitiveCompare(rhs.title) == .orderedAscending
            }
        let custom = commands.filter { !$0.isBuiltin }
        return builtins + custom
    }

    public func reloadPresets() {
        presets = Self.orderedPresets(from: ai.commands())
        if selectedPresetID == nil || !filteredPresets.contains(where: { $0.id == selectedPresetID }) {
            selectedPresetID = filteredPresets.first?.id
        }
    }

    public var filteredPresets: [AiCommand] {
        let needle = customPrompt.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !needle.isEmpty else { return presets }
        return presets.filter {
            $0.title.lowercased().contains(needle)
                || $0.slug.lowercased().contains(needle)
        }
    }

    public var selectedPreset: AiCommand? {
        filteredPresets.first { $0.id == selectedPresetID } ?? filteredPresets.first
    }

    public var wordCount: Int {
        selection.split { $0.isWhitespace || $0.isNewline }.count
    }

    public var selectionPreviewLine: String {
        let collapsed =
            selection
            .replacingOccurrences(of: "\n", with: " ")
            .replacingOccurrences(of: "\r", with: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if collapsed.count <= 90 { return collapsed }
        return String(collapsed.prefix(90)) + "\u{2026}"
    }

    public var reply: AiStreamState? {
        guard let streamID else { return nil }
        return ai.stream(id: streamID)
    }

    public var isStreaming: Bool { reply?.isStreaming ?? false }
    public var isActiveStream: Bool { reply?.isActive ?? false }
    public var hasReply: Bool { !(reply?.text.isEmpty ?? true) }
    public var replyText: String { reply?.text ?? "" }

    /// Canonical core-cleaned replacement string (strips surrounding code fences / whitespace).
    public var cleanedReply: String {
        ai.cleanReplacement(replyText)
    }

    public var defaultModelLabel: String {
        ai.quickDefaultModelLabel
    }

    // MARK: Navigation & Language Memory

    public func moveSelection(_ delta: Int) {
        let list = filteredPresets
        guard !list.isEmpty else { return }
        let current = list.firstIndex { $0.id == selectedPresetID } ?? 0
        selectedPresetID = list[(current + delta + list.count) % list.count].id
    }

    public func recordTranslateLanguage(_ raw: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        var updated = recentTranslateLanguages.filter {
            $0.caseInsensitiveCompare(trimmed) != .orderedSame
        }
        updated.insert(trimmed, at: 0)
        recentTranslateLanguages = Array(updated.prefix(AiMetrics.recentLanguagesLimit))
        defaults?.set(recentTranslateLanguages, forKey: Self.recentLanguagesDefaultsKey)
    }

    // MARK: Execution

    public func submitInput() {
        let trimmed = customPrompt.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
            // If input matches a single preset exactly by title or /slug, run it; otherwise run ad-hoc.
            if let exact = presets.first(where: {
                $0.title.caseInsensitiveCompare(trimmed) == .orderedSame
                    || (!$0.slug.isEmpty && "/\($0.slug)".caseInsensitiveCompare(trimmed) == .orderedSame)
            }) {
                triggerPreset(exact)
            } else {
                runAdHoc(trimmed)
            }
            return
        }
        if let preset = selectedPreset {
            triggerPreset(preset)
        }
    }

    public func triggerPreset(_ command: AiCommand) {
        if command.id == AiBuiltinCommand.translate || command.takesArgument {
            selectedPresetID = command.id
            showsTranslateInput = true
            return
        }
        runPreset(command, argument: "")
    }

    @discardableResult
    public func runTranslate(language: String) -> Bool {
        let trimmed = language.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }
        recordTranslateLanguage(trimmed)
        showsTranslateInput = false
        translateLanguage = ""
        if let cmd = presets.first(where: { $0.id == AiBuiltinCommand.translate }) {
            return runPreset(cmd, argument: trimmed)
        }
        return runAdHoc("Translate the selected text to \(trimmed). Return only the translation.")
    }

    @discardableResult
    public func runPreset(_ command: AiCommand, argument: String = "") -> Bool {
        guard ai.isEnabled else {
            statusText = "Flash AI is off: Settings > AI"
            return false
        }
        let provider = model?.providerID ?? (command.provider.isEmpty ? ai.effectiveQuickProvider : command.provider)
        let modelID = model?.id ?? (command.model.isEmpty ? ai.effectiveQuickModel : command.model)
        let request = AiAskRequest(
            commandID: command.id,
            selection: selection,
            argument: argument,
            provider: provider,
            model: modelID,
            frontApp: sourceApp
        )
        guard let snapshot = ai.ask(request) else {
            statusText = ai.errorText ?? "Flash AI could not start"
            return false
        }
        streamID = snapshot.streamId
        lastAction = .preset(command: command, argument: argument)
        showsTranslateInput = false
        statusText = nil
        isCopied = false
        return true
    }

    @discardableResult
    public func runAdHoc(_ instruction: String) -> Bool {
        let trimmed = instruction.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }
        guard ai.isEnabled else {
            statusText = "Flash AI is off: Settings > AI"
            return false
        }
        let prompt = "\(trimmed)\n\nSelected text:\n\(selection)"
        let request = AiAskRequest(
            prompt: prompt,
            selection: selection,
            provider: model?.providerID ?? ai.effectiveQuickProvider,
            model: model?.id ?? ai.effectiveQuickModel,
            frontApp: sourceApp
        )
        guard let snapshot = ai.ask(request) else {
            statusText = ai.errorText ?? "Flash AI could not start"
            return false
        }
        streamID = snapshot.streamId
        lastAction = .adHoc(trimmed)
        showsTranslateInput = false
        statusText = nil
        isCopied = false
        return true
    }

    @discardableResult
    public func retry() -> Bool {
        guard let lastAction else { return false }
        if isActiveStream { ai.cancel(streamID: streamID) }
        switch lastAction {
        case .preset(let command, let argument):
            return runPreset(command, argument: argument)
        case .adHoc(let instruction):
            return runAdHoc(instruction)
        }
    }

    // MARK: Result Actions

    public func replaceSelection() {
        guard hasReply, !isActiveStream else { return }
        let cleaned = cleanedReply
        guard !cleaned.isEmpty else { return }
        onReplace?(cleaned, targetBundleID)
    }

    public func insertBelowSelection() {
        guard hasReply, !isActiveStream else { return }
        let cleaned = cleanedReply
        guard !cleaned.isEmpty else { return }
        onInsertBelow?(selection, cleaned, targetBundleID)
    }

    public func copyResult() {
        guard hasReply else { return }
        let cleaned = cleanedReply
        AiMarkdownView.copy(cleaned.isEmpty ? replyText : cleaned)
        isCopied = true
        statusText = "Copied"
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: AiMetrics.copyResetDelay)
            guard let self else { return }
            self.isCopied = false
            if self.statusText == "Copied" { self.statusText = nil }
        }
    }

    public func continueInChat() {
        guard reply != nil else { return }
        if isActiveStream { ai.cancel(streamID: streamID) }
        guard let chat = ai.promoteQuickToChat(streamID: streamID) else {
            statusText = ai.errorText ?? "Nothing to continue yet"
            return
        }
        onContinueInChat?(chat)
    }

    public func backToPresets() {
        if isActiveStream { ai.cancel(streamID: streamID) }
        streamID = nil
        statusText = nil
    }

    @discardableResult
    public func cancelOrClose() -> Bool {
        if isActiveStream {
            ai.cancel(streamID: streamID)
            return true
        }
        if showsTranslateInput {
            showsTranslateInput = false
            return true
        }
        if reply != nil {
            backToPresets()
            return true
        }
        onClose?()
        return true
    }
}
