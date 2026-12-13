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

    public static let cli = [claudeCli, codexCli, agyCli]
    public static let local = [ollama, lmStudio, mlx]
    public static let cloud = [openAI, anthropic, gemini, openRouter]

    public static func isCli(_ id: String) -> Bool {
        cli.contains(normalized(id))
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
        case "claude-cli", "claude_code": return claudeCli
        case "codex", "codex-cli": return codexCli
        case "agy", "agy-cli": return agyCli
        case "open_ai": return openAI
        case "open_router": return openRouter
        case "google", "google_gemini": return gemini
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
        case let other: return other
        }
    }

    public static func symbolName(_ id: String) -> String {
        let norm = normalized(id)
        if isCli(norm) { return "terminal" }
        if local.contains(norm) { return "desktopcomputer" }
        return "cloud"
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

    public init(
        id: String, name: String, isLocal: Bool, baseUrl: String, hasKey: Bool,
        isCli: Bool = false, cliInstalled: Bool = false, cliVersion: String? = nil
    ) {
        self.id = id
        self.name = name
        self.isLocal = isLocal
        self.baseUrl = baseUrl
        self.hasKey = hasKey
        self.isCli = isCli
        self.cliInstalled = cliInstalled
        self.cliVersion = cliVersion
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
    }
}

/// One model a provider serves, from the starter catalog or local discovery.
public struct AiModelInfo: Codable, Equatable, Sendable, Identifiable, Hashable {
    public var id: String
    public var name: String
    public var provider: String
    public var supportsVision: Bool
    public var localDiscovered: Bool

    /// The provider id in the form commands take.
    public var providerID: String { AiProviderID.normalized(provider) }
    /// Unique across providers: the same model id can be served by two of them.
    public var key: String { "\(providerID)/\(id)" }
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

/// One completed, denied, or failed MCP tool call recorded on the stream snapshot.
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
    public var quickAiTab: Bool
    /// A decimal string such as `"0.7"`, as the setting stores it.
    public var temperature: String
    public var reasoningEffort: String
    public var profile: String
    public var memoryEnabled: Bool
    public var systemPrompt: String
    public var providers: [AiProviderStatus]
    public var models: [AiModelInfo]
    public var stream: AiStreamState
    public var counts: AiCounts
}

/// One saved conversation.
public struct AiChat: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var title: String
    public var provider: String
    public var model: String
    public var pinned: Bool
    public var archived: Bool
    public var createdAt: Int64
    public var updatedAt: Int64
}

/// One turn of a conversation.
public struct AiMessage: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var chatId: String
    public var role: String
    public var content: String
    public var model: String
    public var contextTags: [String]
    public var createdAt: Int64

    public var isUser: Bool { role == "user" }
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
    public var isBuiltin: Bool
    public var updatedAt: Int64

    /// Whether the prompt asks for an argument the user types in.
    public var takesArgument: Bool { prompt.contains("{argument}") }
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
    case notes = "@notes"
    case calendar = "@calendar"
    case files = "@files"
    case browser = "@browser"
    case screen = "@screen"
    case mcp = "@mcp"

    public var id: String { rawValue }

    public var symbol: String {
        switch self {
        case .clipboard: return "doc.on.clipboard"
        case .selection: return "selection.pin.in.out"
        case .notes: return "note.text"
        case .calendar: return "calendar"
        case .files: return "folder"
        case .browser: return "globe"
        case .screen: return "camera.viewfinder"
        case .mcp: return "server.rack"
        }
    }

    /// The tags typed in `prompt`, matched the way the core matches them (whole words, any case).
    public static func mentioned(in prompt: String) -> [AiContextTag] {
        let lower = prompt.lowercased()
        return allCases.filter { tag in
            var search = lower.startIndex..<lower.endIndex
            while let range = lower.range(of: tag.rawValue, range: search) {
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

/// The reply envelopes of the list ops.
struct AiChatsReply: Decodable { var chats: [AiChat] }
struct AiChatReply: Decodable { var chat: AiChat }
struct AiChatDetailReply: Decodable {
    var chat: AiChat
    var messages: [AiMessage]
}
struct AiCommandsReply: Decodable { var commands: [AiCommand] }
struct AiMemoriesReply: Decodable { var memories: [AiMemory] }
struct AiHistoryReply: Decodable { var history: [AiQuickHistoryItem] }
struct AiImportReply: Decodable { var imported: Int }
struct AiDiscoverReply: Decodable {
    var reachable: [String]
    var models: [AiModelInfo]
    var providers: [AiProviderStatus]?
}

/// The launcher commands that run one built-in AI Command on the selection.
public enum AiBuiltinCommand {
    public static let fixSpelling = "builtin.fix_spelling"

    /// The core's command id for a launcher command name, nil for the other AI commands.
    public static func id(forFlashCommand name: String) -> String? {
        switch name {
        case "ai_improve_writing": return "builtin.improve_writing"
        case "ai_summarize": return "builtin.summarize"
        case "ai_explain": return "builtin.explain_simply"
        case "ai_find_bugs": return "builtin.find_bugs"
        case "ai_quick_fix": return fixSpelling
        default: return nil
        }
    }
}
