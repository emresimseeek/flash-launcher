import Foundation

/// The provider ids the core's settings and commands use. Model rows may spell a few of them in
/// snake case (`lm_studio`), so every id read from the core goes through `normalized(_:)`.
public enum AiProviderID {
    public static let ollama = "ollama"
    public static let lmStudio = "lmstudio"
    public static let mlx = "mlx"
    public static let claudeCli = "claude_cli"
    public static let codexCli = "codex_cli"
    public static let agyCli = "agy_cli"
    public static let openAI = "openai"
    public static let anthropic = "anthropic"
    public static let gemini = "gemini"
    public static let openRouter = "openrouter"
    public static let customOpenAI = "custom_openai"

    public static let cli = [claudeCli, codexCli, agyCli]
    public static let local = [ollama, lmStudio, mlx]
    public static let cloud = [openAI, anthropic, gemini, openRouter, customOpenAI]
    public static let all = cli + local + cloud

    public static func isCli(_ id: String) -> Bool {
        cli.contains(normalized(id))
    }

    public static func isLocal(_ id: String) -> Bool {
        local.contains(normalized(id))
    }

    public static func requiresApiKey(_ id: String) -> Bool {
        let norm = normalized(id)
        return !local.contains(norm) && !cli.contains(norm) && norm != customOpenAI
    }

    public static func binaryName(_ id: String) -> String? {
        switch normalized(id) {
        case claudeCli: return "claude"
        case codexCli: return "codex"
        case agyCli: return "agy"
        default: return nil
        }
    }

    public static func normalized(_ raw: String) -> String {
        switch raw.trimmingCharacters(in: .whitespaces).lowercased() {
        case "lm_studio": return lmStudio
        case "apple_mlx": return mlx
        case "claude-cli", "claude_code", "claude-code": return claudeCli
        case "codex", "codex-cli": return codexCli
        case "agy", "agy-cli": return agyCli
        case "open_ai": return openAI
        case "open_router": return openRouter
        case "google", "google_gemini": return gemini
        case "custom_openai", "custom-openai", "custom": return customOpenAI
        case let other: return other
        }
    }

    public static func displayName(_ id: String) -> String {
        switch normalized(id) {
        case claudeCli: return "Claude Code"
        case codexCli: return "Codex"
        case agyCli: return "AGY"
        case ollama: return "Ollama"
        case lmStudio: return "LM Studio"
        case mlx: return "Apple MLX"
        case openAI: return "OpenAI"
        case anthropic: return "Anthropic"
        case gemini: return "Google Gemini"
        case openRouter: return "OpenRouter"
        case customOpenAI: return "Custom OpenAI"
        case let other: return other
        }
    }

    public static func symbolName(_ id: String) -> String {
        let norm = normalized(id)
        if isCli(norm) { return "terminal" }
        if local.contains(norm) { return "desktopcomputer" }
        if norm == customOpenAI { return "network" }
        return "cloud"
    }
}

/// Structured result of a live connection/auth/reachability probe for one AI provider.
public struct ProviderTestResult: Codable, Equatable, Sendable {
    public var ok: Bool
    public var latencyMs: UInt64
    public var modelCount: Int
    /// `"ok"`, `"auth"`, `"quota"`, `"network"`, or `"config"`.
    public var errorKind: String
    public var message: String

    public init(
        ok: Bool, latencyMs: UInt64 = 0, modelCount: Int = 0, errorKind: String = "ok", message: String = ""
    ) {
        self.ok = ok
        self.latencyMs = latencyMs
        self.modelCount = modelCount
        self.errorKind = errorKind
        self.message = message
    }
}

