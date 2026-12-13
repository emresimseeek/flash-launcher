import AppKit
import FlashCore
import Foundation
import Observation

/// State of the Quick AI window: the prompt, its context and model, the reply of this window's
/// own stream, the prompt history and the AI Commands picker.
@MainActor
@Observable
public final class QuickAiModel {
    @ObservationIgnored let ai: AiController
    @ObservationIgnored private let capture: AiScreenCapturing?

    public var prompt = ""
    public var model: AiModelInfo?
    public var image: AiImageAttachment?
    /// The selection read when the window opened; sent with every prompt for `@selection`.
    public var selection = ""
    /// The stream this window started; another window's stream never shows here.
    public private(set) var streamID: UInt64?
    public var showsHistory = false
    public var history: [AiQuickHistoryItem] = []
    public var showsCommands = false
    public var commands: [AiCommand] = []
    public var commandQuery = ""
    public var commandArgument = ""
    public var selectedCommandID: String?
    public var statusText: String?
    public var isCapturing = false
    /// Set once typing `@screen` has tried a capture, so later keystrokes never ask again until
    /// the tag leaves the prompt.
    @ObservationIgnored private var screenTried = false

    /// Paste the reply into the app that was in front.
    @ObservationIgnored public var onPaste: (@MainActor (String) -> Void)?
    /// The exchange became a chat; open it in AI Chat.
    @ObservationIgnored public var onContinueInChat: (@MainActor (AiChat) -> Void)?
    @ObservationIgnored public var onClose: (@MainActor () -> Void)?
    @ObservationIgnored public var onDictate: (@MainActor () -> Void)?

    public init(ai: AiController, capture: AiScreenCapturing?) {
        self.ai = ai
        self.capture = capture
    }

    /// This window's stream, or nil while it has not asked anything yet.
    public var reply: AiStreamState? {
        guard let streamID, ai.stream.streamId == streamID else { return nil }
        return ai.stream
    }

    public var isStreaming: Bool { reply?.isStreaming ?? false }
    public var isAwaitingToolApproval: Bool { reply?.isAwaitingToolApproval ?? false }
    public var isActiveStream: Bool { reply?.isActive ?? false }
    public var hasReply: Bool { !(reply?.text.isEmpty ?? true) }
    public var replyText: String { reply?.text ?? "" }

    @discardableResult
    public func approveToolCall(callId: String, allow: Bool) -> Bool {
        guard let reply else { return false }
        return ai.approveToolCall(streamId: reply.streamId, callId: callId, allow: allow)
    }

    public var defaultModelLabel: String {
        let id = ai.defaultModel
        return ai.models.first { $0.id == id && $0.providerID == ai.defaultProvider }?.name ?? id
    }

    // MARK: Asking

    public func submit() {
        let text = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        start(AiAskRequest(prompt: text))
    }

    public func run(_ command: AiCommand, argument: String = "") {
        showsCommands = false
        prompt = command.title
        start(AiAskRequest(commandID: command.id, argument: argument))
    }

    private func start(_ base: AiAskRequest) {
        guard ai.isEnabled else {
            statusText = "Flash AI is off: Settings > AI"
            return
        }
        var request = base
        request.selection = selection
        request.provider = model?.providerID ?? ""
        request.model = model?.id ?? ""
        request.image = image
        if image != nil, !AiContextTag.mentioned(in: request.prompt).contains(.screen) {
            request.contextTags = [AiContextTag.screen.rawValue]
        }
        showsHistory = false
        guard let snapshot = ai.ask(request) else {
            statusText = ai.errorText ?? "Flash AI could not start"
            return
        }
        statusText = nil
        streamID = snapshot.streamId
        // The picture went with this prompt; the next one takes a fresh one if it asks.
        image = nil
    }

    /// Esc: a running stream stops first; otherwise the window closes. Returns true when handled.
    @discardableResult
    public func cancelOrClose() -> Bool {
        if showsCommands {
            showsCommands = false
            return true
        }
        if isActiveStream {
            ai.cancel()
            return true
        }
        onClose?()
        return true
    }

    // MARK: Reply actions

    public func copyReply() {
        guard hasReply else { return }
        AiMarkdownView.copy(replyText)
        statusText = "Copied"
    }

    public func pasteReply() {
        guard hasReply, !isActiveStream else { return }
        onPaste?(replyText)
    }

    public func continueInChat() {
        guard reply != nil else { return }
        if isActiveStream { ai.cancel() }
        guard let chat = ai.promoteQuickToChat() else {
            statusText = ai.errorText ?? "Nothing to continue yet"
            return
        }
        onContinueInChat?(chat)
    }

    // MARK: Context

    public func toggle(_ tag: AiContextTag) {
        if tag == .screen {
            if image != nil {
                image = nil
                screenTried = false
                prompt = AiContextChips.toggled(.screen, in: prompt)
                    .replacingOccurrences(of: AiContextTag.screen.rawValue, with: "")
                    .trimmingCharacters(in: .whitespaces)
                return
            }
            captureScreen()
            return
        }
        prompt = AiContextChips.toggled(tag, in: prompt)
    }

