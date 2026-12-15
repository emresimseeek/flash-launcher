import AppKit
import FlashCore
import Foundation
import Observation

/// One prompt or AI Command run, as `ask` and `chat_send` take it.
public struct AiAskRequest: Equatable, Sendable {
    public var prompt: String
    public var commandID: String
    public var selection: String
    public var argument: String
    public var provider: String
    public var model: String
    public var contextTags: [String]
    public var image: AiImageAttachment?
    public var attachments: [AiAttachment]
    public var frontApp: String
    public var windowTitle: String
    public var useMcp: Bool?
    public var mcpServers: [String]

    public init(
        prompt: String = "", commandID: String = "", selection: String = "", argument: String = "",
        provider: String = "", model: String = "", contextTags: [String] = [], image: AiImageAttachment? = nil,
        attachments: [AiAttachment] = [], frontApp: String = "", windowTitle: String = "",
        useMcp: Bool? = nil, mcpServers: [String] = []
    ) {
        self.prompt = prompt
        self.commandID = commandID
        self.selection = selection
        self.argument = argument
        self.provider = provider
        self.model = model
        self.contextTags = contextTags
        self.image = image
        self.attachments = attachments
        self.frontApp = frontApp
        self.windowTitle = windowTitle
        self.useMcp = useMcp
        self.mcpServers = mcpServers
    }

    var fields: [String: Any] {
        var out = AiJSON.nonEmpty([
            ("prompt", prompt), ("command_id", commandID), ("selection", selection), ("argument", argument),
            ("provider", provider), ("model", model), ("front_app", frontApp), ("window_title", windowTitle),
        ])
        if !contextTags.isEmpty { out["context_tags"] = contextTags }
        if let image {
            out["image_base64"] = image.base64
            out["image_mime"] = image.mime
        }
        if !attachments.isEmpty {
            out["attachments"] = attachments.map(\.dictionary)
        }
        if let useMcp { out["use_mcp"] = useMcp }
        if !mcpServers.isEmpty { out["mcp_servers"] = mcpServers }
        return out
    }
}

/// What local model discovery found.
public struct AiDiscoveryResult: Equatable, Sendable {
    public var reachable: [String]
    public var modelCount: Int
}

/// The Flash AI workspace on the app side: the core's state, the live stream, and every command
/// the windows and Settings send. Holds no timer and no window; the core's `.aiChanged` event
/// drives every refresh. Prompts, replies and keys are never logged.
@MainActor
@Observable
public final class AiController {
    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored private let log: LogSink
    /// The Quick Fix waiting for its stream: the stream id and the app the text goes back to.
    @ObservationIgnored private var pendingFix: (streamID: UInt64, bundleID: String?)?

    public private(set) var state: AiState?
    public private(set) var stream: AiStreamState = .idle
    /// Per-stream snapshots keyed by `stream_id` so inline Quick AI, Selection Palette, and Chat
    /// can stream concurrently without stomping on each other.
    public private(set) var streamsByID: [UInt64: AiStreamState] = [:]
    /// Bumped on every change that is not a streaming tick, so open windows reload their lists.
    public private(set) var revision = 0
    public var errorText: String?

    /// A short line for the launcher or a toast.
    @ObservationIgnored public var onStatus: (@MainActor (String) -> Void)?
    /// A Quick Fix finished: paste `text` over the selection in `bundleID`.
    @ObservationIgnored public var onReplaceSelection: (@MainActor (_ text: String, _ bundleID: String?) -> Void)?

    /// Reads nothing: the first state read asks the Keychain whether each cloud key exists, so it
    /// waits for the first window, command or Settings page instead of running at launch.
    public init(core: CoreClient, log: LogSink) {
        self.core = core
        self.log = log
    }

    /// Loads the state once, the first time something shows it.
    public func ensureLoaded() {
        if state == nil { refresh() }
    }

    public func detach() {
        core = UnavailableCore()
        pendingFix = nil
        onStatus = nil
        onReplaceSelection = nil
    }

    // MARK: State

