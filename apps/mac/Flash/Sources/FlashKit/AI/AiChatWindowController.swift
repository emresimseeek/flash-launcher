import AppKit
import FlashCore
import Foundation
import Observation
import UniformTypeIdentifiers

/// Date buckets for grouping AI Chat threads in the collapsible sidebar.
public enum AiChatDateBucket: String, CaseIterable, Identifiable, Sendable {
    case today = "Today"
    case yesterday = "Yesterday"
    case thisWeek = "This Week"
    case older = "Older"

    public var id: String { rawValue }

    /// Classifies a Unix timestamp (`updatedAt`, seconds or milliseconds) relative to `now`.
    public static func bucket(forTimestamp raw: Int64, now: Date = Date(), calendar: Calendar = .current)
        -> AiChatDateBucket
    {
        let seconds: TimeInterval = raw > 10_000_000_000 ? TimeInterval(raw) / 1000.0 : TimeInterval(raw)
        let date = Date(timeIntervalSince1970: seconds)
        if calendar.isDate(date, inSameDayAs: now) { return .today }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now),
            calendar.isDate(date, inSameDayAs: yesterday)
        {
            return .yesterday
        }
        if let weekAgo = calendar.date(byAdding: .day, value: -7, to: now), date >= weekAgo {
            return .thisWeek
        }
        return .older
    }

    /// Groups non-pinned chats into ordered non-empty date sections.
    public static func group(_ chats: [AiChat], now: Date = Date(), calendar: Calendar = .current)
        -> [(bucket: AiChatDateBucket, chats: [AiChat])]
    {
        var map: [AiChatDateBucket: [AiChat]] = [:]
        for chat in chats {
            let b = bucket(forTimestamp: chat.updatedAt, now: now, calendar: calendar)
            map[b, default: []].append(chat)
        }
        return allCases.compactMap { bucket in
            guard let list = map[bucket], !list.isEmpty else { return nil }
            return (bucket: bucket, chats: list)
        }
    }
}

/// State of the AI Chat window: date-grouped threads, composer with attachments/slash/mention/MCP,
/// message hover actions (Edit, Regenerate, Retry with Model, Export, Save to Notes), and opt-in
/// window pinning.
@MainActor
@Observable
public final class AiChatModel {
    @ObservationIgnored public let ai: AiController
    @ObservationIgnored private let capture: AiScreenCapturing?
    @ObservationIgnored public var exportHandler: (@MainActor (_ suggestedName: String, _ markdown: String) -> Bool)?

    public var chats: [AiChat] = []
    public var query = "" {
        didSet { reloadChats() }
    }
    public var showsArchived = false {
        didSet { reloadChats() }
    }
    public var isSidebarVisible = true
    public var isPinned = false
    public private(set) var selectedChatID: String?
    public private(set) var chat: AiChat?
    public private(set) var messages: [AiMessage] = []
    public var composer = ""
    public var image: AiImageAttachment?
    public var attachments: [AiAttachment] = []
    public var model: AiModelInfo?
    public var statusText: String?
    public var renamingChatID: String?
    public var renameText = ""
    public var editingMessageID: String?
    public var editDraftText = ""
    public var isCapturing = false
    public var selection = ""
    public var frontApp = ""
    public var windowTitle = ""
    public var commands: [AiCommand] = []
    public var availableMcpServers: [McpServerSummary] = []
    public var useMcpTools: Bool
    public var selectedMcpServers: Set<String> = []
    @ObservationIgnored private var screenTried = false

    @ObservationIgnored public var onDictate: (@MainActor () -> Void)?
    @ObservationIgnored public var onPasteToLastApp: (@MainActor (String) -> Void)?
    @ObservationIgnored public var onOpenSettings: (@MainActor () -> Void)?
    @ObservationIgnored public var onPinChanged: (@MainActor (Bool) -> Void)?
    @ObservationIgnored public var onPromoteToSparks: (@MainActor (String) -> Void)?