/// One provider's status; `hasKey` is all the app ever learns about a stored key.
public struct AiProviderStatus: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var isLocal: Bool
    public var baseUrl: String
    public var hasKey: Bool
    public var isCli: Bool
    public var cliInstalled: Bool
    public var cliVersion: String?
    public var reachable: Bool
    public var latencyMs: UInt64?
    public var modelCount: Int
    public var supportsTools: Bool
    public var supportsVision: Bool
    public var lastErrorKind: String?
    public var lastMessage: String?

    public init(
        id: String, name: String, isLocal: Bool, baseUrl: String, hasKey: Bool,
        isCli: Bool = false, cliInstalled: Bool = false, cliVersion: String? = nil,
        reachable: Bool? = nil, latencyMs: UInt64? = nil, modelCount: Int = 0,
        supportsTools: Bool? = nil, supportsVision: Bool? = nil,
        lastErrorKind: String? = nil, lastMessage: String? = nil
    ) {
        self.id = id
        self.name = name
        self.isLocal = isLocal
        self.baseUrl = baseUrl
        self.hasKey = hasKey
        self.isCli = isCli
        self.cliInstalled = cliInstalled
        self.cliVersion = cliVersion
        self.reachable =
            reachable
            ?? Self.defaultReachable(
                id: id, isLocal: isLocal, isCli: isCli, cliInstalled: cliInstalled, baseUrl: baseUrl, hasKey: hasKey)
        self.latencyMs = latencyMs
        self.modelCount = modelCount
        self.supportsTools = supportsTools ?? !isCli
        self.supportsVision = supportsVision ?? !isCli
        self.lastErrorKind = lastErrorKind
        self.lastMessage = lastMessage
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        isLocal = try c.decodeIfPresent(Bool.self, forKey: .isLocal) ?? false
        baseUrl = try c.decodeIfPresent(String.self, forKey: .baseUrl) ?? ""
        hasKey = try c.decodeIfPresent(Bool.self, forKey: .hasKey) ?? false
        isCli = try c.decodeIfPresent(Bool.self, forKey: .isCli) ?? AiProviderID.isCli(id)
        cliInstalled = try c.decodeIfPresent(Bool.self, forKey: .cliInstalled) ?? false
        cliVersion = try c.decodeIfPresent(String.self, forKey: .cliVersion)
        let decodedReachable = try c.decodeIfPresent(Bool.self, forKey: .reachable)
        reachable =
            decodedReachable
            ?? Self.defaultReachable(
                id: id, isLocal: isLocal, isCli: isCli, cliInstalled: cliInstalled, baseUrl: baseUrl, hasKey: hasKey)
        latencyMs = try c.decodeIfPresent(UInt64.self, forKey: .latencyMs)
        modelCount = try c.decodeIfPresent(Int.self, forKey: .modelCount) ?? 0
        supportsTools = try c.decodeIfPresent(Bool.self, forKey: .supportsTools) ?? !isCli
        supportsVision = try c.decodeIfPresent(Bool.self, forKey: .supportsVision) ?? !isCli
        lastErrorKind = try c.decodeIfPresent(String.self, forKey: .lastErrorKind)
        lastMessage = try c.decodeIfPresent(String.self, forKey: .lastMessage)
    }

    /// True when this provider is installed, running, or configured with credentials and ready to serve models.
    public var isReady: Bool {
        let norm = AiProviderID.normalized(id)
        if isCli { return cliInstalled && reachable }
        if isLocal { return reachable }
        if norm == AiProviderID.customOpenAI {
            return !baseUrl.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && reachable
        }
        return hasKey && reachable
    }

    private static func defaultReachable(
        id: String, isLocal: Bool, isCli: Bool, cliInstalled: Bool, baseUrl: String, hasKey: Bool
    ) -> Bool {
        if isCli { return cliInstalled }
        if isLocal { return false }
        if AiProviderID.normalized(id) == AiProviderID.customOpenAI {
            return !baseUrl.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
        return hasKey
    }
}

/// One model a provider serves, from the starter catalog or live/local discovery.
public struct AiModelInfo: Codable, Equatable, Sendable, Identifiable, Hashable {
    public var id: String
    public var name: String
    public var provider: String
    public var supportsVision: Bool
    public var supportsTools: Bool
    public var localDiscovered: Bool

    public init(
        id: String, name: String, provider: String, supportsVision: Bool = false,
        supportsTools: Bool? = nil, localDiscovered: Bool = false
    ) {
        self.id = id
        self.name = name
        self.provider = provider
        self.supportsVision = supportsVision
        self.supportsTools = supportsTools ?? !AiProviderID.isCli(provider)
        self.localDiscovered = localDiscovered
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        provider = try c.decode(String.self, forKey: .provider)
        supportsVision = try c.decodeIfPresent(Bool.self, forKey: .supportsVision) ?? false
        supportsTools = try c.decodeIfPresent(Bool.self, forKey: .supportsTools) ?? !AiProviderID.isCli(provider)
        localDiscovered = try c.decodeIfPresent(Bool.self, forKey: .localDiscovered) ?? false
    }

