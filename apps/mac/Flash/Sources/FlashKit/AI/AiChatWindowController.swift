import AppKit
import FlashCore
import Foundation
import Observation

/// State of the AI Chat window: the chat list with search and the archive filter, the open chat,
/// its composer and the live reply.
@MainActor
@Observable
public final class AiChatModel {
    @ObservationIgnored let ai: AiController
    @ObservationIgnored private let capture: AiScreenCapturing?

    public var chats: [AiChat] = []
    public var query = "" {
        didSet { reloadChats() }
    }
    public var showsArchived = false {
        didSet { reloadChats() }
    }
    public private(set) var selectedChatID: String?
    public private(set) var chat: AiChat?
    public private(set) var messages: [AiMessage] = []
    public var composer = ""
    public var image: AiImageAttachment?
    public var model: AiModelInfo?
    public var statusText: String?
    public var renamingChatID: String?
    public var renameText = ""
    public var isCapturing = false
    /// The selection read when the window opened over another app; sent for `@selection`.
    public var selection = ""
    @ObservationIgnored private var screenTried = false

    @ObservationIgnored public var onDictate: (@MainActor () -> Void)?

    public init(ai: AiController, capture: AiScreenCapturing?) {
        self.ai = ai
        self.capture = capture
    }

    public var pinnedChats: [AiChat] { chats.filter(\.pinned) }
    public var recentChats: [AiChat] { chats.filter { !$0.pinned } }

    /// The reply streaming or awaiting MCP tool approval in the open chat now, if any.
    public var liveReply: AiStreamState? {
        let stream = ai.stream
        guard stream.mode == "chat", stream.chatId == selectedChatID, stream.isActive else { return nil }
        return stream
    }

    @discardableResult
    public func approveToolCall(callId: String, allow: Bool) -> Bool {
        guard let live = liveReply else { return false }
        return ai.approveToolCall(streamId: live.streamId, callId: callId, allow: allow)
    }

    public var defaultModelLabel: String {
        if let chat, !chat.model.isEmpty { return chat.model }
        return ai.defaultModel
    }

    // MARK: Loading

    public func reload() {
        reloadChats()
        reloadMessages()
    }

    public func reloadChats() {
        // With the filter on, the core returns archived and active chats together; only the
        // archived ones belong under it.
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
    }

    /// Something changed in the core (not a streaming tick): lists and the open chat follow.
    public func workspaceChanged() {
        reload()
    }

    public func select(_ id: String?) {
        selectedChatID = id
        renamingChatID = nil
        reloadMessages()
    }

    // MARK: Sending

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
        guard !text.isEmpty, liveReply == nil else { return }
        guard ai.isEnabled else {
            statusText = "Flash AI is off: Settings > AI"
            return
        }
        if selectedChatID == nil {
            newChat()
        }
        guard let id = selectedChatID else { return }
        var request = AiAskRequest(
            prompt: text, selection: selection, provider: model?.providerID ?? "", model: model?.id ?? "",
            image: image)
        if image != nil, !AiContextTag.mentioned(in: text).contains(.screen) {
            request.contextTags = [AiContextTag.screen.rawValue]
        }
        guard ai.sendChat(chatID: id, request) != nil else {
            statusText = ai.errorText ?? "The message could not be sent"
            return
        }
        composer = ""
        image = nil
        statusText = nil
        reload()
    }

    public func stop() {
        guard liveReply != nil else { return }
        ai.cancel()
    }

    /// Esc: true when a reply was running and stopped, so the window stays open.
    public func stopIfStreaming() -> Bool {
        guard liveReply != nil else { return false }
        ai.cancel()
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

    /// Typing `@screen` attaches a picture once, as the chip does.
    public func composerChanged() {
        guard AiContextTag.mentioned(in: composer).contains(.screen) else {
            screenTried = false
            return
        }
        guard image == nil, !isCapturing, !screenTried else { return }
        screenTried = true
        captureScreen()
    }

    /// A dictation lands at the end of the composer.
    public func appendDictation(_ text: String) {
        let base = composer.trimmingCharacters(in: .whitespaces)
        composer = base.isEmpty ? text : base + " " + text
    }
}

/// Owns the floating AI Chat window while it is open; closing drops the window and its model.
@MainActor
public final class AiChatWindowController {
    private let hosted: HostedWindowController
    private let ai: AiController
    private let capture: AiScreenCapturing?

    public private(set) var model: AiChatModel?
    public var isOpen: Bool { hosted.isOpen }
    public var window: NSWindow? { hosted.window }
    public var onDictate: (@MainActor () -> Void)?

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
        // Esc stops a running reply first; with nothing running the window closes.
        hosted.onCancel = { [weak self] in self?.model?.stopIfStreaming() ?? false }
    }

    /// Opens or focuses the window, on `chatID` when given; a non-empty `selection` replaces the
    /// one `@selection` sends.
    @discardableResult
    public func show(chatID: String? = nil, selection: String = "") -> AiChatModel {
        let active: AiChatModel
        if let model {
            active = model
        } else {
            active = AiChatModel(ai: ai, capture: capture)
            active.onDictate = { [weak self] in self?.onDictate?() }
            model = active
        }
        ai.ensureLoaded()
        if !selection.isEmpty { active.selection = selection }
        active.reload()
        if let chatID { active.select(chatID) }
        hosted.show(AiChatView(model: active), model: active)
        if let window = hosted.window {
            window.level = .floating
            window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        }
        return active
    }

    public func workspaceChanged() {
        model?.workspaceChanged()
    }

    public func close() {
        hosted.close()
        model = nil
    }
}