    public var isEnabled: Bool { state?.enabled ?? (core.boolSetting("ai.enabled") ?? true) }
    public var quickAiTab: Bool { core.boolSetting("ai.quick_ai_tab") ?? false }
    public var routing: AiRoutingSettings { state?.routing ?? .defaults }
    public var quickPrefixEnabled: Bool {
        core.boolSetting("ai_routing.quick_prefix_enabled") ?? routing.quickPrefixEnabled
    }
    public var quickInlineMode: Bool {
        core.boolSetting("ai_routing.quick_inline_mode") ?? routing.quickInlineMode
    }
    public var chatPinned: Bool {
        core.boolSetting("ai_routing.chat_pinned") ?? routing.chatPinned
    }
    public var chatSendOnEnter: Bool {
        core.boolSetting("ai_routing.chat_send_on_enter") ?? routing.chatSendOnEnter
    }
    public var autoMcpTools: Bool {
        core.boolSetting("ai_routing.auto_mcp_tools") ?? routing.autoMcpTools
    }

    public func setChatPinned(_ pinned: Bool) {
        try? core.setSetting("ai_routing.chat_pinned", TomlList.encodeBool(pinned))
        if state != nil { refresh() }
    }

    /// Whether Tab on `query` in Root Search opens Quick AI: only when the user turned it on and
    /// typed something, so Tab keeps opening Clipboard History by default.
    public func acceptsTab(query: String) -> Bool {
        guard !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return false }
        return quickAiTab && (core.boolSetting("ai.enabled") ?? true)
    }

    /// Extracts the prompt text after a leading `"? "` prefix when inline quick-prefix mode is active.
    public func extractInlinePrefix(from query: String) -> String? {
        guard quickPrefixEnabled, isEnabled, query.hasPrefix("? ") else { return nil }
        return String(query.dropFirst(2))
    }

    public var models: [AiModelInfo] { state?.models ?? [] }
    public var providers: [AiProviderStatus] { state?.providers ?? [] }
    public var defaultProvider: String { AiProviderID.normalized(state?.defaultProvider ?? AiProviderID.ollama) }
    public var defaultModel: String { state?.defaultModel ?? "" }
    public var effectiveDefaultProvider: String {
        AiProviderID.normalized(state?.effectiveDefaultProvider ?? defaultProvider)
    }
    public var effectiveDefaultModel: String { state?.effectiveDefaultModel ?? defaultModel }

    /// Fast model provider configured for Quick AI and Selection actions, falling back to Chat default.
    public var effectiveQuickProvider: String {
        let configured = routing.quickProvider.trimmingCharacters(in: .whitespacesAndNewlines)
        return configured.isEmpty ? effectiveDefaultProvider : AiProviderID.normalized(configured)
    }

    /// Fast model id configured for Quick AI and Selection actions, falling back to Chat default.
    public var effectiveQuickModel: String {
        let configured = routing.quickModel.trimmingCharacters(in: .whitespacesAndNewlines)
        return configured.isEmpty ? effectiveDefaultModel : configured
    }

    /// Human-readable display name for the active Quick AI default model.
    public var quickDefaultModelLabel: String {
        let pid = effectiveQuickProvider
        let mid = effectiveQuickModel
        return models.first { $0.providerID == pid && $0.id == mid }?.name ?? mid
    }

    /// Returns the live or cached snapshot for `streamID`, preferring per-stream tracking.
    public func stream(id streamID: UInt64) -> AiStreamState? {
        if let tracked = streamsByID[streamID] { return tracked }
        if stream.streamId == streamID { return stream }
        return state?.activeStreams.first { $0.streamId == streamID }
    }

    /// The models a picker offers: ONLY models from ready, installed, or API-keyed providers.
    public var usableModels: [AiModelInfo] {
        let readyProviders = providers.filter(\.isReady)
        let readyIDs = Set(readyProviders.map { AiProviderID.normalized($0.id) })
        let localWithDiscovered = Set(
            readyProviders.filter(\.isLocal).map { AiProviderID.normalized($0.id) }.filter { pid in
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

    public func refresh() {
        guard let json = try? core.aiStateJSON(), let next = AiJSON.decode(AiState.self, json) else { return }
        state = next
        stream = next.stream
        recordStream(next.stream)
        for active in next.activeStreams {
            recordStream(active)
        }
    }

    /// `.aiChanged`: a streaming tick only moves the stream; anything else reloads the state and
    /// bumps `revision`. Returns whether it was more than a tick.
    @discardableResult
    public func coreChanged() -> Bool {
        let previous = stream
        if let json = try? core.aiCommandJSON(AiJSON.command("stream_snapshot")),
            let next = AiJSON.decode(AiStreamState.self, json)
        {
            stream = next
            recordStream(next)
        }
        // Keep any other tracked active streams fresh when concurrent flows run (e.g. Chat + Quick AI).
        let otherActiveIDs = streamsByID.values
            .filter { $0.isActive && $0.streamId != stream.streamId }
            .map(\.streamId)
        for sid in otherActiveIDs {
            if let json = try? core.aiCommandJSON(AiJSON.command("stream_snapshot", ["stream_id": sid])),
                let snap = AiJSON.decode(AiStreamState.self, json)
            {
                recordStream(snap)
            }
        }
        let tick =
            previous.isStreaming && stream.isStreaming && previous.streamId == stream.streamId
            && previous.pendingToolCalls == stream.pendingToolCalls && previous.toolEvents == stream.toolEvents
        if !tick {
            // Nothing has shown the state yet, so there is nothing to bring up to date.
            if state != nil { refresh() }
            revision += 1
        }
        settleQuickFix()
        return !tick
    }

    private func recordStream(_ snap: AiStreamState) {
        guard snap.streamId != 0 else { return }
        streamsByID[snap.streamId] = snap
    }

    // MARK: Providers & Discovery

    /// Probes one provider's reachability/auth status synchronously via the core.
    public func testProvider(_ provider: String, baseURL: String? = nil) -> ProviderTestResult? {
        let fields = AiJSON.nonEmpty([("provider", AiProviderID.normalized(provider)), ("base_url", baseURL)])
        guard let reply = run(AiJSON.command("test_provider", fields)),
            let parsed = AiJSON.decode(AiProviderTestReply.self, reply)
        else { return nil }
        refresh()
        return parsed.result
    }

    /// Live-fetches models for one provider (or all configured/local providers when `provider == nil`).
    public func fetchModels(provider: String? = nil, baseURL: String? = nil) -> AiFetchModelsResult? {
        let fields = AiJSON.nonEmpty([
            ("provider", provider.map(AiProviderID.normalized)),
            ("base_url", baseURL),
        ])
        guard let reply = run(AiJSON.command("fetch_models", fields)),
            let parsed = AiJSON.decode(AiFetchModelsResult.self, reply)
        else { return nil }
        refresh()
        return parsed
    }

    // MARK: Asking

    /// Starts a Quick AI prompt or AI Command; the stream then arrives through `.aiChanged`.
    @discardableResult
    public func ask(_ request: AiAskRequest) -> AiStreamState? {
        guard let reply = run(AiJSON.command("ask", request.fields)),
            let snapshot = AiJSON.decode(AiStreamState.self, reply)
        else { return nil }
        stream = snapshot
        recordStream(snapshot)
        log.write(.info, "ai ask started mode=\(snapshot.mode)")
        return snapshot
    }

    public func cancel(streamID: UInt64? = nil) {
        var fields: [String: Any] = [:]
        if let streamID { fields["stream_id"] = streamID }
        guard let reply = run(AiJSON.command("cancel", fields)),
            let snapshot = AiJSON.decode(AiStreamState.self, reply)
        else { return }
        stream = snapshot
        recordStream(snapshot)
        if pendingFix != nil {
            pendingFix = nil
            onStatus?("Quick Fix cancelled")
        }
    }

    /// Resolves one paused MCP tool call with Allow Once, Allow Read-Only for Chat, or Deny.
    @discardableResult
    public func approveToolCall(
        streamId: UInt64, callId: String, allow: Bool, allowReadOnlySession: Bool = false
    ) -> Bool {
        let decision: String =
            if !allow {
                "deny"
            } else if allowReadOnlySession {
                "allow_readonly_session"
            } else {
                "allow"
            }
        guard
            run(
                AiJSON.command(
                    "tool_approve",
                    ["stream_id": streamId, "call_id": callId, "decision": decision])) != nil
        else { return false }
        if let json = try? core.aiCommandJSON(AiJSON.command("stream_snapshot", ["stream_id": streamId])),
            let next = AiJSON.decode(AiStreamState.self, json)
        {
            stream = next
            recordStream(next)
        }
        return true
    }

    /// The last Quick AI exchange becomes a saved chat.
    public func promoteQuickToChat(streamID: UInt64? = nil) -> AiChat? {
        var fields: [String: Any] = [:]
        if let streamID { fields["stream_id"] = streamID }
        return run(AiJSON.command("promote_quick_to_chat", fields))
            .flatMap { AiJSON.decode(AiChatReply.self, $0)?.chat }
    }

    // MARK: Quick Fix & Attachments

    /// Fixes `selection` with the built-in spelling command, then hands the result back to paste
    /// over the selection in `bundleID`.
    public func runQuickFix(selection: String, bundleID: String?) {
        guard isEnabled else {
            onStatus?("Flash AI is off: Settings > AI")
            return
        }
        guard !selection.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            onStatus?("Select some text to fix first")
            return
        }
        guard let snapshot = ask(AiAskRequest(commandID: AiBuiltinCommand.fixSpelling, selection: selection))
        else { return }
        pendingFix = (snapshot.streamId, bundleID)
        onStatus?("Fixing\u{2026}")
        settleQuickFix()
    }

    public var isFixing: Bool { pendingFix != nil }

    private func settleQuickFix() {
        guard let pending = pendingFix, stream.streamId == pending.streamID, stream.isFinished else { return }
        pendingFix = nil
        let text = cleanReplacement(stream.text)
        if stream.isDone, !text.isEmpty {
            onReplaceSelection?(text, pending.bundleID)
        } else if stream.isFailed {
            onStatus?(stream.error.isEmpty ? "Quick Fix failed" : stream.error)
        } else if stream.isDone {
            onStatus?("The model returned nothing")
        }
    }

    /// Cleans a replacement reply via the Rust core (falling back to local fence stripping if detached).
    public func cleanReplacement(_ raw: String) -> String {
        if let reply = try? core.aiCommandJSON(AiJSON.command("clean_replacement", ["text": raw])),
            let parsed = AiJSON.decode(AiCleanReplacementReply.self, reply)
        {
            return parsed.text
        }
        return Self.cleanReplacement(raw)
    }

    /// Reads one user-chosen file path via core's bounded attachment reader (text <= 32 KB or image <= 8 MB).
    public func readAttachmentFile(path: String) -> AiReadAttachmentResult? {
        guard let reply = run(AiJSON.command("read_attachment_file", ["path": path])) else { return nil }
        return AiJSON.decode(AiReadAttachmentResult.self, reply)
    }

    /// The reply without the whitespace or the one code fence a model may wrap a rewrite in.
    public static func cleanReplacement(_ raw: String) -> String {
        var text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let fence = "```"
        if text.hasPrefix(fence), text.hasSuffix(fence), text.count >= fence.count * 2 {
            var lines = text.components(separatedBy: "\n")
            if lines.count >= 2 {
                lines.removeFirst()
                if let last = lines.last, last.trimmingCharacters(in: .whitespaces) == fence {
                    lines.removeLast()
                } else if let last = lines.last {
                    lines[lines.count - 1] = String(last.dropLast(fence.count))
                }
                text = lines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        return text
    }

    // MARK: Chats

    public func chats(query: String = "", includeArchived: Bool = false) -> [AiChat] {
        var fields: [String: Any] = ["include_archived": includeArchived]
        if !query.isEmpty { fields["query"] = query }
        return run(AiJSON.command("chat_list", fields)).flatMap { AiJSON.decode(AiChatsReply.self, $0)?.chats } ?? []
    }

    public func chat(id: String) -> (chat: AiChat, messages: [AiMessage])? {
        guard let reply = run(AiJSON.command("chat_get", ["id": id])),
            let detail = AiJSON.decode(AiChatDetailReply.self, reply)
        else { return nil }
        return (detail.chat, detail.messages)
    }

    public func createChat(title: String = "", provider: String = "", model: String = "") -> AiChat? {
        let fields = AiJSON.nonEmpty([("title", title), ("provider", provider), ("model", model)])
        return run(AiJSON.command("chat_create", fields)).flatMap { AiJSON.decode(AiChatReply.self, $0)?.chat }
    }

    @discardableResult
    public func sendChat(chatID: String, _ request: AiAskRequest) -> AiStreamState? {
        var fields = request.fields
        fields["chat_id"] = chatID
        fields["command_id"] = nil
        guard let reply = run(AiJSON.command("chat_send", fields)),
            let snapshot = AiJSON.decode(AiStreamState.self, reply)
        else { return nil }
        stream = snapshot
        recordStream(snapshot)
        return snapshot
    }

    /// Drops trailing assistant turn(s) on `chatID` and re-streams from the last user turn.
    @discardableResult
    public func regenerate(chatID: String, provider: String = "", model: String = "") -> AiStreamState? {
        var fields = AiJSON.nonEmpty([("provider", provider), ("model", model)])
        fields["chat_id"] = chatID
        guard let reply = run(AiJSON.command("chat_regenerate", fields)),
            let snapshot = AiJSON.decode(AiStreamState.self, reply)
        else { return nil }
        stream = snapshot
        recordStream(snapshot)
        return snapshot
    }

    /// Edits a user message, truncates subsequent turns, and re-streams.
    @discardableResult
    public func editMessage(
        chatID: String, messageID: String, content: String, provider: String = "", model: String = ""
    ) -> AiStreamState? {
        var fields = AiJSON.nonEmpty([("provider", provider), ("model", model)])
        fields["chat_id"] = chatID
        fields["message_id"] = messageID
        fields["content"] = content
        guard let reply = run(AiJSON.command("chat_edit_message", fields)),
            let snapshot = AiJSON.decode(AiStreamState.self, reply)
        else { return nil }
        stream = snapshot
        recordStream(snapshot)
        return snapshot
    }

    @discardableResult
    public func deleteMessage(chatID: String, messageID: String) -> Bool {
        run(AiJSON.command("chat_delete_message", ["chat_id": chatID, "message_id": messageID])) != nil
    }

    /// Exports one chat thread as a clean Markdown string.
    public func exportChat(chatID: String) -> String? {
        run(AiJSON.command("chat_export", ["chat_id": chatID]))
            .flatMap { AiJSON.decode(AiChatExportReply.self, $0)?.markdown }
    }

    /// Grants or revokes session-only read-only MCP tool auto-approval for one chat thread.
    @discardableResult
    public func allowReadOnlyTools(chatID: String, allow: Bool) -> Bool {
        run(AiJSON.command("chat_allow_readonly_tools", ["chat_id": chatID, "allow": allow])) != nil
    }

    @discardableResult
    public func renameChat(id: String, title: String) -> Bool {
        run(AiJSON.command("chat_rename", ["id": id, "title": title])) != nil
    }

    @discardableResult
    public func pinChat(id: String, pinned: Bool) -> Bool {
        run(AiJSON.command("chat_pin", ["id": id, "pinned": pinned])) != nil
    }

    @discardableResult
    public func archiveChat(id: String, archived: Bool) -> Bool {
        run(AiJSON.command("chat_archive", ["id": id, "archived": archived])) != nil
    }

    @discardableResult
    public func deleteChat(id: String) -> Bool {
        run(AiJSON.command("chat_delete", ["id": id])) != nil
    }

    // MARK: Commands

    public func commands() -> [AiCommand] {
        run(AiJSON.command("command_list")).flatMap { AiJSON.decode(AiCommandsReply.self, $0)?.commands } ?? []
    }

    // MARK: History

    public func quickHistory() -> [AiQuickHistoryItem] {
        run(AiJSON.command("quick_history_list")).flatMap { AiJSON.decode(AiHistoryReply.self, $0)?.history } ?? []
    }

    @discardableResult
    public func clearQuickHistory() -> Bool {
        run(AiJSON.command("quick_history_clear")) != nil
    }

    // MARK: Native Notes & MCP Integration

    /// Saves an AI reply as a new local Flash Note (never logs body content).
    @discardableResult
    public func saveToNotes(title: String, body: String) -> Bool {
        let trimmedBody = body.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedBody.isEmpty else { return false }
        let safeTitle =
            title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? "AI Note" : title.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            _ = try core.notesSave(id: "", title: safeTitle, body: trimmedBody, pinned: false)
            return true
        } catch {
            errorText = error.message
            return false
        }
    }

    /// Returns up to `limit` most recent local Flash Notes for selective composer attachment.
    public func recentNotes(limit: Int = AiMetrics.recentNotesLimit) -> [FlashNoteItem] {
        guard let notes = try? core.notesList() else { return [] }
        return Array(notes.prefix(max(0, limit)))
    }

    /// Returns enabled MCP servers (including the built-in `flash` local server when enabled)
    /// whenever MCP Hub and AI tool access are turned on.
    public func availableMcpServers() -> [McpServerSummary] {
        guard let json = try? core.mcpStateJSON(),
            let mcpState = McpJSON.decode(McpState.self, json),
            mcpState.enabled, mcpState.aiToolsEnabled
        else { return [] }
        var list: [McpServerSummary] = []
        if mcpState.localServerEnabled {
            list.append(
                McpServerSummary(
                    name: "flash", enabled: true, transportType: "builtin",
                    target: "Flash Local Tools"))
        }
        for server in mcpState.servers where server.enabled && server.name != "flash" {
            list.append(server)
        }
        return list
    }

    // MARK: Core

    private func run(_ json: String) -> String? {
        do {
            let reply = try core.aiCommandJSON(json)
            errorText = nil
            return reply
        } catch {
            errorText = error.message
            log.write(.warn, "an ai command failed kind=\(error.kind)")
            return nil
        }
    }
}
