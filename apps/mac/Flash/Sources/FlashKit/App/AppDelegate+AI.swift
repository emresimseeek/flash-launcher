import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Flash AI, stored on `model` like the other tools.
    public var ai: AiController? {
        get { model.ai }
        set { model.ai = newValue }
    }

    public var aiQuick: QuickAiController? {
        get { model.aiQuick }
        set { model.aiQuick = newValue }
    }

    public var aiChat: AiChatWindowController? {
        get { model.aiChat }
        set { model.aiChat = newValue }
    }

    func wireAI(core: CoreClient, paths: DataPaths) {
        let record = paths.switches.recordsSystemCommands
        let ai = AiController(core: core, log: services.log)
        let capture: AiScreenCapturing =
            record
            ? RecordingAiScreenCapture() : LiveAiScreenCapture { LiveQuickCaptureDriver(ordersOnScreen: false) }
        let inserter: DictationInserting
        if !record, let paster {
            let access = self.access ?? services.postEventAccess
            inserter = PasteDictationInserter(paster: paster, scheduler: services.scheduler) { access.isGranted }
        } else {
            inserter = RecordingDictationInserter()
        }
        model.aiInserter = inserter
        ai.onStatus = { [weak self] text in self?.showToolStatus(text) }
        ai.onReplaceSelection = { [weak self] text, bundleID in
            guard let self else { return }
            if self.model.aiInserter?.insert(text, into: bundleID) == false {
                self.showToolStatus("Allow Accessibility so Flash can paste the fix")
            }
        }

        let quick = QuickAiController(
            ai: ai, capture: capture, activator: services.activator, scheduler: services.scheduler, probe: probe,
            registry: hostedWindows)
        quick.orderFront = services.orderWindow
        quick.onPaste = { [weak self] text in self?.pasteQuickAiReply(text) }
        quick.onContinueInChat = { [weak self] chat in
            self?.aiQuick?.close()
            self?.openAiChat(chatID: chat.id)
        }
        quick.onDictate = { [weak self] in self?.dictateToAI(into: .quickAi) }

        let chat = AiChatWindowController(
            ai: ai, capture: capture, activator: services.activator, scheduler: services.scheduler, probe: probe,
            registry: hostedWindows)
        chat.orderFront = services.orderWindow
        chat.onDictate = { [weak self] in self?.dictateToAI(into: .chatComposer) }

        controller?.onQuickAiTab = { [weak self] query in self?.quickAiFromTab(query) ?? false }
        self.ai = ai
        aiQuick = quick
        aiChat = chat
    }

    /// `.aiChanged`: the stream moves; lists reload only when more than a tick changed.
    func aiCoreChanged() {
        guard let ai, ai.coreChanged() else { return }
        aiChat?.workspaceChanged()
        settingsModel?.aiSettings.reloadWorkspace()
    }

    /// Where a "Dictate to AI" transcript goes.
    enum AiDictationDestination {
        case quickAi
        case chatComposer
    }

    /// The `ai_*` launcher commands.
    func runAiCommand(_ name: String) {
        switch name {
        case "ai_quick":
            openQuickAi()
        case "ai_chat":
            openAiChat()
        case "ai_commands":
            openAiCommands()
        case "ai_quick_fix":
            runAiQuickFix()
        case "ai_models":
            openSettings(.ai)
        case "ai_dictate":
            dictateToAI(into: .quickAi)
        default:
            if let id = AiBuiltinCommand.id(forFlashCommand: name) {
                runAiSelectionCommand(id)
            }
        }
    }

    // MARK: Windows

    /// Opens Quick AI over the app in front, remembering that app for ↩ Paste and its selection
    /// for `@selection`. With Quick AI already open, both stay as they were.
    public func openQuickAi(prompt: String = "", run: Bool = false) {
        guard aiQuick?.isOpen != true else {
            aiQuick?.show(prompt: prompt, run: run)
            return
        }
        let front = aiFrontApp()
        model.aiPasteTarget = pasteTargetBundleID()
        controller?.hide(.action)
        readAiSelection(front: front, allowCopy: false) { [weak self] selection in
            self?.aiQuick?.show(prompt: prompt, run: run, selection: selection)
        }
    }

    public func openAiChat(chatID: String? = nil) {
        guard aiChat?.isOpen != true else {
            aiChat?.show(chatID: chatID)
            return
        }
        let front = aiFrontApp()
        controller?.hide(.action)
        readAiSelection(front: front, allowCopy: false) { [weak self] selection in
            self?.aiChat?.show(chatID: chatID, selection: selection)
        }
    }

    func openAiCommands() {
        let front = aiFrontApp()
        rememberAiPasteTarget()
        controller?.hide(.action)
        readAiSelection(front: front, allowCopy: false) { [weak self] selection in
            self?.aiQuick?.showCommands(selection: selection)
        }
    }

    /// The app ↩ Paste goes to; kept while Quick AI is open, since Flash is in front then.
    private func rememberAiPasteTarget() {
        if aiQuick?.isOpen != true { model.aiPasteTarget = pasteTargetBundleID() }
    }

    /// Root Search Tab with `ai.quick_ai_tab` on and a query typed: Quick AI asks the query.
    /// False leaves Tab to Clipboard History.
    func quickAiFromTab(_ query: String) -> Bool {
        guard let ai, ai.acceptsTab(query: query) else { return false }
        openQuickAi(prompt: query, run: true)
        return true
    }

    private func pasteQuickAiReply(_ text: String) {
        let target = model.aiPasteTarget
        aiQuick?.close()
        if model.aiInserter?.insert(text, into: target) == false {
            showToolStatus("Allow Accessibility so Flash can paste the reply")
        }
    }

    // MARK: Selection commands

    /// Quick Fix: the selection in the app in front is fixed and pasted back over itself.
    func runAiQuickFix() {
        let front = aiFrontApp()
        let target = pasteTargetBundleID()
        controller?.hide(.action)
        readAiSelection(front: front, allowCopy: true) { [weak self] selection in
            self?.ai?.runQuickFix(selection: selection, bundleID: target)
        }
    }

    /// Improve Writing, Summarize, Explain and Find Bugs: the selection (or, with nothing
    /// selected, the clipboard) goes through one built-in command into Quick AI.
    func runAiSelectionCommand(_ commandID: String) {
        let front = aiFrontApp()
        rememberAiPasteTarget()
        controller?.hide(.action)
        readAiSelection(front: front, allowCopy: false) { [weak self] selection in
            guard let self else { return }
            let input = selection.isEmpty ? (self.readAloudClipboardFallbackText() ?? "") : selection
            guard !input.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                self.showToolStatus("Select or copy some text first")
                return
            }
            self.aiQuick?.runCommand(id: commandID, selection: input)
        }
    }

    private func aiFrontApp() -> FrontApp? {
        if let pid = controller?.shownOverPid {
            return FrontApp(pid: pid, name: controller?.shownOverApp ?? "", bundleID: pasteTargetBundleID())
        }
        return FrontApp.frontmost()
    }

    /// The selected text of `front`, or "" when nothing is selected or it cannot be read. The
    /// timing harness never reads the user's selection.
    private func readAiSelection(front: FrontApp?, allowCopy: Bool, done: @escaping @MainActor (String) -> Void) {
        guard paths?.switches.recordsSystemCommands != true, let front, let reader = lookupSelectionReader else {
            done("")
            return
        }
        reader.read(front: front, allowCopy: allowCopy || selectionEntry?.copyFallbackEnabled == true) { result in
            if case .text(let text, _, _) = result {
                done(text)
            } else {
                done("")
            }
        }
    }

    // MARK: Dictation

    /// Dictates a prompt: the transcript is asked in Quick AI, or lands in the AI Chat composer.
    func dictateToAI(into destination: AiDictationDestination) {
        guard let dictation else { return }
        if dictation.isActive {
            dictation.commandInvoked(.handoff, fromHotkey: false)
            return
        }
        let fromHotkey = executor?.lastFlashCommandOrigin == .hotkey && destination == .quickAi
        if fromHotkey {
            dictation.isTriggerHeld = dictationKeyProbe(itemKey: "commands:ai.dictate")
        }
        dictation.onHandoff = { [weak self] text in
            guard let self else { return }
            switch destination {
            case .quickAi:
                self.openQuickAi(prompt: text, run: true)
            case .chatComposer:
                if let chat = self.aiChat?.model {
                    chat.appendDictation(text)
                } else {
                    self.aiChat?.show().appendDictation(text)
                }
            }
        }
        if destination == .quickAi, aiQuick?.isOpen != true { controller?.hide(.action) }
        dictation.commandInvoked(.handoff, fromHotkey: fromHotkey)
    }

    func shutdownAI() {
        controller?.onQuickAiTab = nil
        aiQuick?.close()
        aiChat?.close()
        aiQuick = nil
        aiChat = nil
        ai?.detach()
        ai = nil
        model.aiInserter = nil
    }
}