    /// The provider id in the form commands take.
    public var providerID: String { AiProviderID.normalized(provider) }
    /// Unique across providers: the same model id can be served by two of them.
    public var key: String { "\(providerID)/\(id)" }
}

/// Live snapshot of `[ai_routing]` settings.
public struct AiRoutingSettings: Codable, Equatable, Sendable {
    public var quickProvider: String
    public var quickModel: String
    public var quickPrefixEnabled: Bool
    public var quickInlineMode: Bool
    public var customOpenaiName: String
    public var customOpenaiUrl: String
    public var chatPinned: Bool
    public var chatSendOnEnter: Bool
    public var autoMcpTools: Bool
    public var mcpAllowReadonlySession: Bool

    public static let defaults = AiRoutingSettings()

    public init(
        quickProvider: String = "",
        quickModel: String = "",
        quickPrefixEnabled: Bool = true,
        quickInlineMode: Bool = true,
        customOpenaiName: String = "Custom OpenAI",
        customOpenaiUrl: String = "",
        chatPinned: Bool = false,
        chatSendOnEnter: Bool = true,
        autoMcpTools: Bool = true,
        mcpAllowReadonlySession: Bool = false
    ) {
        self.quickProvider = quickProvider
        self.quickModel = quickModel
        self.quickPrefixEnabled = quickPrefixEnabled
        self.quickInlineMode = quickInlineMode
        self.customOpenaiName = customOpenaiName
        self.customOpenaiUrl = customOpenaiUrl
        self.chatPinned = chatPinned
        self.chatSendOnEnter = chatSendOnEnter
        self.autoMcpTools = autoMcpTools
        self.mcpAllowReadonlySession = mcpAllowReadonlySession
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        quickProvider = try c.decodeIfPresent(String.self, forKey: .quickProvider) ?? ""
        quickModel = try c.decodeIfPresent(String.self, forKey: .quickModel) ?? ""
        quickPrefixEnabled = try c.decodeIfPresent(Bool.self, forKey: .quickPrefixEnabled) ?? true
        quickInlineMode = try c.decodeIfPresent(Bool.self, forKey: .quickInlineMode) ?? true
        let name = try c.decodeIfPresent(String.self, forKey: .customOpenaiName) ?? ""
        customOpenaiName = name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "Custom OpenAI" : name
        customOpenaiUrl = try c.decodeIfPresent(String.self, forKey: .customOpenaiUrl) ?? ""
        chatPinned = try c.decodeIfPresent(Bool.self, forKey: .chatPinned) ?? false
        chatSendOnEnter = try c.decodeIfPresent(Bool.self, forKey: .chatSendOnEnter) ?? true
        autoMcpTools = try c.decodeIfPresent(Bool.self, forKey: .autoMcpTools) ?? true
        mcpAllowReadonlySession = try c.decodeIfPresent(Bool.self, forKey: .mcpAllowReadonlySession) ?? false
    }
}

/// Explicit user attachment passed on `ask` or `chat_send`.
public struct AiAttachment: Codable, Equatable, Sendable, Identifiable {
    public var id: String { "\(kind):\(label):\(mime):\(content.count)" }
    /// `"file"`, `"note"`, `"image"`, `"selection"`, or `"clipboard"`.
    public var kind: String
    public var label: String
    public var content: String
    public var mime: String

    public init(kind: String, label: String = "", content: String, mime: String = "") {
        self.kind = kind
        self.label = label
        self.content = content
        self.mime = mime
    }

    var dictionary: [String: Any] {
        var out: [String: Any] = ["kind": kind, "content": content]
        if !label.isEmpty { out["label"] = label }
        if !mime.isEmpty { out["mime"] = mime }
        return out
    }
}

/// Lightweight attachment metadata persisted on `AiMessage`.
public struct AiAttachmentMeta: Codable, Equatable, Sendable, Identifiable {
    public var id: String { "\(kind):\(label):\(sizeBytes)" }
    public var kind: String
    public var label: String
    public var mime: String
    public var sizeBytes: Int

    public init(kind: String, label: String, mime: String = "", sizeBytes: Int = 0) {
        self.kind = kind
        self.label = label
        self.mime = mime
        self.sizeBytes = sizeBytes
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        kind = try c.decode(String.self, forKey: .kind)
        label = try c.decodeIfPresent(String.self, forKey: .label) ?? ""
        mime = try c.decodeIfPresent(String.self, forKey: .mime) ?? ""
        sizeBytes = try c.decodeIfPresent(Int.self, forKey: .sizeBytes) ?? 0
    }
}

