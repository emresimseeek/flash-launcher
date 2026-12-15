import AppKit
import FlashCore
import Foundation
import Observation
import UniformTypeIdentifiers

/// Sub-tabs inside Settings > AI.
public enum AiSettingsTab: String, CaseIterable, Hashable, Sendable {
    case providers
    case presets
    case behavior
    case personalization

    public var title: String {
        switch self {
        case .providers: return "Providers & Models"
        case .presets: return "Presets & Commands"
        case .behavior: return "Shortcuts & Behavior"
        case .personalization: return "Personalization"
        }
    }
}

/// Auto-save indicator state for debounced Personalization text fields.
public enum AiAutoSaveState: Equatable, Sendable {
    case idle
    case saving
    case saved
}

/// The custom AI Command / Preset being added or edited in Settings > AI.
public struct AiCommandDraft: Equatable, Sendable {
    public var id: String = ""
    public var title: String = ""
    public var prompt: String = ""
    public var provider: String = ""
    public var model: String = ""
    public var temperature: String = ""
    public var slug: String = ""
    public var outputMode: String = AiCommandOutputMode.inline.rawValue

    public init() {}

    public init(_ command: AiCommand) {
        id = command.id
        title = command.title
        prompt = command.prompt
        provider = command.provider.isEmpty ? "" : AiProviderID.normalized(command.provider)
        model = command.model
        temperature = command.temperature
        slug = command.slug
        outputMode = command.resolvedOutputMode.rawValue
    }

    public static func duplicate(_ command: AiCommand) -> AiCommandDraft {
        var copy = AiCommandDraft(command)
        copy.id = ""
        copy.title = "\(command.title) Copy"
        copy.slug = copy.slug.isEmpty ? "" : "\(copy.slug)_copy"
        return copy
    }

    public var isEditing: Bool { !id.isEmpty }
    public var resolvedOutputMode: AiCommandOutputMode {
        get { .normalized(outputMode) }
        set { outputMode = newValue.rawValue }
    }
}

/// Settings > AI: `[ai]`, `[ai_routing]`, live provider probing & model discovery, Keychain keys,
/// AI Presets/Commands, shortcuts, personalization, and local memory.
/// Every write goes through the core; typed keys are sent once and dropped immediately.
@MainActor
@Observable
public final class AiSettingsModel {
    public static let temperatures = ["0.0", "0.2", "0.4", "0.7", "1.0", "1.1", "1.3", "1.6", "2.0"]
    public static let reasoningEfforts = ["low", "medium", "high"]
    public static let maxMemories = 200

    @ObservationIgnored private var core: CoreClient
    /// Writes the exported JSON somewhere; a save panel unless a test swaps it.
    @ObservationIgnored public var exportHandler: @MainActor (_ json: String) -> Bool
    /// Reads JSON to import; an open panel unless a test swaps it.
    @ObservationIgnored public var importHandler: @MainActor () -> String?
    /// The text fields as last read from the core, so a reload leaves a field the user is still
    /// editing alone: saving one field reloads `[ai]`, which must not wipe another's draft.
    @ObservationIgnored private var loadedText: [String: String] = [:]
    @ObservationIgnored private var hasLoaded = false
    @ObservationIgnored private var hasAutoProbed = false
    @ObservationIgnored private var profileDebounceTask: Task<Void, Never>?
    @ObservationIgnored private var systemPromptDebounceTask: Task<Void, Never>?

    public var selectedTab: AiSettingsTab = .providers

    // `[ai]`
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

    // `[ai_routing]` & selection fallback
    public var quickProvider = ""
    public var quickModel = ""
    public var quickPrefixEnabled = true
    public var quickInlineMode = true
    public var customOpenAIName = "Custom OpenAI"
    public var customOpenAIURL = ""
    public var chatPinned = false
    public var chatSendOnEnter = true
    public var autoMcpTools = true
    public var mcpAllowReadonlySession = false
    public var selectionCopyFallback = false