    public init(ai: AiController, capture: AiScreenCapturing?) {
        self.ai = ai
        self.capture = capture
        self.isPinned = ai.chatPinned
        self.useMcpTools = ai.autoMcpTools
        reloadAuxState()
    }

    public var pinnedChats: [AiChat] { chats.filter(\.pinned) }
    public var recentChats: [AiChat] { chats.filter { !$0.pinned } }

    public var groupedRecentChats: [(bucket: AiChatDateBucket, chats: [AiChat])] {
        AiChatDateBucket.group(recentChats)
    }

    /// The reply streaming or awaiting MCP tool approval in the open chat now, if any.
    public var liveReply: AiStreamState? {
        guard let selectedChatID else { return nil }
        if let tracked = ai.streamsByID.values.first(where: {
            $0.mode == "chat" && $0.chatId == selectedChatID && $0.isActive
        }) {
            return tracked
        }
        let stream = ai.stream
        guard stream.mode == "chat", stream.chatId == selectedChatID, stream.isActive else { return nil }
        return stream
    }

    public var activeProviderID: String {
        if let model { return model.providerID }
        if let chat, !chat.provider.isEmpty { return AiProviderID.normalized(chat.provider) }
        return ai.effectiveDefaultProvider
    }

    public var isActiveProviderCli: Bool {
        AiProviderID.isCli(activeProviderID)
    }

    public var enabledMcpServerCount: Int {
        guard useMcpTools, !isActiveProviderCli else { return 0 }
        return availableMcpServers.filter { selectedMcpServers.contains($0.name) }.count
    }

    public var defaultModelLabel: String {
        if let chat, !chat.model.isEmpty {
            return ai.models.first { $0.id == chat.model && $0.providerID == AiProviderID.normalized(chat.provider) }?
                .name ?? chat.model
        }
        let id = ai.effectiveDefaultModel
        return ai.models.first { $0.id == id && $0.providerID == ai.effectiveDefaultProvider }?.name ?? id
    }

    // MARK: Slash & Mention Triggers

    /// Non-nil when the composer starts with `/` (single line) to show the slash preset popover.
    public var slashQuery: String? {
        guard composer.hasPrefix("/"), !composer.contains("\n") else { return nil }
        let body = String(composer.dropFirst())
        if body.contains(" ") { return nil }
        return body.lowercased()
    }

    public var filteredSlashCommands: [AiCommand] {
        guard let query = slashQuery else { return [] }
        let source = commands.isEmpty ? ai.commands() : commands
        guard !query.isEmpty else { return source }
        return source.filter {
            $0.slug.lowercased().contains(query) || $0.title.lowercased().contains(query)
        }
    }

    /// Trailing `@prefix` token while the user is typing a context mention, nil otherwise.
    public var mentionQuery: String? {
        guard let atIdx = composer.lastIndex(of: "@") else { return nil }
        if atIdx > composer.startIndex {
            let before = composer[composer.index(before: atIdx)]
            if !before.isWhitespace && !before.isNewline { return nil }
        }
        let tail = String(composer[composer.index(after: atIdx)...])
        if tail.contains(where: { $0.isWhitespace || $0.isNewline }) { return nil }
        return tail.lowercased()
    }

    public var filteredMentionTags: [AiContextTag] {
        guard let query = mentionQuery else { return [] }
        guard !query.isEmpty else { return AiContextTag.allCases }
        return AiContextTag.allCases.filter {
            String($0.rawValue.dropFirst()).lowercased().contains(query)
        }
    }

