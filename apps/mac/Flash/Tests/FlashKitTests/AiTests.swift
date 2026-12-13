import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// A real core with an in-memory keychain, whose `.aiChanged` events reach the controller.
@MainActor
private final class AiCoreFixture {
    let scratch: Scratch
    let secrets = MemorySecretStore()
    let core: Core
    let ai: AiController
    var aiEvents = 0

    init(_ name: String) throws {
        scratch = Scratch(name)
        let box = AiEventBox()
        core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), decimalSeparator: .dot,
            hostServices: AppHostServices(secrets: secrets)
        ) { event in
            if case .aiChanged = event { box.fire?() }
        }
        // Nothing listens on the discard port, so a prompt fails fast and never reaches a real
        // local engine on the machine running the tests.
        try core.setSetting("ai.ollama_url", "\"http://127.0.0.1:9\"")
        ai = AiController(core: core, log: RecordingLogSink())
        box.fire = { [weak self] in
            self?.aiEvents += 1
            self?.ai.coreChanged()
        }
    }
}

@MainActor
private final class AiEventBox {
    var fire: (@MainActor () -> Void)?
}

@MainActor
private final class AiTestActivator: AppActivator {
    func activate() {}
    func activateIgnoringOtherApps() {}
    func setRegularPolicy(_ regular: Bool) {}
}

private let streamDone = """
    {"stream_id":7,"status":"done","mode":"command","chat_id":"","provider":"ollama","model":"llama3.2",\
    "prompt":"fix","text":"```\\nFixed text.\\n```","error":"","context_tags":[],"started_at":1}
    """

private let streamStarted = """
    {"stream_id":7,"status":"streaming","mode":"command","chat_id":"","provider":"ollama","model":"llama3.2",\
    "prompt":"fix","text":"","error":"","context_tags":[],"started_at":1}
    """

@MainActor
struct AiTests {
    // MARK: Real core