    /// Attaches a picture of the active display, asking for Screen Recording when needed.
    public func captureScreen() {
        isCapturing = true
        AiScreenAttach.run(capture) { [weak self] image, status in
            guard let self else { return }
            self.isCapturing = false
            self.statusText = status
            guard let image else { return }
            self.image = image
            if !AiContextTag.mentioned(in: self.prompt).contains(.screen) {
                self.prompt = AiContextChips.toggled(.screen, in: self.prompt)
            }
        }
    }

    /// Typing `@screen` attaches the picture as if the button was pressed.
    public func promptChanged() {
        guard AiContextTag.mentioned(in: prompt).contains(.screen) else {
            screenTried = false
            return
        }
        guard image == nil, !isCapturing, !screenTried else { return }
        screenTried = true
        captureScreen()
    }

    // MARK: History and commands

    public func toggleHistory() {
        showsHistory.toggle()
        if showsHistory { history = ai.quickHistory() }
    }

    public func use(_ item: AiQuickHistoryItem) {
        prompt = item.prompt
        showsHistory = false
    }

    public func clearHistory() {
        if ai.clearQuickHistory() { history = [] }
    }

    public func toggleCommands() {
        if showsCommands {
            showsCommands = false
        } else {
            openCommands()
        }
    }

    public func openCommands() {
        commands = ai.commands()
        commandQuery = ""
        commandArgument = ""
        selectedCommandID = filteredCommands.first?.id
        showsCommands = true
    }

    public var filteredCommands: [AiCommand] {
        let query = commandQuery.trimmingCharacters(in: .whitespaces).lowercased()
        guard !query.isEmpty else { return commands }
        return commands.filter { $0.title.lowercased().contains(query) || $0.prompt.lowercased().contains(query) }
    }

    public var selectedCommand: AiCommand? {
        filteredCommands.first { $0.id == selectedCommandID } ?? filteredCommands.first
    }

    public func moveCommandSelection(_ delta: Int) {
        let list = filteredCommands
        guard !list.isEmpty else { return }
        let index = list.firstIndex { $0.id == selectedCommandID } ?? 0
        selectedCommandID = list[(index + delta + list.count) % list.count].id
    }

    public func runSelectedCommand() {
        guard let command = selectedCommand else { return }
        run(command, argument: commandArgument)
    }
}

/// Owns the floating Quick AI window while it is open; closing drops the window and its model.
@MainActor
public final class QuickAiController {
    private let hosted: HostedWindowController
    private let ai: AiController
    private let capture: AiScreenCapturing?

    public private(set) var model: QuickAiModel?
    public var isOpen: Bool { hosted.isOpen }
    public var window: NSWindow? { hosted.window }

    public var onPaste: (@MainActor (String) -> Void)?
    public var onContinueInChat: (@MainActor (AiChat) -> Void)?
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
                title: "Quick AI", identifier: "flash.ai.quick",
                size: NSSize(width: AiMetrics.quickWidth, height: AiMetrics.quickHeight),
                autosaveName: "FlashQuickAiWindow",
                minSize: NSSize(width: AiMetrics.quickMinWidth, height: AiMetrics.quickMinHeight),
                unifiedToolbar: true,
                cornerRadius: SettingsSidebarMetrics.windowCornerRadius,
                contentIgnoresSafeArea: true
            ),
            activator: activator, scheduler: scheduler, probe: probe, registry: registry)
        hosted.onClose = { [weak self] in self?.model = nil }
        hosted.onCancel = { [weak self] in self?.model?.cancelOrClose() ?? false }
    }

    /// Opens or focuses the window; with `run`, the prompt is asked at once.
    @discardableResult
    public func show(prompt: String = "", run: Bool = false, selection: String = "") -> QuickAiModel {
        ai.ensureLoaded()
        let active = model ?? makeModel()
        if !selection.isEmpty { active.selection = selection }
        if !prompt.isEmpty { active.prompt = prompt }
        hosted.show(QuickAiView(model: active), model: active)
        if let window = hosted.window {
            window.level = .floating
            window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        }
        if run { active.submit() }
        return active
    }

    /// Opens the window on the AI Commands picker.
    public func showCommands(selection: String) {
        let active = show(selection: selection)
        active.openCommands()
    }

    /// Runs one AI Command on `selection` and shows its reply.
    public func runCommand(id: String, selection: String, argument: String = "") {
        let active = show(selection: selection)
        let command = ai.commands().first { $0.id == id }
        guard let command else {
            active.statusText = "That AI Command is gone"
            return
        }
        active.run(command, argument: argument)
    }

    public func close() {
        hosted.close()
        model = nil
    }

    private func makeModel() -> QuickAiModel {
        let created = QuickAiModel(ai: ai, capture: capture)
        created.onPaste = { [weak self] text in self?.onPaste?(text) }
        created.onContinueInChat = { [weak self] chat in self?.onContinueInChat?(chat) }
        created.onClose = { [weak self] in self?.close() }
        created.onDictate = { [weak self] in self?.onDictate?() }
        model = created
        return created
    }
}