    public func applySlashCommand(_ command: AiCommand) {
        let rendered = command.prompt
            .replacingOccurrences(of: "{selection}", with: selection.isEmpty ? "@selection" : selection)
            .replacingOccurrences(of: "{clipboard}", with: "@clipboard")
            .replacingOccurrences(of: "{active_app}", with: "@window")
            .replacingOccurrences(of: "{argument}", with: "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        composer = rendered.isEmpty ? command.title : rendered
        if !command.model.isEmpty {
            let targetProvider = AiProviderID.normalized(command.provider)
            if let matched = ai.usableModels.first(where: {
                $0.id == command.model && (targetProvider.isEmpty || $0.providerID == targetProvider)
            }) {
                model = matched
            }
        }
    }

    public func applyPresetCommand(_ command: AiCommand) {
        applySlashCommand(command)
        send()
    }

    public func insertMentionTag(_ tag: AiContextTag) {
        guard let atIdx = composer.lastIndex(of: "@") else {
            toggle(tag)
            return
        }
        composer.replaceSubrange(atIdx..<composer.endIndex, with: "\(tag.rawValue) ")
        if tag == .screen { composerChanged() }
    }

    // MARK: Pin & Tool Approvals

    public func togglePinWindow() {
        isPinned.toggle()
        ai.setChatPinned(isPinned)
        onPinChanged?(isPinned)
    }

    @discardableResult
    public func approveToolCall(callId: String, allow: Bool, allowReadOnlySession: Bool = false) -> Bool {
        guard let live = liveReply else { return false }
        return ai.approveToolCall(
            streamId: live.streamId, callId: callId, allow: allow, allowReadOnlySession: allowReadOnlySession)
    }

    // MARK: Loading

    public func reload() {
        reloadChats()
        reloadMessages()
        reloadAuxState()
    }

    public func reloadAuxState() {
        commands = ai.commands()
        let servers = ai.availableMcpServers()
        availableMcpServers = servers
        if selectedMcpServers.isEmpty {
            selectedMcpServers = Set(servers.map(\.name))
        } else {
            let valid = Set(servers.map(\.name))
            selectedMcpServers = selectedMcpServers.intersection(valid)
            if selectedMcpServers.isEmpty { selectedMcpServers = valid }
        }
    }

    public func reloadChats() {
        let list = ai.chats(query: query, includeArchived: showsArchived)
        chats = showsArchived ? list.filter(\.archived) : list
    }

    private func reloadMessages() {
        guard let id = selectedChatID else {
            chat = nil
            messages = []
            return
        }
        guard let detail = ai.chat(id: id) else {
            selectedChatID = nil
            chat = nil
            messages = []
            return
        }
        chat = detail.chat
        messages = detail.messages
        syncModelWithChat()
    }

    /// Keeps the composer model switcher synced with the active thread's provider/model.
    public func syncModelWithChat() {
        guard let chat, !chat.model.isEmpty else { return }
        let pid = AiProviderID.normalized(chat.provider)
        if let matched = ai.usableModels.first(where: { $0.providerID == pid && $0.id == chat.model }) {
            model = matched
        }
    }

    public func workspaceChanged() {
        reload()
    }

    public func select(_ id: String?) {
        selectedChatID = id
        renamingChatID = nil
        editingMessageID = nil
        reloadMessages()
    }

    // MARK: Attachments

    @discardableResult
    public func attachFile(path: String) -> Bool {
        guard attachments.count < AiMetrics.composerMaxAttachments else {
            statusText = "Up to \(AiMetrics.composerMaxAttachments) attachments per turn"
            return false
        }
        guard let result = ai.readAttachmentFile(path: path) else {
            statusText = ai.errorText ?? "Could not read attachment"
            return false
        }
        let att = result.asAttachment
        if !attachments.contains(where: { $0.id == att.id }) {
            attachments.append(att)
        }
        statusText = result.truncated ? "Attached \(result.label) (truncated)" : nil
        return true
    }

    public func attachNote(_ note: FlashNoteItem) {
        guard attachments.count < AiMetrics.composerMaxAttachments else {
            statusText = "Up to \(AiMetrics.composerMaxAttachments) attachments per turn"
            return
        }
        let att = AiAttachment(kind: "note", label: note.title, content: note.body, mime: "text/markdown")
        if !attachments.contains(where: { $0.id == att.id }) {
            attachments.append(att)
        }
        statusText = nil
    }

    public func attachImage(_ img: AiImageAttachment, label: String = "Image") {
        guard attachments.count < AiMetrics.composerMaxAttachments else {
            statusText = "Up to \(AiMetrics.composerMaxAttachments) attachments per turn"
            return
        }
        let att = AiAttachment(kind: "image", label: label, content: img.base64, mime: img.mime)
        attachments.append(att)
        statusText = nil
    }

    @discardableResult
    public func pasteImageFromPasteboard(_ pasteboard: NSPasteboard = .general) -> Bool {
        if let img = NSImage(pasteboard: pasteboard),
            let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil),
            let png = LiveAiScreenCapture.downscaledPNG(cg, maxPixels: AiMetrics.composerMaxImagePixels)
        {
            attachImage(AiImageAttachment(base64: png.base64EncodedString(), mime: "image/png"), label: "Pasted Image")
            return true
        }
        return false
    }