    @Test func realCoreStateRoundTripsThroughTheController() throws {
        let f = try AiCoreFixture("ai-state")
        #expect(f.ai.state == nil, "nothing is read, and no Keychain asked, until something shows it")
        f.ai.coreChanged()
        #expect(f.ai.state == nil)
        f.ai.ensureLoaded()
        let state = try #require(f.ai.state)
        #expect(state.enabled)
        #expect(!state.quickAiTab, "Tab keeps Clipboard History by default")
        #expect(state.temperature == "0.7")
        #expect(state.stream.status == "idle")
        let ids = Set(state.providers.map { AiProviderID.normalized($0.id) })
        #expect(ids == Set(AiProviderID.cli + AiProviderID.local + AiProviderID.cloud))
        #expect(
            state.providers.filter { $0.isLocal || $0.isCli }.allSatisfy { $0.hasKey },
            "local and CLI agents need no key")
        #expect(AiProviderID.normalized("claude-cli") == AiProviderID.claudeCli)
        #expect(AiProviderID.normalized("codex") == AiProviderID.codexCli)
        #expect(AiProviderID.normalized("agy") == AiProviderID.agyCli)
        let blocks = NotesWindowModel.parseMarkdownBlocks("```swift\nlet x = 1\n```")
        #expect(blocks == [.code(id: 0, language: "swift", text: "let x = 1")])
        #expect(!state.models.isEmpty, "the starter catalog is always there")
        for model in state.models {
            #expect(ids.contains(model.providerID), "\(model.provider) normalizes to a provider id")
        }
        try f.core.setSetting("ai.quick_ai_tab", "true")
        f.ai.refresh()
        #expect(f.ai.state?.quickAiTab == true)
        #expect(f.ai.acceptsTab(query: "what is rust"))
    }

    @Test func realCoreApiKeyIsStoredInTheKeychainAndNeverComesBack() async throws {
        let f = try AiCoreFixture("ai-keys")
        let settings = AiSettingsModel(core: f.core)
        #expect(!settings.hasKey(AiProviderID.openAI))
        let secret = "sk-test-\(UUID().uuidString)"
        settings.keyInputs[AiProviderID.openAI] = secret
        settings.saveKey(AiProviderID.openAI)
        #expect(settings.errorText == nil)
        #expect(settings.keyInputs[AiProviderID.openAI] == nil, "the typed key is dropped at once")
        #expect(settings.hasKey(AiProviderID.openAI))
        #expect(settings.noticeText?.contains("Keychain") == true)
        let stored = try #require(try f.secrets.read(key: "ai.key.openai"))
        #expect(String(decoding: stored, as: UTF8.self) == secret)
        let state = try f.core.aiStateJSON()
        let models = try f.core.aiCommandJSON(AiJSON.command("list_models"))
        #expect(!state.contains(secret) && !models.contains(secret))
        #expect(!state.contains("sk-test"))

        settings.removeKey(AiProviderID.openAI)
        #expect(!settings.hasKey(AiProviderID.openAI))
        #expect(try f.secrets.read(key: "ai.key.openai") == nil)

        settings.keyInputs[AiProviderID.ollama] = "nope"
        settings.saveKey(AiProviderID.ollama)
        #expect(settings.errorText != nil, "a local engine takes no key")
        settings.saveKey(AiProviderID.anthropic)
        #expect(settings.errorText == "Paste an API key first")
    }

    @Test func realCoreChatsCreateRenamePinArchiveAndDelete() throws {
        let f = try AiCoreFixture("ai-chats")
        let chat = try #require(f.ai.createChat(title: "Trip ideas"))
        #expect(chat.title == "Trip ideas")
        #expect(f.ai.chats().map(\.id) == [chat.id])
        let other = try #require(f.ai.createChat(title: "Rust questions"))

        #expect(f.ai.renameChat(id: chat.id, title: "Lisbon trip"))
        #expect(f.ai.chat(id: chat.id)?.chat.title == "Lisbon trip")
        #expect(f.ai.chats(query: "lisbon").map(\.id) == [chat.id])

        #expect(f.ai.pinChat(id: other.id, pinned: true))
        #expect(f.ai.chats().first?.id == other.id, "pinned chats come first")

        #expect(f.ai.archiveChat(id: chat.id, archived: true))
        #expect(f.ai.chats().map(\.id) == [other.id])
        let window = AiChatModel(ai: f.ai, capture: nil)
        window.showsArchived = true
        #expect(window.chats.map(\.id) == [chat.id], "the archive filter lists only archived chats")
        window.showsArchived = false
        #expect(window.chats.map(\.id) == [other.id])

        window.select(other.id)
        window.beginRename(other)
        window.renameText = "Rust help"
        window.commitRename()
        #expect(window.chat?.title == "Rust help")
        window.delete(other)
        #expect(window.selectedChatID == nil)
        #expect(f.ai.chats().isEmpty)
        #expect(f.ai.chats(includeArchived: true).map(\.id) == [chat.id])
    }

    @Test func realCoreQuickPromptBecomesAChatAndFailsFastWithoutAnEngine() async throws {
        let f = try AiCoreFixture("ai-promote")
        let quick = QuickAiModel(ai: f.ai, capture: nil)
        var opened: AiChat?
        quick.onContinueInChat = { opened = $0 }
        quick.prompt = "Explain @clipboard"
        quick.submit()
        #expect(quick.reply != nil, "the window follows its own stream")
        #expect(quick.reply?.contextTags.contains("@clipboard") == true)
        let settled = await eventually(10) { f.ai.stream.isFinished }
        #expect(settled, "a dead local URL ends the stream")
        #expect(f.ai.stream.isFailed)
        quick.continueInChat()
        let chat = try #require(opened)
        let detail = try #require(f.ai.chat(id: chat.id))
        #expect(detail.messages.first?.isUser == true)
        #expect(detail.messages.first?.content == "Explain @clipboard")
        #expect(f.aiEvents > 0, "the core announced the changes")
    }

    @Test func realCoreCustomCommandsSaveExportAndImport() throws {
        let f = try AiCoreFixture("ai-commands")
        let settings = AiSettingsModel(core: f.core)
        #expect(settings.builtinCommands.count >= 8)
        #expect(settings.builtinCommands.contains { $0.id == AiBuiltinCommand.fixSpelling })
        #expect(settings.customCommands.isEmpty)

        settings.draft.title = "Emoji"
        settings.saveDraft()
        #expect(settings.errorText == "Write the command's prompt")
        settings.draft.prompt = "Add emoji to {selection}"
        settings.draft.temperature = "3"
        settings.saveDraft()
        #expect(settings.errorText == "Temperature is a number from 0.0 to 2.0")
        settings.draft.temperature = "0.9"
        settings.saveDraft()
        #expect(settings.errorText == nil)
        let saved = try #require(settings.customCommands.first)
        #expect(saved.title == "Emoji" && saved.temperature == "0.9")
        #expect(settings.draft == AiCommandDraft())

        settings.edit(saved)
        settings.draft.title = "Emojify"
        settings.saveDraft()
        #expect(settings.customCommands.map(\.title) == ["Emojify"])

        var exported: String?
        settings.exportHandler = { json in
            exported = json
            return true
        }
        settings.exportCommands()
        let json = try #require(exported)
        #expect(json.contains("Emojify"))
        #expect(!json.contains(AiBuiltinCommand.fixSpelling), "built-ins are not exported")

        settings.deleteCommand(saved.id)
        #expect(settings.customCommands.isEmpty)
        settings.importHandler = { json }
        settings.importCommands()
        #expect(settings.customCommands.map(\.title) == ["Emojify"])
        #expect(settings.importCommands(json: "not json") == 0)
        #expect(settings.errorText != nil)
    }

    @Test func realCoreMemoriesAddDeleteAndClear() throws {
        let f = try AiCoreFixture("ai-memory")
        let settings = AiSettingsModel(core: f.core)
        #expect(!settings.memoryEnabled, "memory is opt-in")
        settings.setMemoryEnabled(true)
        #expect(f.core.boolSetting("ai.memory_enabled") == true)
        settings.memoryInput = "I write Rust and Swift"
        settings.addMemory()
        settings.memoryInput = "Answers in short paragraphs"
        settings.addMemory()
        #expect(settings.memoryInput.isEmpty)
        #expect(settings.memories.map(\.content) == ["Answers in short paragraphs", "I write Rust and Swift"])
        settings.deleteMemory(try #require(settings.memories.first).id)
        settings.reloadWorkspace()
        #expect(settings.memories.map(\.content) == ["I write Rust and Swift"])
        settings.clearMemories()
        settings.reloadWorkspace()
        #expect(settings.memories.isEmpty)
    }

    @Test func realCoreReloadKeepsTextStillBeingEdited() throws {
        let f = try AiCoreFixture("ai-drafts")
        let settings = AiSettingsModel(core: f.core)
        settings.profile = "Designer"
        settings.systemPrompt = "Answer briefly (not saved yet)"
        settings.saveProfile()
        // Saving one field reloads the section, as the settings event does in the app.
        settings.reload()
        #expect(settings.profile == "Designer")
        #expect(settings.systemPrompt == "Answer briefly (not saved yet)", "an unsaved draft survives")
        settings.saveSystemPrompt()
        settings.reload()
        #expect(f.core.stringSetting("ai.system_prompt") == "Answer briefly (not saved yet)")
        try f.core.setSetting("ai.profile", "\"Changed elsewhere\"")
        settings.reload()
        #expect(settings.profile == "Changed elsewhere", "a field with no edit follows the core")
    }

    @Test func realCoreSettingsWritesAreValidated() throws {
        let f = try AiCoreFixture("ai-settings")
        let settings = AiSettingsModel(core: f.core)
        settings.setQuickAiTab(true)
        #expect(f.core.boolSetting("ai.quick_ai_tab") == true)
        settings.setDefaultProvider(AiProviderID.openAI)
        #expect(f.core.stringSetting("ai.default_provider") == AiProviderID.openAI)
        #expect(settings.defaultModel == f.core.stringSetting("ai.default_model"))
        #expect(settings.models.contains { $0.providerID == AiProviderID.openAI && $0.id == settings.defaultModel })
        settings.setTemperature("1.3")
        #expect(f.core.stringSetting("ai.temperature") == "1.3")
        settings.setTemperature("9")
        #expect(settings.temperature == "1.3")
        settings.lmStudioURL = "https://example.com"
        settings.saveLocalURL(AiProviderID.lmStudio)
        #expect(settings.errorText != nil)
        settings.lmStudioURL = "http://localhost:1235"
        settings.saveLocalURL(AiProviderID.lmStudio)
        #expect(settings.errorText == nil)
        #expect(f.core.stringSetting("ai.lmstudio_url") == "http://localhost:1235")
        settings.profile = "Designer in Lisbon"
        settings.saveProfile()
        #expect(f.core.stringSetting("ai.profile") == "Designer in Lisbon")
    }

    // MARK: Scripted core

    @Test func quickFixPastesTheCleanedFixOnlyForItsOwnStream() throws {
        let core = FakeCore()
        core.state.withLock { $0.aiReplies["ask"] = streamStarted }
        let ai = AiController(core: core, log: RecordingLogSink())
        var pasted: [(String, String?)] = []
        var statuses: [String] = []
        ai.onReplaceSelection = { pasted.append(($0, $1)) }
        ai.onStatus = { statuses.append($0) }

        ai.runQuickFix(selection: "  ", bundleID: "com.example.Mail")
        #expect(core.aiCommands(op: "ask").isEmpty, "nothing selected, nothing asked")

        ai.runQuickFix(selection: "teh text", bundleID: "com.example.Mail")
        let ask = try #require(core.aiCommands(op: "ask").first)
        #expect(ask.contains(AiBuiltinCommand.fixSpelling) && ask.contains("teh text"))
        #expect(ai.isFixing)

        core.state.withLock { $0.aiReplies["stream_snapshot"] = streamDone.replacingOccurrences(of: ":7", with: ":8") }
        ai.coreChanged()
        #expect(pasted.isEmpty, "another stream's reply is never pasted")

        core.state.withLock { $0.aiReplies["stream_snapshot"] = streamDone }
        ai.coreChanged()
        #expect(pasted.count == 1)
        #expect(pasted.first?.0 == "Fixed text.")
        #expect(pasted.first?.1 == "com.example.Mail")
        #expect(!ai.isFixing)
        ai.coreChanged()
        #expect(pasted.count == 1, "pasted once")
        #expect(statuses.contains("Select some text to fix first"))
    }

    @Test func streamingTicksOnlyMoveTheStream() {
        let core = FakeCore()
        core.state.withLock { $0.aiReplies["stream_snapshot"] = streamStarted }
        let ai = AiController(core: core, log: RecordingLogSink())
        #expect(ai.coreChanged(), "idle to streaming is more than a tick")
        let revision = ai.revision
        #expect(!ai.coreChanged(), "a second streaming snapshot is a tick")
        #expect(ai.revision == revision)
        core.state.withLock { $0.aiReplies["stream_snapshot"] = streamDone }
        #expect(ai.coreChanged())
        #expect(ai.revision == revision + 1)
    }

    @Test func cleanReplacementStripsOneFenceAndWhitespace() {
        #expect(AiController.cleanReplacement("  hello \n") == "hello")
        #expect(AiController.cleanReplacement("```\nfixed\n```") == "fixed")
        #expect(AiController.cleanReplacement("```text\nline one\nline two\n```") == "line one\nline two")
        #expect(AiController.cleanReplacement("keep ``` inside") == "keep ``` inside")
    }

    @Test func requestsCarryOnlyFieldsThatHoldSomething() throws {
        let core = FakeCore()
        let ai = AiController(core: core, log: RecordingLogSink())
        ai.ask(
            AiAskRequest(
                prompt: "hi \"there\"", provider: AiProviderID.lmStudio, contextTags: ["@screen"],
                image: AiImageAttachment(base64: "AAAA")))
        let json = try #require(core.aiCommands(op: "ask").first)
        let object = try #require(
            try JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any])
        #expect(object["prompt"] as? String == "hi \"there\"")
        #expect(object["provider"] as? String == "lmstudio")
        #expect(object["model"] == nil && object["selection"] == nil)
        #expect(object["image_base64"] as? String == "AAAA")
        #expect(object["image_mime"] as? String == "image/png")
        #expect(object["context_tags"] as? [String] == ["@screen"])
    }

    @Test func quickAiModelOnlyShowsItsOwnStreamAndEscStopsFirst() {
        let core = FakeCore()
        core.state.withLock {
            $0.aiReplies["ask"] = streamStarted
            $0.aiReplies["cancel"] = streamStarted.replacingOccurrences(of: "streaming", with: "cancelled")
        }
        let ai = AiController(core: core, log: RecordingLogSink())
        let quick = QuickAiModel(ai: ai, capture: nil)
        #expect(quick.reply == nil)
        quick.prompt = "  "
        quick.submit()
        #expect(core.aiCommands(op: "ask").isEmpty)
        quick.prompt = "hello"
        quick.submit()
        #expect(quick.isStreaming)
        var closed = false
        quick.onClose = { closed = true }
        quick.cancelOrClose()
        #expect(core.aiCommands(op: "cancel").count == 1)
        #expect(!closed, "Esc stops a running reply first")
        quick.cancelOrClose()
        #expect(closed)
    }

    @Test func chatEscStopsOnlyTheOpenChatsRunningReply() {
        let core = FakeCore()
        let chat = """
            {"chat":{"id":"c1","title":"T","provider":"ollama","model":"m","pinned":false,"archived":false,\
            "created_at":1,"updated_at":1},"messages":[]}
            """
        let running = streamStarted.replacingOccurrences(
            of: "\"mode\":\"command\",\"chat_id\":\"\"", with: "\"mode\":\"chat\",\"chat_id\":\"c1\"")
        core.state.withLock {
            $0.aiReplies["chat_get"] = chat
            $0.aiReplies["stream_snapshot"] = running
        }
        let ai = AiController(core: core, log: RecordingLogSink())
        let window = AiChatModel(ai: ai, capture: nil)
        #expect(!window.stopIfStreaming(), "nothing running: Esc closes the window")
        window.select("c1")
        #expect(window.chat?.id == "c1")
        ai.coreChanged()
        #expect(window.liveReply != nil)
        #expect(window.stopIfStreaming())
        #expect(core.aiCommands(op: "cancel").count == 1)
        window.select(nil)
        #expect(window.liveReply == nil, "another chat's reply is not this window's to stop")
    }

    @Test func screenTagCapturesOnceAndAsksForPermission() {
        let core = FakeCore()
        let ai = AiController(core: core, log: RecordingLogSink())
        let capture = RecordingAiScreenCapture()
        let quick = QuickAiModel(ai: ai, capture: capture)
        quick.prompt = "what is on @screen"
        quick.promptChanged()
        #expect(capture.captures == 1)
        #expect(quick.image?.base64 == Data([0x89, 0x50, 0x4E, 0x47]).base64EncodedString())
        quick.promptChanged()
        #expect(capture.captures == 1, "one picture per prompt")
        quick.toggle(.screen)
        #expect(quick.image == nil)

        capture.hasPermission = false
        quick.toggle(.screen)
        #expect(capture.requests == 1)
        #expect(quick.image == nil)
        #expect(quick.statusText?.contains("Screen Recording") == true)

        // Typing goes on with @screen in the prompt: one permission request, not one per key.
        quick.prompt = "look at @screen"
        quick.promptChanged()
        quick.prompt = "look at @screen now"
        quick.promptChanged()
        quick.prompt = "look at @screen now please"
        quick.promptChanged()
        #expect(capture.requests == 2)
        quick.prompt = "no tag"
        quick.promptChanged()
        quick.prompt = "again @screen"
        quick.promptChanged()
        #expect(capture.requests == 3, "a new mention may ask again")
    }

    @Test func aScreenshotGoesWithOnePromptOnly() throws {
        let core = FakeCore()
        core.state.withLock { $0.aiReplies["ask"] = streamStarted }
        let ai = AiController(core: core, log: RecordingLogSink())
        let quick = QuickAiModel(ai: ai, capture: RecordingAiScreenCapture())
        quick.toggle(.screen)
        #expect(quick.image != nil)
        quick.submit()
        #expect(quick.image == nil)
        #expect(try #require(core.aiCommands(op: "ask").first).contains("image_base64"))
        quick.prompt = "follow up"
        quick.submit()
        #expect(try #require(core.aiCommands(op: "ask").last).contains("image_base64") == false)
    }

    @Test func chatComposerScreenTagCapturesOnce() {
        let ai = AiController(core: FakeCore(), log: RecordingLogSink())
        let capture = RecordingAiScreenCapture()
        let chat = AiChatModel(ai: ai, capture: capture)
        chat.composer = "what is on @screen"
        chat.composerChanged()
        chat.composer = "what is on @screen here"
        chat.composerChanged()
        #expect(capture.captures == 1)
        #expect(chat.image != nil)
    }

    @Test func windowsOpenAndEscStopsBeforeClosing() {
        let core = FakeCore()
        core.state.withLock {
            $0.aiReplies["ask"] = streamStarted
            $0.aiReplies["cancel"] = streamStarted.replacingOccurrences(of: "streaming", with: "cancelled")
        }
        let ai = AiController(core: core, log: RecordingLogSink())
        let quick = QuickAiController(
            ai: ai, capture: nil, activator: AiTestActivator(), scheduler: ManualScheduler(), probe: nil,
            registry: HostedWindows())
        quick.orderFront = { _ in }
        quick.isKey = { _ in true }
        let model = quick.show(prompt: "hello", run: true)
        #expect(quick.isOpen)
        #expect(model.isStreaming)
        quick.window?.cancelOperation(nil)
        #expect(core.aiCommands(op: "cancel").count == 1)
        #expect(quick.isOpen, "the first Esc stops the reply")
        quick.window?.cancelOperation(nil)
        #expect(!quick.isOpen, "the second Esc closes")
        #expect(quick.model == nil)

        let chat = AiChatWindowController(
            ai: ai, capture: nil, activator: AiTestActivator(), scheduler: ManualScheduler(), probe: nil,
            registry: HostedWindows())
        chat.orderFront = { _ in }
        chat.isKey = { _ in true }
        chat.show(selection: "picked text")
        #expect(chat.isOpen)
        #expect(chat.model?.selection == "picked text")
        chat.window?.cancelOperation(nil)
        #expect(!chat.isOpen, "nothing running: Esc closes")
    }

    @Test func contextChipsToggleTagsInThePrompt() {
        #expect(AiContextChips.toggled(.notes, in: "") == "@notes ")
        #expect(AiContextChips.toggled(.notes, in: "summarize") == "summarize @notes ")
        #expect(AiContextChips.toggled(.notes, in: "summarize @notes") == "summarize")
        #expect(AiContextTag.mentioned(in: "see @Clipboard and @files.") == [.clipboard, .files])
        #expect(AiContextTag.mentioned(in: "mail@notes.com @screenshot").isEmpty)
    }

    @Test func modelProvidersNormalizeToCommandIDs() {
        #expect(AiProviderID.normalized("lm_studio") == AiProviderID.lmStudio)
        #expect(AiProviderID.normalized("open_ai") == AiProviderID.openAI)
        #expect(AiProviderID.normalized("open_router") == AiProviderID.openRouter)
        #expect(AiProviderID.normalized("ollama") == AiProviderID.ollama)
        #expect(AiBuiltinCommand.id(forFlashCommand: "ai_explain") == "builtin.explain_simply")
        #expect(AiBuiltinCommand.id(forFlashCommand: "ai_quick_fix") == AiBuiltinCommand.fixSpelling)
        #expect(AiBuiltinCommand.id(forFlashCommand: "ai_chat") == nil)
    }

    @Test func settingsValidationRules() {
        #expect(AiSettingsModel.isValidTemperature("0"))
        #expect(AiSettingsModel.isValidTemperature("2.0"))
        #expect(!AiSettingsModel.isValidTemperature("2.1"))
        #expect(!AiSettingsModel.isValidTemperature("warm"))
        #expect(AiSettingsModel.temperatures.allSatisfy { AiSettingsModel.isValidTemperature($0) })
        #expect(AiSettingsModel.isLoopbackURL("http://127.0.0.1:11434"))
        #expect(AiSettingsModel.isLoopbackURL("http://localhost:1234"))
        #expect(!AiSettingsModel.isLoopbackURL("https://127.0.0.1:1234"))
        #expect(!AiSettingsModel.isLoopbackURL("http://192.168.1.4:11434"))
        var draft = AiCommandDraft()
        #expect(AiSettingsModel.validate(draft) == "Give the command a title")
        draft.title = "T"
        draft.prompt = "P"
        #expect(AiSettingsModel.validate(draft) == nil)
    }

    @Test func downscaledScreenFitsTheLongSide() throws {
        let space = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let ctx = try #require(
            CGContext(
                data: nil, width: 400, height: 100, bitsPerComponent: 8, bytesPerRow: 1600, space: space,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        let image = try #require(ctx.makeImage())
        let png = try #require(LiveAiScreenCapture.downscaledPNG(image, maxPixels: 200))
        let decoded = try #require(NSBitmapImageRep(data: png))
        #expect(decoded.pixelsWide == 200 && decoded.pixelsHigh == 50)
    }

    // MARK: Tab and icons

    @Test func tabOpensQuickAiOnlyWhenTurnedOnAndTyped() {
        let core = FakeCore()
        let ai = AiController(core: core, log: RecordingLogSink())
        #expect(!ai.acceptsTab(query: "hello"), "off by default")
        try? core.setSetting("ai.quick_ai_tab", "true")
        #expect(ai.acceptsTab(query: "hello"))
        #expect(!ai.acceptsTab(query: "   "))
        try? core.setSetting("ai.enabled", "false")
        #expect(!ai.acceptsTab(query: "hello"))
    }

    @Test func rootTabKeepsClipboardUnlessQuickAiTakesTheQuery() {
        let tab = #selector(NSResponder.insertTab(_:))
        let f = ControllerFixture()
        f.controller.show()
        var asked: [String] = []
        f.controller.onQuickAiTab = { query in
            asked.append(query)
            return false
        }
        f.controller.content.field.stringValue = "notes"
        _ = f.controller.control(f.controller.content.field, textView: NSTextView(), doCommandBy: tab)
        #expect(asked == ["notes"])
        #expect(f.session.scope == .clipboard, "declined: Clipboard History as before")
        f.controller.hide(.escape)

        let g = ControllerFixture()
        g.controller.show()
        var taken: [String] = []
        g.controller.onQuickAiTab = { query in
            taken.append(query)
            return true
        }
        _ = g.controller.control(g.controller.content.field, textView: NSTextView(), doCommandBy: tab)
        #expect(taken.isEmpty, "an empty query never asks")
        #expect(g.session.scope == .clipboard)
        g.controller.hide(.escape)
        g.controller.show()
        g.controller.content.field.stringValue = "what is swift"
        _ = g.controller.control(g.controller.content.field, textView: NSTextView(), doCommandBy: tab)
        #expect(taken == ["what is swift"])
        #expect(g.session.scope == .root, "Quick AI took the query")
        g.controller.hide(.escape)
    }

    @Test func everyAiCommandHasAnExistingSymbolAndTone() {
        let keys = [
            "ai.quick", "ai.chat", "ai.commands", "ai.quick_fix", "ai.models", "ai.dictate", "ai.improve_writing",
            "ai.summarize", "ai.explain", "ai.find_bugs",
        ]
        for key in keys {
            let symbol = CommandSymbols.symbol(forIconKey: key)
            #expect(symbol != CommandSymbols.fallbackSymbol, "\(key)")
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil, "\(symbol)")
            let row = ResultRow(title: "Row", iconKey: key, accessory: "", kind: ResultRow.commandKind)
            #expect(FlashIconTone.forResultRow(row) == .magenta, "\(key)")
        }
        #expect(CommandSymbols.symbol(forIconKey: "ai.future_command") == "sparkles")
        #expect(FlashIconTone.forSettingsPage(.ai) == .magenta)
        for tag in AiContextTag.allCases {
            #expect(NSImage(systemSymbolName: tag.symbol, accessibilityDescription: nil) != nil, "\(tag.symbol)")
        }
    }

    @Test func settingsOpenOnTheAiPage() {
        let model = SettingsModel(
            core: FakeCore(), loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil,
            proxyReader: SystemProxyReader(copySettings: { [:] }))
        model.focus(.ai)
        #expect(model.page == .ai)
        #expect(SettingsSidebar.extensionPages.contains(.ai))
        model.detach()
    }

    @Test func syntaxHighlighterPreservesTextAndColorsTokens() {
        let swift = """
            // comment
            @MainActor
            struct Demo: View {
                let title: String = "Flash"
                var count = 42
            }
            """
        let highlighted = AiSyntaxHighlighter.highlight(swift, language: "swift", dark: true)
        #expect(String(highlighted.characters) == swift)
        let distinctColors = Set(highlighted.runs.compactMap { $0.foregroundColor?.description })
        #expect(distinctColors.count >= 5, "keywords, types, strings, numbers, comments, attributes all colorize")

        let python = "# py comment\ndef add(x):\n    return x + 1\n"
        let pyHighlighted = AiSyntaxHighlighter.highlight(python, language: "python", dark: false)
        #expect(String(pyHighlighted.characters) == python)
        #expect(Set(pyHighlighted.runs.compactMap { $0.foregroundColor?.description }).count >= 3)
    }
}
