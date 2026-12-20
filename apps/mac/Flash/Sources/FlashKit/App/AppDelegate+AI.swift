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

    public var aiInlineQuick: AiInlineQuickModel? {
        get { model.aiInlineQuick }
        set { model.aiInlineQuick = newValue }
    }

    public var aiSelectionPalette: AiSelectionPaletteController? {
        get { model.aiSelectionPalette }
        set { model.aiSelectionPalette = newValue }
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
            self?.pasteIntoApp(text, bundleID: bundleID, denyMessage: "Allow Accessibility so Flash can paste the fix")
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

        let inlineQuick = AiInlineQuickModel(ai: ai)
        inlineQuick.onPaste = { [weak self] text in self?.pasteInlineQuickAiReply(text) }
        inlineQuick.onContinueInChat = { [weak self] chat in
            self?.controller?.dismissInlineQuickAi(clearField: true)
            self?.controller?.hide(.action)
            self?.openAiChat(chatID: chat.id)
        }
        inlineQuick.onPopOut = { [weak self] inlineModel in
            self?.popOutInlineQuickAi(inlineModel)
        }
        inlineQuick.onDismiss = { [weak self] in
            self?.controller?.dismissInlineQuickAi(clearField: true)
        }
        inlineQuick.onOpenSettings = { [weak self] in
            self?.controller?.hide(.action)
            self?.openSettings(.ai)
        }

        let selectionPalette = AiSelectionPaletteController(
            ai: ai, activator: services.activator, scheduler: services.scheduler, probe: probe,
            registry: hostedWindows)
        selectionPalette.orderFront = services.orderWindow
        selectionPalette.onReplace = { [weak self] text, bundleID in
            self?.pasteIntoApp(
                text, bundleID: bundleID, denyMessage: "Allow Accessibility so Flash can replace the selection")
        }
        selectionPalette.onInsertBelow = { [weak self] original, insertion, bundleID in
            let combined = original.isEmpty ? insertion : "\(original)\n\n\(insertion)"
            self?.pasteIntoApp(
                combined, bundleID: bundleID, denyMessage: "Allow Accessibility so Flash can insert below selection")
        }
        selectionPalette.onContinueInChat = { [weak self] chat in
            self?.openAiChat(chatID: chat.id)
        }
        selectionPalette.onOpenSettings = { [weak self] in
            self?.aiSelectionPalette?.close()
            self?.openSettings(.ai)
        }

        let chat = AiChatWindowController(
            ai: ai, capture: capture, activator: services.activator, scheduler: services.scheduler, probe: probe,
            registry: hostedWindows)
        chat.orderFront = services.orderWindow
        chat.onDictate = { [weak self] in self?.dictateToAI(into: .chatComposer) }
        chat.onPasteToLastApp = { [weak self] text in
            guard let self else { return }
            self.pasteIntoApp(
                text, bundleID: self.model.aiPasteTarget ?? self.pasteTargetBundleID(),
                denyMessage: "Allow Accessibility so Flash can paste the reply")
        }
        chat.onOpenSettings = { [weak self] in self?.openSettings(.ai) }
        chat.onPromoteToSparks = { [weak self] chatID in self?.promoteAiChatToSparks(chatID: chatID) }

        controller?.onQuickAiTab = { [weak self] query in self?.quickAiFromTab(query) ?? false }
        controller?.onInlineQuickAiPrefix = { [weak self] prompt, submit in
            self?.inlineQuickAiFromPrefix(prompt: prompt, submit: submit) ?? false
        }
        self.ai = ai
        aiQuick = quick
        aiInlineQuick = inlineQuick
        aiSelectionPalette = selectionPalette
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

    /// The `ai_*` and `ai_command:<id>` launcher commands.
    func runAiCommand(_ name: String) {
        if name.hasPrefix("ai_command:") {
            let customID = String(name.dropFirst("ai_command:".count))
            runCustomAiCommand(id: customID)
            return
        }
        switch name {
        case "ai_quick":
            openQuickAi()
        case "ai_chat":
            openAiChat()
        case "ai_commands":
            openAiCommands()
        case "ai_quick_fix":
            runAiQuickFix()
        case "ai_selection_palette":
            openSelectionAiPalette()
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

    // MARK: Inline Quick AI & Floating Quick AI

    /// Opens Quick AI: embeds inline inside `LauncherPanel` when `quick_inline_mode` is on and the
    /// launcher is visible; otherwise opens the floating `QuickAiWindow`.
    public func openQuickAi(prompt: String = "", run: Bool = false) {
        if let ai, ai.quickInlineMode, controller?.isShown == true, aiQuick?.isOpen != true {
            openInlineQuickAi(prompt: prompt, run: run, enteredByPrefix: false)
            return
        }
        openFloatingQuickAi(prompt: prompt, run: run)
    }

    /// Presents Inline Quick AI directly inside the Launcher panel without closing or flashing windows.
    public func openInlineQuickAi(prompt: String = "", run: Bool = false, enteredByPrefix: Bool = false) {
        guard let ai, let inlineQuick = aiInlineQuick else { return }
        ai.ensureLoaded()
        let front = aiFrontApp()
        model.aiPasteTarget = pasteTargetBundleID()
        inlineQuick.frontApp = front?.name ?? ""
        inlineQuick.enteredByPrefix = enteredByPrefix
        if !prompt.isEmpty {
            inlineQuick.prompt = prompt
        }
        let fieldText: String? = enteredByPrefix ? nil : (prompt.isEmpty ? "" : prompt)
        controller?.presentInlineQuickAi(model: inlineQuick, fieldText: fieldText)
        readAiSelection(front: front, allowCopy: false) { [weak inlineQuick] selection in
            guard let inlineQuick else { return }
            if !selection.isEmpty { inlineQuick.selection = selection }
            if run, !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                _ = inlineQuick.ask(prompt)
            }
        }
    }

    private func openFloatingQuickAi(prompt: String = "", run: Bool = false) {
        guard aiQuick?.isOpen != true else {
            aiQuick?.show(prompt: prompt, run: run)
            return
        }
        let front = aiFrontApp()
        model.aiPasteTarget = pasteTargetBundleID()
        controller?.hide(.action)
        readAiSelection(front: front, allowCopy: false) { [weak self] selection in
            self?.aiQuick?.show(prompt: prompt, run: run, selection: selection, frontApp: front?.name ?? "")
        }
    }

    private func popOutInlineQuickAi(_ inlineModel: AiInlineQuickModel) {
        controller?.dismissInlineQuickAi(clearField: true)
        controller?.hide(.action)
        _ = aiQuick?.showFromInline(inlineModel)
    }

    public func openAiChat(chatID: String? = nil) {
        guard aiChat?.isOpen != true else {
            aiChat?.show(chatID: chatID)
            return
        }
        let front = aiFrontApp()
        model.aiPasteTarget = pasteTargetBundleID()
        controller?.hide(.action)
        readAiSelection(front: front, allowCopy: false) { [weak self] selection in
            self?.aiChat?.show(chatID: chatID, selection: selection, frontApp: front?.name ?? "")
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

    /// Root Search `"? "` prefix: enters Inline Quick AI directly inside the launcher panel.
    func inlineQuickAiFromPrefix(prompt: String, submit: Bool) -> Bool {
        guard let ai, ai.quickPrefixEnabled, ai.isEnabled else { return false }
        guard let inlineQuick = aiInlineQuick else { return false }
        ai.ensureLoaded()
        if controller?.isShowingInlineQuickAi != true {
            let front = aiFrontApp()
            model.aiPasteTarget = pasteTargetBundleID()
            inlineQuick.reset()
            inlineQuick.frontApp = front?.name ?? ""
            inlineQuick.enteredByPrefix = true
            inlineQuick.prompt = prompt
            controller?.presentInlineQuickAi(model: inlineQuick, fieldText: nil)
            readAiSelection(front: front, allowCopy: false) { [weak inlineQuick] selection in
                if !selection.isEmpty { inlineQuick?.selection = selection }
            }
        } else {
            inlineQuick.prompt = prompt
        }
        if submit, !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            _ = inlineQuick.ask(prompt)
        }
        return true
    }

    /// Root Search Tab with `ai.quick_ai_tab` on and a query typed: Quick AI asks the query
    /// inline inside the Launcher (when `quick_inline_mode` is true) or in the floating window.
    func quickAiFromTab(_ query: String) -> Bool {
        guard let ai, ai.acceptsTab(query: query) else { return false }
        if ai.quickInlineMode, controller?.isShown == true {
            openInlineQuickAi(prompt: query, run: true, enteredByPrefix: false)
        } else {
            openFloatingQuickAi(prompt: query, run: true)
        }
        return true
    }

    private func pasteInlineQuickAiReply(_ text: String) {
        let target = model.aiPasteTarget
        controller?.dismissInlineQuickAi(clearField: true)
        controller?.hide(.action)
        pasteIntoApp(text, bundleID: target, denyMessage: "Allow Accessibility so Flash can paste the reply")
    }

    private func pasteQuickAiReply(_ text: String) {
        let target = model.aiPasteTarget
        aiQuick?.close()
        pasteIntoApp(text, bundleID: target, denyMessage: "Allow Accessibility so Flash can paste the reply")
    }

    private func pasteIntoApp(_ text: String, bundleID: String?, denyMessage: String) {
        if model.aiInserter?.insert(text, into: bundleID) == false {
            showToolStatus(denyMessage)
        }
    }

    // MARK: System-Wide Selection AI Palette & Selection Commands

    /// Captures highlighted text in the frontmost app (falling back to clipboard if empty) and
    /// presents the compact floating Selection AI Palette.
    public func openSelectionAiPalette() {
        let front = aiFrontApp()
        let target = pasteTargetBundleID()
        model.aiPasteTarget = target
        controller?.hide(.action)
        readAiSelection(front: front, allowCopy: true) { [weak self] selection in
            guard let self else { return }
            let input = selection.isEmpty ? (self.readAloudClipboardFallbackText() ?? "") : selection
            guard !input.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                self.showToolStatus("Select or copy some text first")
                return
            }
            _ = self.aiSelectionPalette?.show(
                selection: input,
                sourceApp: front?.name ?? "",
                targetBundleID: target
            )
        }
    }

    /// Quick Fix: the selection in the app in front is fixed and pasted back over itself.
    func runAiQuickFix() {
        let front = aiFrontApp()
        let target = pasteTargetBundleID()
        controller?.hide(.action)
        readAiSelection(front: front, allowCopy: true) { [weak self] selection in
            self?.ai?.runQuickFix(selection: selection, bundleID: target)
        }
    }

    /// Built-in selection commands (Improve Writing, Summarize, Explain, Find Bugs, Translate, Tones, Concise).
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

    /// Dynamically indexed custom AI commands from Root Search / hotkeys.
    func runCustomAiCommand(id commandID: String) {
        let front = aiFrontApp()
        let target = pasteTargetBundleID()
        rememberAiPasteTarget()
        controller?.hide(.action)
        readAiSelection(front: front, allowCopy: false) { [weak self] selection in
            guard let self, let ai = self.ai else { return }
            ai.ensureLoaded()
            guard let cmd = ai.commands().first(where: { $0.id == commandID }) else {
                self.showToolStatus("That AI Command is gone")
                return
            }
            let input = selection.isEmpty ? (self.readAloudClipboardFallbackText() ?? "") : selection
            switch cmd.resolvedOutputMode {
            case .replace:
                let palette = self.aiSelectionPalette?.show(
                    selection: input, sourceApp: front?.name ?? "", targetBundleID: target)
                _ = palette?.runPreset(cmd)
            case .chat:
                let chatModel = self.aiChat?.show(selection: input, frontApp: front?.name ?? "")
                chatModel?.applyPresetCommand(cmd)
            case .inline:
                self.aiQuick?.runCommand(id: cmd.id, selection: input)
            }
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
        let itemKey = "commands:ai.dictate"
        if fromHotkey {
            dictation.isTriggerHeld = dictationKeyProbe(itemKey: itemKey)
        }
        dictation.onHandoff = { [weak self] text in
            guard let self else { return }
            switch destination {
            case .quickAi:
                self.openFloatingQuickAi(prompt: text, run: true)
            case .chatComposer:
                if let chat = self.aiChat?.model {
                    chat.appendDictation(text)
                } else {
                    self.aiChat?.show().appendDictation(text)
                }
            }
        }
        if destination == .quickAi, aiQuick?.isOpen != true { controller?.hide(.action) }
        dictation.commandInvoked(
            .handoff, fromHotkey: fromHotkey, hotkeyKeyCode: dictationHotkeyKeyCode(itemKey: itemKey))
    }

    func shutdownAI() {
        controller?.onQuickAiTab = nil
        controller?.onInlineQuickAiPrefix = nil
        controller?.dismissInlineQuickAi(clearField: false)
        aiQuick?.close()
        aiSelectionPalette?.close()
        aiChat?.close()
        aiQuick = nil
        aiInlineQuick = nil
        aiSelectionPalette = nil
        aiChat = nil
        ai?.detach()
        ai = nil
        model.aiInserter = nil
    }
}