    public func removeAttachment(id: String) {
        attachments.removeAll { $0.id == id }
    }

    public func toggleMcpServer(_ name: String) {
        if selectedMcpServers.contains(name) {
            selectedMcpServers.remove(name)
        } else {
            selectedMcpServers.insert(name)
        }
    }

    // MARK: Sending & Message Actions

    public func newChat() {
        guard let created = ai.createChat(provider: model?.providerID ?? "", model: model?.id ?? "") else {
            statusText = ai.errorText
            return
        }
        showsArchived = false
        query = ""
        select(created.id)
    }

    public func send() {
        let text = composer.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty || !attachments.isEmpty || image != nil, liveReply == nil else { return }
        guard ai.isEnabled else {
            statusText = "Flash AI is off: Settings > AI"
            return
        }
        if selectedChatID == nil {
            newChat()
        }
        guard let id = selectedChatID else { return }
        let finalPrompt = text.isEmpty ? "Analyze the attached content." : text
        let mcpEnabled = useMcpTools && !isActiveProviderCli && !selectedMcpServers.isEmpty
        var request = AiAskRequest(
            prompt: finalPrompt,
            selection: selection,
            provider: model?.providerID ?? "",
            model: model?.id ?? "",
            image: image,
            attachments: attachments,
            frontApp: frontApp,
            windowTitle: windowTitle,
            useMcp: mcpEnabled ? true : nil,
            mcpServers: mcpEnabled ? Array(selectedMcpServers).sorted() : []
        )
        if image != nil, !AiContextTag.mentioned(in: finalPrompt).contains(.screen) {
            request.contextTags = [AiContextTag.screen.rawValue]
        }
        guard ai.sendChat(chatID: id, request) != nil else {
            statusText = ai.errorText ?? "The message could not be sent"
            return
        }
        composer = ""
        image = nil
        attachments = []
        statusText = nil
        reload()
    }

    public func beginEditMessage(_ message: AiMessage) {
        guard message.isUser, liveReply == nil else { return }
        editingMessageID = message.id
        editDraftText = message.content
    }

    public func cancelEditMessage() {
        editingMessageID = nil
        editDraftText = ""
    }

    public func commitEditMessage() {
        guard let chatID = selectedChatID, let msgID = editingMessageID else { return }
        let updated = editDraftText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !updated.isEmpty else { return }
        editingMessageID = nil
        editDraftText = ""
        guard
            ai.editMessage(
                chatID: chatID, messageID: msgID, content: updated,
                provider: model?.providerID ?? "", model: model?.id ?? "") != nil
        else {
            statusText = ai.errorText ?? "Could not edit message"
            return
        }
        statusText = nil
        reload()
    }