/// Bounded attachment payload read from disk by `read_attachment_file`.
public struct AiReadAttachmentResult: Codable, Equatable, Sendable {
    public var kind: String
    public var label: String
    public var mime: String
    public var sizeBytes: Int
    public var truncated: Bool
    public var content: String

    public var asAttachment: AiAttachment {
        AiAttachment(kind: kind, label: label, content: content, mime: mime)
    }
}

/// One pending MCP tool call paused for explicit user Allow Once / Deny approval.
public struct AiPendingToolCall: Codable, Equatable, Sendable, Identifiable {
    public var id: String { callId }
    public var callId: String
    public var server: String
    public var tool: String
    public var argumentsPreview: String
    public var isMutating: Bool
    public var aclAllowed: Bool

    public init(
        callId: String, server: String, tool: String, argumentsPreview: String = "{}",
        isMutating: Bool = false, aclAllowed: Bool = true
    ) {
        self.callId = callId
        self.server = server
        self.tool = tool
        self.argumentsPreview = argumentsPreview
        self.isMutating = isMutating
        self.aclAllowed = aclAllowed
    }
}

/// One completed, denied, or failed MCP tool call recorded on the stream snapshot or message.
public struct AiToolEvent: Codable, Equatable, Sendable, Identifiable {
    public var id: String { "\(callId)-\(status)" }
    public var callId: String
    public var server: String
    public var tool: String
    public var status: String
    public var summary: String
    public var durationMs: UInt64

    public init(
        callId: String, server: String, tool: String, status: String, summary: String = "", durationMs: UInt64 = 0
    ) {
        self.callId = callId
        self.server = server
        self.tool = tool
        self.status = status
        self.summary = summary
        self.durationMs = durationMs
    }
}

/// The current or last streaming request.
public struct AiStreamState: Codable, Equatable, Sendable {
    public var streamId: UInt64
    public var status: String
    public var mode: String
    public var chatId: String
    public var provider: String
    public var model: String
    public var prompt: String
    public var text: String
    public var error: String
    public var contextTags: [String]
    public var startedAt: Int64
    public var pendingToolCalls: [AiPendingToolCall]
    public var toolEvents: [AiToolEvent]

    public init(
        streamId: UInt64, status: String, mode: String, chatId: String, provider: String, model: String,
        prompt: String, text: String, error: String, contextTags: [String], startedAt: Int64,
        pendingToolCalls: [AiPendingToolCall] = [], toolEvents: [AiToolEvent] = []
    ) {
        self.streamId = streamId
        self.status = status
        self.mode = mode
        self.chatId = chatId
        self.provider = provider
        self.model = model
        self.prompt = prompt
        self.text = text
        self.error = error
        self.contextTags = contextTags
        self.startedAt = startedAt
        self.pendingToolCalls = pendingToolCalls
        self.toolEvents = toolEvents
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        streamId = try c.decode(UInt64.self, forKey: .streamId)
        status = try c.decode(String.self, forKey: .status)
        mode = try c.decode(String.self, forKey: .mode)
        chatId = try c.decode(String.self, forKey: .chatId)
        provider = try c.decode(String.self, forKey: .provider)
        model = try c.decode(String.self, forKey: .model)
        prompt = try c.decode(String.self, forKey: .prompt)
        text = try c.decode(String.self, forKey: .text)
        error = try c.decode(String.self, forKey: .error)
        contextTags = try c.decodeIfPresent([String].self, forKey: .contextTags) ?? []
        startedAt = try c.decodeIfPresent(Int64.self, forKey: .startedAt) ?? 0
        pendingToolCalls = try c.decodeIfPresent([AiPendingToolCall].self, forKey: .pendingToolCalls) ?? []
        toolEvents = try c.decodeIfPresent([AiToolEvent].self, forKey: .toolEvents) ?? []
    }

    public static let idle = AiStreamState(
        streamId: 0, status: "idle", mode: "quick", chatId: "", provider: "", model: "", prompt: "", text: "",
        error: "", contextTags: [], startedAt: 0)