    // Live workspace state
    public var providers: [AiProviderStatus] = []
    public var models: [AiModelInfo] = []
    /// What the user is typing per cloud provider; emptied as soon as it is saved.
    public var keyInputs: [String: String] = [:]
    public var commands: [AiCommand] = []
    public var draft = AiCommandDraft()
    public var isPresetSheetPresented = false
    public var inspectedBuiltin: AiCommand?
    public var memories: [AiMemory] = []
    public var memoryInput = ""
    public var quickHistoryCount = 0

    // Probing & feedback
    public var isDiscovering = false
    public var testingProviders: Set<String> = []
    public var fetchingProviders: Set<String> = []
    public var testResults: [String: ProviderTestResult] = [:]
    public var reachableLocal: [String] = []
    public var discoveryText: String?
    public var errorText: String?
    public var noticeText: String?
    public var profileSaveState: AiAutoSaveState = .idle
    public var systemPromptSaveState: AiAutoSaveState = .idle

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

    /// Called when Settings > AI appears: reloads state and auto-probes local engines/CLIs once.
    public func probeOnAppear() {
        reload()
        guard !hasAutoProbed else { return }
        hasAutoProbed = true
        detectLocalModels()
    }

    public func detach() {
        profileDebounceTask?.cancel()
        profileDebounceTask = nil
        systemPromptDebounceTask?.cancel()
        systemPromptDebounceTask = nil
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

        quickProvider = normalizedOptionalProvider(core.stringSetting("ai_routing.quick_provider") ?? "")
        quickModel = (core.stringSetting("ai_routing.quick_model") ?? "").trimmingCharacters(
            in: .whitespacesAndNewlines)
        quickPrefixEnabled = core.boolSetting("ai_routing.quick_prefix_enabled") ?? true
        quickInlineMode = core.boolSetting("ai_routing.quick_inline_mode") ?? true
        let rawCustomName = adopt("ai_routing.custom_openai_name", current: customOpenAIName)
        customOpenAIName =
            rawCustomName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? "Custom OpenAI" : rawCustomName
        customOpenAIURL = adopt("ai_routing.custom_openai_url", current: customOpenAIURL)
        chatPinned = core.boolSetting("ai_routing.chat_pinned") ?? false
        chatSendOnEnter = core.boolSetting("ai_routing.chat_send_on_enter") ?? true
        autoMcpTools = core.boolSetting("ai_routing.auto_mcp_tools") ?? true
        mcpAllowReadonlySession = core.boolSetting("ai_routing.mcp_allow_readonly_session") ?? false
        selectionCopyFallback = core.boolSetting("text.copy_fallback") ?? false
        reloadWorkspace()
    }

    /// The core's value of a text setting, unless the field holds an edit not saved yet.
    private func adopt(_ key: String, current: String) -> String {
        let fresh = core.stringSetting(key) ?? ""
        let edited = loadedText[key].map { $0 != current } ?? false
        loadedText[key] = fresh
        return edited ? current : fresh
    }

    private func normalizedOptionalProvider(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "" : AiProviderID.normalized(trimmed)
    }