    public func regenerate(provider: String = "", model modelID: String = "") {
        guard let chatID = selectedChatID, liveReply == nil else { return }
        let chosenProvider = provider.isEmpty ? (model?.providerID ?? "") : provider
        let chosenModel = modelID.isEmpty ? (model?.id ?? "") : modelID
        guard ai.regenerate(chatID: chatID, provider: chosenProvider, model: chosenModel) != nil else {
            statusText = ai.errorText ?? "Could not regenerate reply"
            return
        }
        statusText = nil
        reload()
    }

    public func deleteMessage(_ message: AiMessage) {
        guard let chatID = selectedChatID else { return }
        if ai.deleteMessage(chatID: chatID, messageID: message.id) {
            reloadMessages()
        }
    }

    public func saveMessageToNotes(_ message: AiMessage) {
        let title = chat?.title.isEmpty == false ? (chat?.title ?? "AI Note") : "AI Note"
        if ai.saveToNotes(title: title, body: message.content) {
            statusText = "Saved to Flash Notes"
        } else {
            statusText = ai.errorText ?? "Could not save note"
        }
    }

    public func pasteMessageToLastApp(_ text: String) {
        onPasteToLastApp?(text)
    }

    @discardableResult
    public func exportChat(_ target: AiChat? = nil) -> Bool {
        guard let chatID = target?.id ?? selectedChatID,
            let markdown = ai.exportChat(chatID: chatID)
        else {
            statusText = ai.errorText ?? "Nothing to export"
            return false
        }
        let rawTitle = (target?.title ?? chat?.title ?? "Flash-AI-Chat")
            .replacingOccurrences(of: "/", with: "-")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let suggestedName = (rawTitle.isEmpty ? "Flash-AI-Chat" : rawTitle) + ".md"
        if let exportHandler {
            let ok = exportHandler(suggestedName, markdown)
            if ok { statusText = "Exported Markdown" }
            return ok
        }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = suggestedName
        panel.allowedContentTypes = [.plainText]
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let url = panel.url else { return false }
        do {
            try markdown.write(to: url, atomically: true, encoding: .utf8)
            statusText = "Exported \(url.lastPathComponent)"
            return true
        } catch {
            statusText = "Could not write export file"
            return false
        }
    }

    public func stop() {
        guard let live = liveReply else { return }
        ai.cancel(streamID: live.streamId)
    }

    /// Esc: true when a reply was running and stopped, so the window stays open.
    public func stopIfStreaming() -> Bool {
        guard let live = liveReply else { return false }
        ai.cancel(streamID: live.streamId)
        return true
    }

    // MARK: Chat actions

    public func beginRename(_ chat: AiChat) {
        renamingChatID = chat.id
        renameText = chat.title
    }

    public func commitRename() {
        guard let id = renamingChatID else { return }
        let title = renameText.trimmingCharacters(in: .whitespacesAndNewlines)
        renamingChatID = nil
        guard !title.isEmpty else { return }
        if ai.renameChat(id: id, title: title) { reload() }
    }

    public func togglePin(_ chat: AiChat) {
        if ai.pinChat(id: chat.id, pinned: !chat.pinned) { reload() }
    }

    public func toggleArchive(_ chat: AiChat) {
        guard ai.archiveChat(id: chat.id, archived: !chat.archived) else { return }
        if selectedChatID == chat.id, !chat.archived { select(nil) }
        reload()
    }

    public func delete(_ chat: AiChat) {
        guard ai.deleteChat(id: chat.id) else { return }
        if selectedChatID == chat.id { select(nil) }
        reload()
    }

    // MARK: Context

    public func toggle(_ tag: AiContextTag) {
        if tag == .screen {
            if image != nil {
                image = nil
                return
            }
            captureScreen()
            return
        }
        composer = AiContextChips.toggled(tag, in: composer)
    }

    private func captureScreen() {
        isCapturing = true
        AiScreenAttach.run(capture) { [weak self] image, status in
            guard let self else { return }
            self.isCapturing = false
            self.statusText = status
            self.image = image
        }
    }