    public var isStreaming: Bool { status == "streaming" }
    public var isAwaitingToolApproval: Bool { status == "awaiting_tool_approval" }
    public var isActive: Bool { isStreaming || isAwaitingToolApproval }
    public var isDone: Bool { status == "done" }
    public var isFailed: Bool { status == "error" }
    public var isFinished: Bool { status == "done" || status == "error" || status == "cancelled" }
}

/// How many chats, custom commands, memories and Quick AI entries the core holds.
public struct AiCounts: Codable, Equatable, Sendable {
    public var chats: Int
    public var customCommands: Int
    public var memories: Int
    public var quickHistory: Int
}

/// The whole Flash AI state the core reports.
public struct AiState: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var defaultProvider: String
    public var defaultModel: String
    public var effectiveDefaultProvider: String
    public var effectiveDefaultModel: String
    public var quickAiTab: Bool
    /// A decimal string such as `"0.7"`, as the setting stores it.
    public var temperature: String
    public var reasoningEffort: String
    public var profile: String
    public var memoryEnabled: Bool
    public var systemPrompt: String
    public var routing: AiRoutingSettings
    public var providers: [AiProviderStatus]
    public var models: [AiModelInfo]
    public var stream: AiStreamState
    public var activeStreams: [AiStreamState]
    public var counts: AiCounts

    public init(
        enabled: Bool, defaultProvider: String, defaultModel: String,
        effectiveDefaultProvider: String? = nil, effectiveDefaultModel: String? = nil,
        quickAiTab: Bool, temperature: String, reasoningEffort: String, profile: String,
        memoryEnabled: Bool, systemPrompt: String, routing: AiRoutingSettings = .defaults,
        providers: [AiProviderStatus], models: [AiModelInfo], stream: AiStreamState,
        activeStreams: [AiStreamState] = [], counts: AiCounts
    ) {
        self.enabled = enabled
        self.defaultProvider = defaultProvider
        self.defaultModel = defaultModel
        self.effectiveDefaultProvider = effectiveDefaultProvider ?? defaultProvider
        self.effectiveDefaultModel = effectiveDefaultModel ?? defaultModel
        self.quickAiTab = quickAiTab
        self.temperature = temperature
        self.reasoningEffort = reasoningEffort
        self.profile = profile
        self.memoryEnabled = memoryEnabled
        self.systemPrompt = systemPrompt
        self.routing = routing
        self.providers = providers
        self.models = models
        self.stream = stream
        self.activeStreams = activeStreams
        self.counts = counts
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decode(Bool.self, forKey: .enabled)
        defaultProvider = try c.decode(String.self, forKey: .defaultProvider)
        defaultModel = try c.decode(String.self, forKey: .defaultModel)
        effectiveDefaultProvider =
            try c.decodeIfPresent(String.self, forKey: .effectiveDefaultProvider) ?? defaultProvider
        effectiveDefaultModel = try c.decodeIfPresent(String.self, forKey: .effectiveDefaultModel) ?? defaultModel
        quickAiTab = try c.decode(Bool.self, forKey: .quickAiTab)
        temperature = try c.decode(String.self, forKey: .temperature)
        reasoningEffort = try c.decode(String.self, forKey: .reasoningEffort)
        profile = try c.decode(String.self, forKey: .profile)
        memoryEnabled = try c.decode(Bool.self, forKey: .memoryEnabled)
        systemPrompt = try c.decode(String.self, forKey: .systemPrompt)
        routing = try c.decodeIfPresent(AiRoutingSettings.self, forKey: .routing) ?? .defaults
        providers = try c.decode([AiProviderStatus].self, forKey: .providers)
        models = try c.decode([AiModelInfo].self, forKey: .models)
        stream = try c.decode(AiStreamState.self, forKey: .stream)
        activeStreams = try c.decodeIfPresent([AiStreamState].self, forKey: .activeStreams) ?? []
        counts = try c.decode(AiCounts.self, forKey: .counts)
    }
}