    /// `.aiChanged`: providers, models, commands and memories; the typed fields stay as they are.
    public func reloadWorkspace() {
        if let json = try? core.aiStateJSON(), let state = AiJSON.decode(AiState.self, json) {
            providers = state.providers
            models = state.models
            quickHistoryCount = state.counts.quickHistory
            reachableLocal = state.providers.filter { $0.isLocal && $0.reachable }.map {
                AiProviderID.normalized($0.id)
            }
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

    // MARK: Derived provider & model views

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

    public var localProviders: [AiProviderStatus] {
        let byID = Dictionary(uniqueKeysWithValues: providers.map { (AiProviderID.normalized($0.id), $0) })
        return AiProviderID.local.map { id in
            byID[id]
                ?? AiProviderStatus(
                    id: id, name: AiProviderID.displayName(id), isLocal: true, baseUrl: localURL(for: id),
                    hasKey: true, isCli: false, reachable: false)
        }
    }

    public var cloudProviders: [AiProviderStatus] {
        let byID = Dictionary(uniqueKeysWithValues: providers.map { (AiProviderID.normalized($0.id), $0) })
        return AiProviderID.cloud.map { id in
            byID[id]
                ?? AiProviderStatus(
                    id: id,
                    name: id == AiProviderID.customOpenAI ? customOpenAIName : AiProviderID.displayName(id),
                    isLocal: false, baseUrl: id == AiProviderID.customOpenAI ? customOpenAIURL : "",
                    hasKey: false, isCli: false)
        }
    }

    public var readyProviders: [AiProviderStatus] {
        providers.filter(\.isReady)
    }

    /// Only models served by ready / installed / configured providers.
    public var readyModels: [AiModelInfo] {
        let ready = readyProviders
        let readyIDs = Set(ready.map { AiProviderID.normalized($0.id) })
        let localWithDiscovered = Set(
            ready.filter(\.isLocal).map { AiProviderID.normalized($0.id) }.filter { pid in
                models.contains { $0.providerID == pid && $0.localDiscovered }
            }
        )
        return models.filter { model in
            guard readyIDs.contains(model.providerID) else { return false }
            if localWithDiscovered.contains(model.providerID) {
                return model.localDiscovered
            }
            return true
        }
    }

    public func providerStatus(_ id: String) -> AiProviderStatus? {
        let norm = AiProviderID.normalized(id)
        return providers.first { AiProviderID.normalized($0.id) == norm }
    }

    public func displayName(for providerID: String) -> String {
        let norm = AiProviderID.normalized(providerID)
        if norm == AiProviderID.customOpenAI {
            let trimmed = customOpenAIName.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? AiProviderID.displayName(norm) : trimmed
        }
        return AiProviderID.displayName(norm)
    }

    public func models(for providerID: String) -> [AiModelInfo] {
        let norm = AiProviderID.normalized(providerID)
        let matching = models.filter { $0.providerID == norm }
        if AiProviderID.isLocal(norm) {
            let discovered = matching.filter(\.localDiscovered)
            return discovered.isEmpty ? matching : discovered
        }
        return matching
    }

    /// Models of the chosen default provider, with the saved model kept even when no list has it.
    public var modelsForDefaultProvider: [String] {
        var ids = models(for: defaultProvider).map(\.id)
        if !defaultModel.isEmpty, !ids.contains(defaultModel) { ids.insert(defaultModel, at: 0) }
        return ids
    }

    public func hasKey(_ provider: String) -> Bool {
        providerStatus(provider)?.hasKey ?? false
    }

    public func localURL(for provider: String) -> String {
        switch AiProviderID.normalized(provider) {
        case AiProviderID.ollama: return ollamaURL
        case AiProviderID.lmStudio: return lmStudioURL
        case AiProviderID.mlx: return mlxURL
        default: return ""
        }
    }

    // MARK: General & Model Routing

    public func setEnabled(_ on: Bool) {
        if write("ai.enabled", TomlList.encodeBool(on)) { isEnabled = on }
    }

    public func setQuickAiTab(_ on: Bool) {
        if write("ai.quick_ai_tab", TomlList.encodeBool(on)) { quickAiTab = on }
    }

    public func useAsDefaultProvider(_ provider: String) {
        setDefaultProvider(provider)
        noticeText = "\(displayName(for: provider)) set as Default Chat provider"
    }

    public func useForQuickAI(_ provider: String) {
        let id = AiProviderID.normalized(provider)
        let firstModel = models(for: id).first?.id ?? ""
        setQuickRoute(provider: id, model: firstModel)
        noticeText = "\(displayName(for: id)) set as Quick AI provider"
    }

    public func setDefaultProvider(_ provider: String) {
        let id = AiProviderID.normalized(provider)
        guard write("ai.default_provider", TomlList.encodeString(id)) else { return }
        defaultProvider = id
        if let first = models(for: id).first, first.id != defaultModel {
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

    public func setChatRoute(provider: String, model: String) {
        let id = AiProviderID.normalized(provider)
        let trimmedModel = model.trimmingCharacters(in: .whitespacesAndNewlines)
        guard write("ai.default_provider", TomlList.encodeString(id)) else { return }
        defaultProvider = id
        if !trimmedModel.isEmpty, write("ai.default_model", TomlList.encodeString(trimmedModel)) {
            defaultModel = trimmedModel
        }
    }

    public func setQuickRoute(provider: String, model: String) {
        let normProvider = normalizedOptionalProvider(provider)
        let trimmedModel = normProvider.isEmpty ? "" : model.trimmingCharacters(in: .whitespacesAndNewlines)
        guard write("ai_routing.quick_provider", TomlList.encodeString(normProvider)) else { return }
        quickProvider = normProvider
        if write("ai_routing.quick_model", TomlList.encodeString(trimmedModel)) {
            quickModel = trimmedModel
        }
    }

    public func setQuickPrefixEnabled(_ on: Bool) {
        if write("ai_routing.quick_prefix_enabled", TomlList.encodeBool(on)) { quickPrefixEnabled = on }
    }

    public func setQuickInlineMode(_ on: Bool) {
        if write("ai_routing.quick_inline_mode", TomlList.encodeBool(on)) { quickInlineMode = on }
    }

    public func setChatPinned(_ on: Bool) {
        if write("ai_routing.chat_pinned", TomlList.encodeBool(on)) { chatPinned = on }
    }

    public func setChatSendOnEnter(_ on: Bool) {
        if write("ai_routing.chat_send_on_enter", TomlList.encodeBool(on)) { chatSendOnEnter = on }
    }

    public func setAutoMcpTools(_ on: Bool) {
        if write("ai_routing.auto_mcp_tools", TomlList.encodeBool(on)) { autoMcpTools = on }
    }

    public func setMcpAllowReadonlySession(_ on: Bool) {
        if write("ai_routing.mcp_allow_readonly_session", TomlList.encodeBool(on)) {
            mcpAllowReadonlySession = on
        }
    }

    public func setSelectionCopyFallback(_ on: Bool) {
        if write("text.copy_fallback", TomlList.encodeBool(on)) { selectionCopyFallback = on }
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

    // MARK: Local & Custom Endpoints

    /// Local engines are only ever reached on this Mac; the core refuses anything else too.
    public static func isLoopbackURL(_ raw: String) -> Bool {
        guard let url = URL(string: raw.trimmingCharacters(in: .whitespaces)), url.scheme == "http",
            let host = url.host()?.lowercased()
        else { return false }
        return host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]"
    }

    /// Custom OpenAI-compatible URLs must be empty (cleared) or HTTPS targeting a public host.
    public static func isValidCustomOpenAIURL(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return true }
        guard let url = URL(string: trimmed), url.scheme?.lowercased() == "https",
            let host = url.host()?.lowercased(), !host.isEmpty
        else { return false }
        return host != "localhost" && host != "127.0.0.1" && host != "::1"
    }

    public func saveLocalURL(_ provider: String) {
        let (key, value): (String, String)
        switch AiProviderID.normalized(provider) {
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
        if write(key, TomlList.encodeString(trimmed)) {
            loadedText[key] = trimmed
            noticeText = "\(AiProviderID.displayName(provider)) URL saved"
        }
    }

    @discardableResult
    public func saveCustomOpenAI() -> Bool {
        let trimmedName = customOpenAIName.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveName = trimmedName.isEmpty ? "Custom OpenAI" : trimmedName
        let trimmedURL = customOpenAIURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard Self.isValidCustomOpenAIURL(trimmedURL) else {
            errorText = "Custom OpenAI URL must be an HTTPS URL targeting a valid public host"
            return false
        }
        guard write("ai_routing.custom_openai_name", TomlList.encodeString(effectiveName)) else { return false }
        guard write("ai_routing.custom_openai_url", TomlList.encodeString(trimmedURL)) else { return false }
        customOpenAIName = effectiveName
        customOpenAIURL = trimmedURL
        loadedText["ai_routing.custom_openai_name"] = effectiveName
        loadedText["ai_routing.custom_openai_url"] = trimmedURL
        noticeText = trimmedURL.isEmpty ? "Custom OpenAI endpoint cleared" : "\(effectiveName) endpoint saved"
        reloadWorkspace()
        return true
    }

    // MARK: Live Probing & Discovery

    /// Asks every local engine and CLI binary for status/models off the main thread.
    public func detectLocalModels() {
        guard !isDiscovering else { return }
        isDiscovering = true
        discoveryText = "Probing local engines and CLIs\u{2026}"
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
            let reachableHTTP = self.reachableLocal.filter { AiProviderID.isLocal($0) }
            if !reachableHTTP.isEmpty {
                parts.append(
                    "\(local) models on \(reachableHTTP.map(AiProviderID.displayName).joined(separator: ", "))"
                )
            }
            self.discoveryText =
                parts.isEmpty
                ? "No local engines or agent CLIs detected. Start Ollama / LM Studio or install claude, codex, or agy."
                : "Detected " + parts.joined(separator: " \u{00B7} ")
            self.reloadWorkspace()
        }
    }

    /// Runs a live connection test for `provider` off the main thread and records latency/status.
    public func testProvider(_ provider: String, baseURL: String? = nil) {
        let norm = AiProviderID.normalized(provider)
        guard !testingProviders.contains(norm) else { return }
        testingProviders.insert(norm)
        let core = self.core
        let fields = AiJSON.nonEmpty([("provider", norm), ("base_url", baseURL)])
        let json = AiJSON.command("test_provider", fields)
        Task { @MainActor [weak self] in
            let outcome: (reply: String?, error: String?) = await Task.detached(priority: .userInitiated) {
                do {
                    return (try core.aiCommandJSON(json), nil)
                } catch let err as FlashError {
                    return (nil, err.message)
                } catch {
                    return (nil, error.localizedDescription)
                }
            }.value
            guard let self else { return }
            self.testingProviders.remove(norm)
            self.applyTestOutcome(norm, reply: outcome.reply, error: outcome.error)
        }
    }

    /// Synchronous test helper used by deterministic unit tests.
    @discardableResult
    public func testProviderSync(_ provider: String, baseURL: String? = nil) -> ProviderTestResult? {
        let norm = AiProviderID.normalized(provider)
        let fields = AiJSON.nonEmpty([("provider", norm), ("base_url", baseURL)])
        let json = AiJSON.command("test_provider", fields)
        do {
            return applyTestOutcome(norm, reply: try core.aiCommandJSON(json), error: nil)
        } catch {
            return applyTestOutcome(norm, reply: nil, error: error.message)
        }
    }

    @discardableResult
    private func applyTestOutcome(_ norm: String, reply: String?, error: String?) -> ProviderTestResult? {
        if let error {
            errorText = error
            return nil
        }
        guard let reply, let parsed = AiJSON.decode(AiProviderTestReply.self, reply) else { return nil }
        testResults[norm] = parsed.result
        if let refreshed = parsed.providers, !refreshed.isEmpty {
            providers = refreshed
        }
        errorText = nil
        noticeText =
            parsed.result.ok
            ? "\(displayName(for: norm)) connected (\(parsed.result.latencyMs) ms)"
            : "\(displayName(for: norm)): \(parsed.result.message)"
        reloadWorkspace()
        return parsed.result
    }

    /// Live-fetches models for one provider (or all configured providers when `provider == nil`).
    public func fetchModels(_ provider: String? = nil, baseURL: String? = nil) {
        let norm = provider.map(AiProviderID.normalized)
        let key = norm ?? "all"
        guard !fetchingProviders.contains(key) else { return }
        fetchingProviders.insert(key)
        let core = self.core
        let fields = AiJSON.nonEmpty([("provider", norm), ("base_url", baseURL)])
        let json = AiJSON.command("fetch_models", fields)
        Task { @MainActor [weak self] in
            let outcome: (reply: String?, error: String?) = await Task.detached(priority: .userInitiated) {
                do {
                    return (try core.aiCommandJSON(json), nil)
                } catch let err as FlashError {
                    return (nil, err.message)
                } catch {
                    return (nil, error.localizedDescription)
                }
            }.value
            guard let self else { return }
            self.fetchingProviders.remove(key)
            self.applyFetchOutcome(norm, reply: outcome.reply, error: outcome.error)
        }
    }

    /// Synchronous fetch helper used by deterministic unit tests.
    @discardableResult
    public func fetchModelsSync(_ provider: String? = nil, baseURL: String? = nil) -> AiFetchModelsResult? {
        let norm = provider.map(AiProviderID.normalized)
        let fields = AiJSON.nonEmpty([("provider", norm), ("base_url", baseURL)])
        let json = AiJSON.command("fetch_models", fields)
        do {
            return applyFetchOutcome(norm, reply: try core.aiCommandJSON(json), error: nil)
        } catch {
            return applyFetchOutcome(norm, reply: nil, error: error.message)
        }
    }

    @discardableResult
    private func applyFetchOutcome(_ norm: String?, reply: String?, error: String?) -> AiFetchModelsResult? {
        if let error {
            errorText = error
            return nil
        }
        guard let reply, let parsed = AiJSON.decode(AiFetchModelsResult.self, reply) else { return nil }
        providers = parsed.providers
        models = parsed.models
        if let norm, let status = parsed.providers.first(where: { AiProviderID.normalized($0.id) == norm }) {
            testResults[norm] = ProviderTestResult(
                ok: status.reachable,
                latencyMs: status.latencyMs ?? 0,
                modelCount: status.modelCount,
                errorKind: status.lastErrorKind ?? (status.reachable ? "ok" : "network"),
                message: status.lastMessage ?? ""
            )
        }
        if let firstError = parsed.errors.first {
            errorText = "\(displayName(for: firstError.provider)): \(firstError.error)"
        } else {
            errorText = nil
            let total = parsed.fetched.reduce(0) { $0 + $1.count }
            if let norm {
                noticeText = "Fetched \(total) models from \(displayName(for: norm))"
            } else {
                noticeText = "Fetched \(total) models across \(parsed.fetched.count) provider(s)"
            }
        }
        return parsed
    }

    // MARK: API keys

    /// Sends the typed key to the core, which stores it in the Keychain; the field is cleared
    /// whatever happens, so the key never stays in memory longer than the call.
    public func saveKey(_ provider: String) {
        let norm = AiProviderID.normalized(provider)
        let key = (keyInputs[norm] ?? keyInputs[provider] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        keyInputs[norm] = nil
        keyInputs[provider] = nil
        guard !key.isEmpty else {
            errorText = "Paste an API key first"
            return
        }
        guard command(AiJSON.command("set_api_key", ["provider": norm, "api_key": key])) != nil else { return }
        testResults[norm] = nil
        noticeText = "\(displayName(for: norm)) key saved in Keychain"
        reloadWorkspace()
    }

    public func removeKey(_ provider: String) {
        let norm = AiProviderID.normalized(provider)
        keyInputs[norm] = nil
        keyInputs[provider] = nil
        guard command(AiJSON.command("delete_api_key", ["provider": norm])) != nil else { return }
        testResults[norm] = nil
        noticeText = "\(displayName(for: norm)) key removed"
        reloadWorkspace()
    }

    // MARK: Presets & Custom Commands

    public static func validate(_ draft: AiCommandDraft) -> String? {
        if draft.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "Give the command a title" }
        if draft.prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "Write the command's prompt" }
        if !draft.temperature.isEmpty, !isValidTemperature(draft.temperature) {
            return "Temperature is a number from 0.0 to 2.0"
        }
        return nil
    }

    public func startNewPreset() {
        errorText = nil
        draft = AiCommandDraft()
        isPresetSheetPresented = true
    }

    public func edit(_ command: AiCommand) {
        guard !command.isBuiltin else { return }
        errorText = nil
        draft = AiCommandDraft(command)
        isPresetSheetPresented = true
    }

    public func duplicateAsCustom(_ command: AiCommand) {
        errorText = nil
        inspectedBuiltin = nil
        draft = AiCommandDraft.duplicate(command)
        isPresetSheetPresented = true
    }

    public func cancelDraft() {
        draft = AiCommandDraft()
        isPresetSheetPresented = false
    }

    @discardableResult
    public func saveDraft() -> Bool {
        if let problem = Self.validate(draft) {
            errorText = problem
            return false
        }
        var fields = AiJSON.nonEmpty([
            ("id", draft.id),
            ("provider", draft.provider.isEmpty ? nil : AiProviderID.normalized(draft.provider)),
            ("model", draft.model),
            ("temperature", draft.temperature),
            ("slug", draft.slug),
        ])
        fields["title"] = draft.title.trimmingCharacters(in: .whitespacesAndNewlines)
        fields["prompt"] = draft.prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        fields["output_mode"] = AiCommandOutputMode.normalized(draft.outputMode).rawValue
        guard command(AiJSON.command("command_save", fields)) != nil else { return false }
        noticeText = draft.isEditing ? "Preset updated" : "Preset added"
        draft = AiCommandDraft()
        isPresetSheetPresented = false
        reloadWorkspace()
        return true
    }

    public func deleteCommand(_ id: String) {
        guard command(AiJSON.command("command_delete", ["id": id])) != nil else { return }
        if draft.id == id {
            draft = AiCommandDraft()
            isPresetSheetPresented = false
        }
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

    // MARK: Profile, System Prompt & Memory

    public func scheduleProfileAutoSave() {
        profileDebounceTask?.cancel()
        profileSaveState = .saving
        profileDebounceTask = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: AiMetrics.debounceNanoseconds)
            guard !Task.isCancelled, let self else { return }
            if self.write("ai.profile", TomlList.encodeString(self.profile)) {
                self.loadedText["ai.profile"] = self.profile
                self.profileSaveState = .saved
            } else {
                self.profileSaveState = .idle
            }
        }
    }

    public func scheduleSystemPromptAutoSave() {
        systemPromptDebounceTask?.cancel()
        systemPromptSaveState = .saving
        systemPromptDebounceTask = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: AiMetrics.debounceNanoseconds)
            guard !Task.isCancelled, let self else { return }
            if self.write("ai.system_prompt", TomlList.encodeString(self.systemPrompt)) {
                self.loadedText["ai.system_prompt"] = self.systemPrompt
                self.systemPromptSaveState = .saved
            } else {
                self.systemPromptSaveState = .idle
            }
        }
    }

    public func saveProfile() {
        profileDebounceTask?.cancel()
        if write("ai.profile", TomlList.encodeString(profile)) {
            loadedText["ai.profile"] = profile
            profileSaveState = .saved
            noticeText = "Profile saved"
        }
    }

    public func saveSystemPrompt() {
        systemPromptDebounceTask?.cancel()
        if write("ai.system_prompt", TomlList.encodeString(systemPrompt)) {
            loadedText["ai.system_prompt"] = systemPrompt
            systemPromptSaveState = .saved
            noticeText = "System prompt saved"
        }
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

    public func clearQuickHistory() {
        guard command(AiJSON.command("quick_history_clear")) != nil else { return }
        quickHistoryCount = 0
        noticeText = "Quick AI history cleared"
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