    public func composerChanged() {
        guard AiContextTag.mentioned(in: composer).contains(.screen) else {
            screenTried = false
            return
        }
        guard image == nil, !isCapturing, !screenTried else { return }
        screenTried = true
        captureScreen()
    }

    public func appendDictation(_ text: String) {
        let base = composer.trimmingCharacters(in: .whitespaces)
        composer = base.isEmpty ? text : base + " " + text
    }
}

/// Owns the AI Chat window while it is open; uses normal window level by default and floats
/// only when the user opts into the Pin on Top toolbar toggle.
@MainActor
public final class AiChatWindowController {
    private let hosted: HostedWindowController
    private let ai: AiController
    private let capture: AiScreenCapturing?

    public private(set) var model: AiChatModel?
    public var isOpen: Bool { hosted.isOpen }
    public var window: NSWindow? { hosted.window }
    public var onDictate: (@MainActor () -> Void)?
    public var onPasteToLastApp: (@MainActor (String) -> Void)?
    public var onOpenSettings: (@MainActor () -> Void)?
    public var onPromoteToSparks: (@MainActor (String) -> Void)?

    public var orderFront: @MainActor (NSWindow) -> Void {
        get { hosted.orderFront }
        set { hosted.orderFront = newValue }
    }

    public var isKey: @MainActor (NSWindow) -> Bool {
        get { hosted.isKey }
        set { hosted.isKey = newValue }
    }

    public init(
        ai: AiController, capture: AiScreenCapturing?, activator: AppActivator, scheduler: Scheduler,
        probe: TimingProbe?, registry: HostedWindows
    ) {
        self.ai = ai
        self.capture = capture
        hosted = HostedWindowController(
            spec: HostedWindowSpec(
                title: "Flash AI Chat", identifier: "flash.ai.chat",
                size: NSSize(width: AiMetrics.chatWidth, height: AiMetrics.chatHeight),
                autosaveName: "FlashAiChatWindow",
                minSize: NSSize(width: AiMetrics.chatMinWidth, height: AiMetrics.chatMinHeight),
                unifiedToolbar: true,
                cornerRadius: SettingsSidebarMetrics.windowCornerRadius,
                contentIgnoresSafeArea: true,
                showsInDock: true
            ),
            activator: activator, scheduler: scheduler, probe: probe, registry: registry)
        hosted.onClose = { [weak self] in self?.model = nil }
        hosted.onCancel = { [weak self] in self?.model?.stopIfStreaming() ?? false }
    }

    @discardableResult
    public func show(chatID: String? = nil, selection: String = "", frontApp: String = "") -> AiChatModel {
        let active: AiChatModel
        if let model {
            active = model
        } else {
            active = AiChatModel(ai: ai, capture: capture)
            active.onDictate = { [weak self] in self?.onDictate?() }
            active.onPasteToLastApp = { [weak self] text in self?.onPasteToLastApp?(text) }
            active.onOpenSettings = { [weak self] in self?.onOpenSettings?() }
            active.onPinChanged = { [weak self] pinned in self?.applyPinLevel(pinned) }
            active.onPromoteToSparks = { [weak self] chatID in self?.onPromoteToSparks?(chatID) }
            model = active
        }
        ai.ensureLoaded()
        if !selection.isEmpty { active.selection = selection }
        if !frontApp.isEmpty { active.frontApp = frontApp }
        active.reload()
        if let chatID { active.select(chatID) }
        hosted.show(AiChatView(model: active), model: active)
        applyPinLevel(active.isPinned)
        return active
    }

    public func applyPinLevel(_ pinned: Bool) {
        guard let window = hosted.window else { return }
        if pinned {
            window.level = .floating
            window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        } else {
            window.level = .normal
            window.collectionBehavior = []
        }
    }

    public func workspaceChanged() {
        model?.workspaceChanged()
    }

    public func close() {
        hosted.close()
        model = nil
    }
}