/// One saved conversation.
public struct AiChat: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var title: String
    public var provider: String
    public var model: String
    public var pinned: Bool
    public var archived: Bool
    public var readonlyToolsAllowed: Bool
    public var createdAt: Int64
    public var updatedAt: Int64

    public init(
        id: String, title: String, provider: String, model: String, pinned: Bool, archived: Bool,
        readonlyToolsAllowed: Bool = false, createdAt: Int64, updatedAt: Int64
    ) {
        self.id = id
        self.title = title
        self.provider = provider
        self.model = model
        self.pinned = pinned
        self.archived = archived
        self.readonlyToolsAllowed = readonlyToolsAllowed
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        title = try c.decode(String.self, forKey: .title)
        provider = try c.decode(String.self, forKey: .provider)
        model = try c.decode(String.self, forKey: .model)
        pinned = try c.decode(Bool.self, forKey: .pinned)
        archived = try c.decode(Bool.self, forKey: .archived)
        readonlyToolsAllowed = try c.decodeIfPresent(Bool.self, forKey: .readonlyToolsAllowed) ?? false
        createdAt = try c.decode(Int64.self, forKey: .createdAt)
        updatedAt = try c.decode(Int64.self, forKey: .updatedAt)
    }
}

/// One turn of a conversation.
public struct AiMessage: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var chatId: String
    public var role: String
    public var content: String
    public var model: String
    public var contextTags: [String]
    public var toolEvents: [AiToolEvent]
    public var attachments: [AiAttachmentMeta]
    public var createdAt: Int64

    public var isUser: Bool { role == "user" }

    enum CodingKeys: String, CodingKey {
        case id, chatId, role, content, model, contextTags, toolEvents, toolEventsJson, attachments, attachmentsJson
        case createdAt
    }

    public init(
        id: String, chatId: String, role: String, content: String, model: String, contextTags: [String],
        toolEvents: [AiToolEvent] = [], attachments: [AiAttachmentMeta] = [], createdAt: Int64
    ) {
        self.id = id
        self.chatId = chatId
        self.role = role
        self.content = content
        self.model = model
        self.contextTags = contextTags
        self.toolEvents = toolEvents
        self.attachments = attachments
        self.createdAt = createdAt
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        chatId = try c.decode(String.self, forKey: .chatId)
        role = try c.decode(String.self, forKey: .role)
        content = try c.decode(String.self, forKey: .content)
        model = try c.decodeIfPresent(String.self, forKey: .model) ?? ""
        contextTags = try c.decodeIfPresent([String].self, forKey: .contextTags) ?? []
        if let decodedEvents = try c.decodeIfPresent([AiToolEvent].self, forKey: .toolEvents) {
            toolEvents = decodedEvents
        } else if let rawEvents = try c.decodeIfPresent(String.self, forKey: .toolEventsJson),
            !rawEvents.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
            let parsed = AiJSON.decode([AiToolEvent].self, rawEvents)
        {
            toolEvents = parsed
        } else {
            toolEvents = []
        }
        if let decodedAttachments = try c.decodeIfPresent([AiAttachmentMeta].self, forKey: .attachments) {
            attachments = decodedAttachments
        } else if let rawAttachments = try c.decodeIfPresent(String.self, forKey: .attachmentsJson),
            !rawAttachments.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
            let parsed = AiJSON.decode([AiAttachmentMeta].self, rawAttachments)
        {
            attachments = parsed
        } else {
            attachments = []
        }
        createdAt = try c.decode(Int64.self, forKey: .createdAt)
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(id, forKey: .id)
        try c.encode(chatId, forKey: .chatId)
        try c.encode(role, forKey: .role)
        try c.encode(content, forKey: .content)
        try c.encode(model, forKey: .model)
        try c.encode(contextTags, forKey: .contextTags)
        try c.encode(toolEvents, forKey: .toolEvents)
        try c.encode(attachments, forKey: .attachments)
        try c.encode(createdAt, forKey: .createdAt)
    }
}

/// Output behavior of an AI preset/command.
public enum AiCommandOutputMode: String, CaseIterable, Sendable {
    case inline = "inline"
    case replace = "replace"
    case chat = "chat"

    public var displayName: String {
        switch self {
        case .inline: return "Show Inline"
        case .replace: return "Replace Selection"
        case .chat: return "Open in Chat"
        }
    }

    public static func normalized(_ raw: String) -> AiCommandOutputMode {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "replace": return .replace
        case "chat": return .chat
        default: return .inline
        }
    }
}

