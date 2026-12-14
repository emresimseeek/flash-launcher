import AppKit
import FlashCore
import Foundation
import Observation
import UniformTypeIdentifiers

/// The custom AI Command being added or edited in Settings > AI.
public struct AiCommandDraft: Equatable, Sendable {
    public var id: String = ""
    public var title: String = ""
    public var prompt: String = ""
    public var provider: String = ""
    public var model: String = ""
    public var temperature: String = ""

    public init() {}

    public init(_ command: AiCommand) {
        id = command.id
        title = command.title
        prompt = command.prompt
        provider = AiProviderID.normalized(command.provider)
        model = command.model
        temperature = command.temperature
    }

    public var isEditing: Bool { !id.isEmpty }
}

/// Settings > AI: `[ai]`, the providers and their Keychain keys, AI Commands, profile and memory.
/// Every write goes through the core, which validates it; a typed key is sent once and then
/// dropped, and the page only ever shows whether one is saved.
@MainActor
@Observable
public final class AiSettingsModel {
    public static let temperatures = ["0.0", "0.2", "0.4", "0.7", "1.0", "1.3", "1.6", "2.0"]
    public static let reasoningEfforts = ["low", "medium", "high"]

    @ObservationIgnored private var core: CoreClient
    /// Writes the exported JSON somewhere; a save panel unless a test swaps it.
    @ObservationIgnored public var exportHandler: @MainActor (_ json: String) -> Bool
    /// Reads JSON to import; an open panel unless a test swaps it.
    @ObservationIgnored public var importHandler: @MainActor () -> String?
    /// The text fields as last read from the core, so a reload leaves a field the user is still
    /// editing alone: saving one field reloads `[ai]`, which must not wipe another's draft.
    @ObservationIgnored private var loadedText: [String: String] = [:]

    public var isEnabled = true
    public var quickAiTab = false
    public var defaultProvider = AiProviderID.ollama
    public var defaultModel = ""
    public var temperature = "0.7"
    public var reasoningEffort = "medium"
    public var ollamaURL = ""
    public var lmStudioURL = ""
    public var mlxURL = ""
    public var profile = ""
    public var systemPrompt = ""
    public var memoryEnabled = false

    public var providers: [AiProviderStatus] = []
    public var models: [AiModelInfo] = []
    /// What the user is typing per cloud provider; emptied as soon as it is saved.
    public var keyInputs: [String: String] = [:]
    public var commands: [AiCommand] = []
    public var draft = AiCommandDraft()
    public var memories: [AiMemory] = []
    public var memoryInput = ""
    public var isDiscovering = false
    public var reachableLocal: [String] = []
    public var discoveryText: String?
    public var errorText: String?
    public var noticeText: String?
    @ObservationIgnored private var hasLoaded = false

    public init(core: CoreClient, deferLoad: Bool = false) {
        self.core = core
        exportHandler = Self.saveWithPanel
        importHandler = Self.openWithPanel
        if !deferLoad {
            reload()
        }
    }

    public func ensureLoaded() {
        guard !hasLoaded else { return }
        reload()
    }

    public func detach() {
        core = UnavailableCore()
        keyInputs = [:]
    }

    public func reload() {
        hasLoaded = true
        isEnabled = core.boolSetting("ai.enabled") ?? true
        quickAiTab = core.boolSetting("ai.quick_ai_tab") ?? false
        defaultProvider = AiProviderID.normalized(core.stringSetting("ai.default_provider") ?? AiProviderID.ollama)
        defaultModel = core.stringSetting("ai.default_model") ?? ""
        temperature = core.stringSetting("ai.temperature") ?? "0.7"
        reasoningEffort = core.stringSetting("ai.reasoning_effort") ?? "medium"
        ollamaURL = adopt("ai.ollama_url", current: ollamaURL)
        lmStudioURL = adopt("ai.lmstudio_url", current: lmStudioURL)
        mlxURL = adopt("ai.mlx_url", current: mlxURL)
        profile = adopt("ai.profile", current: profile)
        systemPrompt = adopt("ai.system_prompt", current: systemPrompt)
        memoryEnabled = core.boolSetting("ai.memory_enabled") ?? false
        reloadWorkspace()
    }