/// A built-in or custom AI Command.
public struct AiCommand: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var title: String
    public var prompt: String
    public var icon: String
    public var provider: String
    public var model: String
    public var temperature: String
    public var slug: String
    public var outputMode: String
    public var isBuiltin: Bool
    public var updatedAt: Int64

    public init(
        id: String, title: String, prompt: String, icon: String = "ai.commands",
        provider: String = "", model: String = "", temperature: String = "",
        slug: String = "", outputMode: String = "inline", isBuiltin: Bool = false, updatedAt: Int64 = 0
    ) {
        self.id = id
        self.title = title
        self.prompt = prompt
        self.icon = icon
        self.provider = provider
        self.model = model
        self.temperature = temperature
        self.slug = slug
        self.outputMode = AiCommandOutputMode.normalized(outputMode).rawValue
        self.isBuiltin = isBuiltin
        self.updatedAt = updatedAt
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        title = try c.decode(String.self, forKey: .title)
        prompt = try c.decode(String.self, forKey: .prompt)
        icon = try c.decodeIfPresent(String.self, forKey: .icon) ?? "ai.commands"
        provider = try c.decodeIfPresent(String.self, forKey: .provider) ?? ""
        model = try c.decodeIfPresent(String.self, forKey: .model) ?? ""
        temperature = try c.decodeIfPresent(String.self, forKey: .temperature) ?? ""
        slug = try c.decodeIfPresent(String.self, forKey: .slug) ?? ""
        let rawMode = try c.decodeIfPresent(String.self, forKey: .outputMode) ?? "inline"
        outputMode = AiCommandOutputMode.normalized(rawMode).rawValue
        isBuiltin = try c.decodeIfPresent(Bool.self, forKey: .isBuiltin) ?? false
        updatedAt = try c.decodeIfPresent(Int64.self, forKey: .updatedAt) ?? 0
    }

    /// Whether the prompt asks for an argument the user types in.
    public var takesArgument: Bool { prompt.contains("{argument}") }
    public var resolvedOutputMode: AiCommandOutputMode { .normalized(outputMode) }
}

/// One opt-in local memory line.
public struct AiMemory: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var content: String
    public var createdAt: Int64
}

/// One past Quick AI exchange.
public struct AiQuickHistoryItem: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var prompt: String
    public var response: String
    public var provider: String
    public var model: String
    public var createdAt: Int64
}

/// The `@context` tags the core understands, in the order the chips show them.
public enum AiContextTag: String, CaseIterable, Sendable, Identifiable {
    case clipboard = "@clipboard"
    case selection = "@selection"
    case window = "@window"
    case notes = "@notes"
    case calendar = "@calendar"
    case files = "@files"
    case screen = "@screen"
    case mcp = "@mcp"

    public var id: String { rawValue }

    public var symbol: String {
        switch self {
        case .clipboard: return "doc.on.clipboard"
        case .selection: return "selection.pin.in.out"
        case .window: return "macwindow"
        case .notes: return "note.text"
        case .calendar: return "calendar"
        case .files: return "folder"
        case .screen: return "camera.viewfinder"
        case .mcp: return "server.rack"
        }
    }

    /// The tags typed in `prompt`, matched the way the core matches them (whole words, any case).
    /// `@app` is normalized to `.window`.
    public static func mentioned(in prompt: String) -> [AiContextTag] {
        let lower = prompt.lowercased()
        return allCases.filter { tag in
            if tag == .window {
                return containsMention(tag.rawValue, in: lower) || containsMention("@app", in: lower)
            }
            return containsMention(tag.rawValue, in: lower)
        }
    }

    private static func containsMention(_ needle: String, in lower: String) -> Bool {
        var search = lower.startIndex..<lower.endIndex
        while let range = lower.range(of: needle, range: search) {
            let before = range.lowerBound == lower.startIndex ? nil : lower[lower.index(before: range.lowerBound)]
            let after = range.upperBound == lower.endIndex ? nil : lower[range.upperBound]
            let leftOK = before.map { !($0.isLetter || $0.isNumber) } ?? true
            let rightOK = after.map { !($0.isLetter || $0.isNumber || $0 == "_") } ?? true
            if leftOK && rightOK { return true }
            search = range.upperBound..<lower.endIndex
        }
        return false
    }
}

/// A captured image sent with a prompt (`@screen`).
public struct AiImageAttachment: Equatable, Sendable {
    public var base64: String
    public var mime: String

    public init(base64: String, mime: String = "image/png") {
        self.base64 = base64
        self.mime = mime
    }
}

/// Per-provider fetched model count reported by `fetch_models`.
public struct AiFetchedProviderCount: Codable, Equatable, Sendable {
    public var provider: String
    public var count: Int
}

/// Per-provider error reported by `fetch_models`.
public struct AiProviderFetchError: Codable, Equatable, Sendable {
    public var provider: String
    public var error: String
}

/// Reply payload of `fetch_models`.
public struct AiFetchModelsResult: Codable, Equatable, Sendable {
    public var fetched: [AiFetchedProviderCount]
    public var errors: [AiProviderFetchError]
    public var providers: [AiProviderStatus]
    public var models: [AiModelInfo]
}

/// Builds and reads Flash AI command JSON. Keys and prompts go in through `JSONSerialization`,
/// never string interpolation, so no text can break out of its field.
public enum AiJSON {
    public static func command(_ op: String, _ fields: [String: Any] = [:]) -> String {
        FocusJSON.command(op, fields)
    }

    public static func decode<T: Decodable>(_ type: T.Type, _ json: String) -> T? {
        guard let data = json.data(using: .utf8) else { return nil }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return try? decoder.decode(type, from: data)
    }

    /// Optional fields only when they hold something, so the core falls back to its defaults.
    static func nonEmpty(_ pairs: [(String, String?)]) -> [String: Any] {
        var out: [String: Any] = [:]
        for (key, value) in pairs {
            if let value, !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { out[key] = value }
        }
        return out
    }
}

/// The reply envelopes of the list and provider ops.
struct AiChatsReply: Decodable { var chats: [AiChat] }
struct AiChatReply: Decodable { var chat: AiChat }
struct AiChatDetailReply: Decodable {
    var chat: AiChat
    var messages: [AiMessage]
}
struct AiChatExportReply: Decodable {
    var chatId: String
    var title: String
    var markdown: String
}
struct AiCommandsReply: Decodable { var commands: [AiCommand] }
struct AiMemoriesReply: Decodable { var memories: [AiMemory] }
struct AiHistoryReply: Decodable { var history: [AiQuickHistoryItem] }
struct AiImportReply: Decodable { var imported: Int }
struct AiCleanReplacementReply: Decodable { var text: String }
struct AiProviderTestReply: Decodable {
    var provider: String
    var result: ProviderTestResult
    var providers: [AiProviderStatus]?
}
struct AiDiscoverReply: Decodable {
    var reachable: [String]
    var models: [AiModelInfo]
    var providers: [AiProviderStatus]?
}

/// The launcher commands that run one built-in AI Command on the selection or bind hotkeys.
public enum AiBuiltinCommand {
    public static let fixSpelling = "builtin.fix_spelling"
    public static let improveWriting = "builtin.improve_writing"
    public static let makeConcise = "builtin.make_concise"
    public static let explainSimply = "builtin.explain_simply"
    public static let professionalTone = "builtin.professional_tone"
    public static let friendlyTone = "builtin.friendly_tone"
    public static let findBugs = "builtin.find_bugs"
    public static let summarize = "builtin.summarize"
    public static let translate = "builtin.translate"

    public static let selectionPaletteKey = "commands:ai.selection_palette"
    public static let quickFixKey = "commands:ai.quick_fix"
    public static let chatKey = "commands:ai.chat"
    public static let quickAiKey = "commands:ai.quick"

    /// The core's command id for a launcher command name, nil for the other AI commands.
    public static func id(forFlashCommand name: String) -> String? {
        switch name {
        case "ai_improve_writing": return improveWriting
        case "ai_summarize": return summarize
        case "ai_explain": return explainSimply
        case "ai_find_bugs": return findBugs
        case "ai_quick_fix": return fixSpelling
        case "ai_make_concise": return makeConcise
        case "ai_professional_tone": return professionalTone
        case "ai_friendly_tone": return friendlyTone
        case "ai_translate": return translate
        default: return nil
        }
    }

    /// Stable `[commands]` hotkey key for a built-in or custom AI command id.
    public static func hotkeyKey(forCommandID id: String) -> String {
        switch id {
        case improveWriting: return "commands:ai.improve_writing"
        case fixSpelling: return quickFixKey
        case makeConcise: return "commands:ai.make_concise"
        case explainSimply: return "commands:ai.explain"
        case professionalTone: return "commands:ai.professional_tone"
        case friendlyTone: return "commands:ai.friendly_tone"
        case findBugs: return "commands:ai.find_bugs"
        case summarize: return "commands:ai.summarize"
        case translate: return "commands:ai.translate"
        default: return "commands:ai.custom.\(id)"
        }
    }
}