    /// The core's value of a text setting, unless the field holds an edit not saved yet.
    private func adopt(_ key: String, current: String) -> String {
        let fresh = core.stringSetting(key) ?? ""
        let edited = loadedText[key].map { $0 != current } ?? false
        loadedText[key] = fresh
        return edited ? current : fresh
    }

    /// `.aiChanged`: providers, models, commands and memories; the typed fields stay as they are.
    public func reloadWorkspace() {
        if let json = try? core.aiStateJSON(), let state = AiJSON.decode(AiState.self, json) {
            providers = state.providers
            models = state.models
        }
        if let json = try? core.aiCommandJSON(AiJSON.command("command_list")),
            let reply = AiJSON.decode(AiCommandsReply.self, json)
        {
            commands = reply.commands
        }
        if let json = try? core.aiCommandJSON(AiJSON.command("memory_list")),
            let reply = AiJSON.decode(AiMemoriesReply.self, json)
        {
            memories = reply.memories
        }
    }

    public var customCommands: [AiCommand] { commands.filter { !$0.isBuiltin } }
    public var builtinCommands: [AiCommand] { commands.filter(\.isBuiltin) }
    public var cliProviders: [AiProviderStatus] {
        let byID = Dictionary(uniqueKeysWithValues: providers.map { (AiProviderID.normalized($0.id), $0) })
        return AiProviderID.cli.map { id in
            byID[id]
                ?? AiProviderStatus(
                    id: id, name: AiProviderID.displayName(id), isLocal: false, baseUrl: "", hasKey: true,
                    isCli: true, cliInstalled: false, cliVersion: nil)
        }
    }
    public var cloudProviders: [AiProviderStatus] { providers.filter { !$0.isLocal && !$0.isCli } }

    public func useAsDefaultProvider(_ provider: String) {
        setDefaultProvider(provider)
        noticeText = "\(AiProviderID.displayName(provider)) set as default AI provider"
    }

    /// Models of the chosen default provider, with the saved model kept even when no list has it.
    public var modelsForDefaultProvider: [String] {
        var ids = models.filter { $0.providerID == defaultProvider }.map(\.id)
        if !defaultModel.isEmpty, !ids.contains(defaultModel) { ids.insert(defaultModel, at: 0) }
        return ids
    }

    public func hasKey(_ provider: String) -> Bool {
        providers.first { AiProviderID.normalized($0.id) == provider }?.hasKey ?? false
    }

    // MARK: General

    public func setEnabled(_ on: Bool) {
        if write("ai.enabled", TomlList.encodeBool(on)) { isEnabled = on }
    }

    public func setQuickAiTab(_ on: Bool) {
        if write("ai.quick_ai_tab", TomlList.encodeBool(on)) { quickAiTab = on }
    }

    public func setDefaultProvider(_ provider: String) {
        let id = AiProviderID.normalized(provider)
        guard write("ai.default_provider", TomlList.encodeString(id)) else { return }
        defaultProvider = id
        // A model of another provider would fail at once, so the first one this provider serves
        // becomes the default until the user picks another.
        if let first = models.first(where: { $0.providerID == id }), first.id != defaultModel {
            setDefaultModel(first.id)
        }
    }

    public func setDefaultModel(_ model: String) {
        let trimmed = model.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            errorText = "Choose a model"
            return
        }
        if write("ai.default_model", TomlList.encodeString(trimmed)) { defaultModel = trimmed }
    }

    public static func isValidTemperature(_ raw: String) -> Bool {
        guard let value = Double(raw.trimmingCharacters(in: .whitespaces)), value.isFinite else { return false }
        return (0...2).contains(value)
    }

    public func setTemperature(_ raw: String) {
        guard Self.isValidTemperature(raw) else {
            errorText = "Temperature is a number from 0.0 to 2.0"
            return
        }
        if write("ai.temperature", TomlList.encodeString(raw)) { temperature = raw }
    }

    public func setReasoningEffort(_ effort: String) {
        guard Self.reasoningEfforts.contains(effort) else { return }
        if write("ai.reasoning_effort", TomlList.encodeString(effort)) { reasoningEffort = effort }
    }

    // MARK: Local endpoints

    /// Local engines are only ever reached on this Mac; the core refuses anything else too.
    public static func isLoopbackURL(_ raw: String) -> Bool {
        guard let url = URL(string: raw.trimmingCharacters(in: .whitespaces)), url.scheme == "http",
            let host = url.host()?.lowercased()
        else { return false }
        return host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]"
    }

    public func saveLocalURL(_ provider: String) {
        let (key, value): (String, String)
        switch provider {
        case AiProviderID.ollama: (key, value) = ("ai.ollama_url", ollamaURL)
        case AiProviderID.lmStudio: (key, value) = ("ai.lmstudio_url", lmStudioURL)
        case AiProviderID.mlx: (key, value) = ("ai.mlx_url", mlxURL)
        default: return
        }
        let trimmed = value.trimmingCharacters(in: .whitespaces)
        guard Self.isLoopbackURL(trimmed) else {
            errorText = "A local engine URL must be http:// on this Mac (127.0.0.1 or localhost)"
            return
        }
        if write(key, TomlList.encodeString(trimmed)) { noticeText = "\(AiProviderID.displayName(provider)) URL saved" }
    }

    /// Asks every local engine for its models off the main thread; local calls only, never the web.
    public func detectLocalModels() {
        guard !isDiscovering else { return }
        isDiscovering = true
        discoveryText = "Looking for local engines\u{2026}"
        let core = self.core
        let json = AiJSON.command("discover_local_models")
        Task { @MainActor [weak self] in
            let reply = await Task.detached(priority: .userInitiated) { try? core.aiCommandJSON(json) }.value
            guard let self else { return }
            self.isDiscovering = false
            guard let reply, let found = AiJSON.decode(AiDiscoverReply.self, reply) else {
                self.discoveryText = "No local engine answered"
                return
            }
            self.reachableLocal = found.reachable.map(AiProviderID.normalized)
            if let refreshedProviders = found.providers, !refreshedProviders.isEmpty {
                self.providers = refreshedProviders
            }
            let local = found.models.filter(\.localDiscovered).count
            let installedClis = self.cliProviders.filter(\.cliInstalled).map(\.name)
            var parts: [String] = []
            if !installedClis.isEmpty {
                parts.append("CLIs: \(installedClis.joined(separator: ", "))")
            }
            if !found.reachable.isEmpty {
                parts.append(
                    "\(local) local models on \(found.reachable.map(AiProviderID.displayName).joined(separator: ", "))"
                )
            }
            self.discoveryText =
                parts.isEmpty
                ? "No local CLI agents or local HTTP engines detected. Install claude, codex, agy, or start Ollama / LM Studio."
                : "Detected " + parts.joined(separator: " \u{00B7} ")
            self.reloadWorkspace()
        }
    }

    // MARK: API keys

    /// Sends the typed key to the core, which stores it in the Keychain; the field is cleared
    /// whatever happens, so the key never stays in memory longer than the call.
    public func saveKey(_ provider: String) {
        let key = (keyInputs[provider] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        keyInputs[provider] = nil
        guard !key.isEmpty else {
            errorText = "Paste an API key first"
            return
        }
        guard command(AiJSON.command("set_api_key", ["provider": provider, "api_key": key])) != nil else { return }
        noticeText = "\(AiProviderID.displayName(provider)) key saved in Keychain"
        reloadWorkspace()
    }

    public func removeKey(_ provider: String) {
        keyInputs[provider] = nil
        guard command(AiJSON.command("delete_api_key", ["provider": provider])) != nil else { return }
        noticeText = "\(AiProviderID.displayName(provider)) key removed"
        reloadWorkspace()
    }

    // MARK: Custom commands

    public static func validate(_ draft: AiCommandDraft) -> String? {
        if draft.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "Give the command a title" }
        if draft.prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "Write the command's prompt" }
        if !draft.temperature.isEmpty, !isValidTemperature(draft.temperature) {
            return "Temperature is a number from 0.0 to 2.0"
        }
        return nil
    }

    public func edit(_ command: AiCommand) {
        guard !command.isBuiltin else { return }
        draft = AiCommandDraft(command)
    }

    public func cancelDraft() {
        draft = AiCommandDraft()
    }

    public func saveDraft() {
        if let problem = Self.validate(draft) {
            errorText = problem
            return
        }
        var fields = AiJSON.nonEmpty([
            ("id", draft.id), ("provider", draft.provider), ("model", draft.model), ("temperature", draft.temperature),
        ])
        fields["title"] = draft.title.trimmingCharacters(in: .whitespacesAndNewlines)
        fields["prompt"] = draft.prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard command(AiJSON.command("command_save", fields)) != nil else { return }
        noticeText = draft.isEditing ? "Command updated" : "Command added"
        draft = AiCommandDraft()
        reloadWorkspace()
    }

    public func deleteCommand(_ id: String) {
        guard command(AiJSON.command("command_delete", ["id": id])) != nil else { return }
        if draft.id == id { draft = AiCommandDraft() }
        reloadWorkspace()
    }

    /// The custom commands as the core's export JSON.
    public func exportJSON() -> String? {
        command(AiJSON.command("command_export"))
    }

    public func exportCommands() {
        guard let json = exportJSON() else { return }
        if exportHandler(json) { noticeText = "Exported \(customCommands.count) commands" }
    }

    @discardableResult
    public func importCommands(json: String) -> Int {
        guard let reply = command(AiJSON.command("command_import", ["json": json])),
            let imported = AiJSON.decode(AiImportReply.self, reply)?.imported
        else { return 0 }
        noticeText = "Imported \(imported) commands"
        reloadWorkspace()
        return imported
    }

    public func importCommands() {
        guard let json = importHandler() else { return }
        importCommands(json: json)
    }

    // MARK: Profile and memory

    public func saveProfile() {
        if write("ai.profile", TomlList.encodeString(profile)) { noticeText = "Profile saved" }
    }

    public func saveSystemPrompt() {
        if write("ai.system_prompt", TomlList.encodeString(systemPrompt)) { noticeText = "System prompt saved" }
    }

    public func setMemoryEnabled(_ on: Bool) {
        if write("ai.memory_enabled", TomlList.encodeBool(on)) { memoryEnabled = on }
    }

    public func addMemory() {
        let content = memoryInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !content.isEmpty else { return }
        guard command(AiJSON.command("memory_add", ["content": content])) != nil else { return }
        memoryInput = ""
        reloadWorkspace()
    }

    public func deleteMemory(_ id: String) {
        guard command(AiJSON.command("memory_delete", ["id": id])) != nil else { return }
        memories.removeAll { $0.id == id }
    }

    public func clearMemories() {
        guard command(AiJSON.command("memory_clear")) != nil else { return }
        memories = []
    }

    // MARK: Core

    private func command(_ json: String) -> String? {
        do {
            let reply = try core.aiCommandJSON(json)
            errorText = nil
            return reply
        } catch {
            errorText = error.message
            return nil
        }
    }

    private func write(_ key: String, _ fragment: String) -> Bool {
        do {
            try core.setSetting(key, fragment)
            errorText = nil
            return true
        } catch {
            errorText = error.message
            return false
        }
    }

    private static func saveWithPanel(_ json: String) -> Bool {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        panel.nameFieldStringValue = "flash-ai-commands.json"
        guard panel.runModal() == .OK, let url = panel.url else { return false }
        return (try? json.write(to: url, atomically: true, encoding: .utf8)) != nil
    }

    private static func openWithPanel() -> String? {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return nil }
        return try? String(contentsOf: url, encoding: .utf8)
    }
}
