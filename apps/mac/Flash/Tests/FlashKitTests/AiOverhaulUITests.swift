import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class AiOverhaulTestActivator: AppActivator {
    func activate() {}
    func activateIgnoringOtherApps() {}
    func setRegularPolicy(_ regular: Bool) {}
}

@MainActor
struct AiOverhaulUITests {

    // MARK: 1. AiMarkdownParser

    @Test func markdownParserHandlesTablesListsTasksRulesStreamingFencesAndInlineCode() throws {
        let doc = """
            # Overview

            Here is `inlineCode` and **bold**.

            | Name | Score | Status |
            | :--- | :---: | ---: |
            | Alpha | 95 | Ready |
            | Beta | 88 | Pending |

            - Top bullet
              - Nested bullet
                - Deep bullet

            1. First step
            2. Second step
              1. Sub step

            - [ ] Write docs
            - [x] Ship release

            ---

            > Quoted note

            ```rust
            fn main() {
                println!("streaming");
            """

        let blocks = AiMarkdownParser.parse(doc)

        #expect(blocks.contains(.heading(id: 0, level: 1, text: "Overview")))
        #expect(blocks.contains(.paragraph(id: 1, text: "Here is `inlineCode` and **bold**.")))

        let table = blocks.first {
            if case .table = $0 { return true }
            return false
        }
        guard case .table(_, let headers, let alignments, let rows) = table else {
            Issue.record("Expected table block")
            return
        }
        #expect(headers == ["Name", "Score", "Status"])
        #expect(alignments == [.leading, .center, .trailing])
        #expect(rows == [["Alpha", "95", "Ready"], ["Beta", "88", "Pending"]])

        let bullets = blocks.first {
            if case .bulletList = $0 { return true }
            return false
        }
        guard case .bulletList(_, let bulletItems) = bullets else {
            Issue.record("Expected bullet list block")
            return
        }
        #expect(bulletItems.map(\.indent) == [0, 1, 2])
        #expect(bulletItems.map(\.text) == ["Top bullet", "Nested bullet", "Deep bullet"])

        let ordered = blocks.first {
            if case .orderedList = $0 { return true }
            return false
        }
        guard case .orderedList(_, let orderedItems) = ordered else {
            Issue.record("Expected ordered list block")
            return
        }
        #expect(orderedItems.map(\.number) == [1, 2, 1])
        #expect(orderedItems.map(\.indent) == [0, 0, 1])

        let tasks = blocks.first {
            if case .taskList = $0 { return true }
            return false
        }
        guard case .taskList(_, let taskItems) = tasks else {
            Issue.record("Expected task list block")
            return
        }
        #expect(
            taskItems == [
                AiMarkdownTaskItem(indent: 0, checked: false, text: "Write docs"),
                AiMarkdownTaskItem(indent: 0, checked: true, text: "Ship release"),
            ])

        #expect(
            blocks.contains {
                if case .horizontalRule = $0 { return true }
                return false
            })

        #expect(
            blocks.contains {
                if case .quote(_, let text) = $0 { return text == "Quoted note" }
                return false
            })

        guard case .code(_, let lang, let code, let isClosed) = blocks.last else {
            Issue.record("Expected trailing streaming code block")
            return
        }
        #expect(lang == "rust")
        #expect(!isClosed, "unclosed streaming fence still renders as a code block")
        #expect(code.contains("println!(\"streaming\")"))

        let inline = AiMarkdownParser.inlineAttributed("Run `cargo test` now", dark: true)
        #expect(String(inline.characters) == "Run cargo test now")
        let hasCodeBackground = inline.runs.contains { $0.backgroundColor != nil }
        #expect(hasCodeBackground, "inline code receives a tinted pill fill")
    }

    // MARK: 2. Inline Quick AI (? prefix, Tab routing, state transitions)

    @Test func inlineQuickAiPrefixAndTabRoutingAndStateTransitions() throws {
        let core = FakeCore()
        let stateJSON = """
            {
                "enabled":true,
                "default_provider":"anthropic",
                "default_model":"claude-sonnet-4-5",
                "effective_default_provider":"anthropic",
                "effective_default_model":"claude-sonnet-4-5",
                "quick_ai_tab":true,
                "temperature":"0.7",
                "reasoning_effort":"medium",
                "profile":"",
                "memory_enabled":false,
                "system_prompt":"",
                "routing":{
                    "quick_provider":"gemini",
                    "quick_model":"gemini-2.5-flash",
                    "quick_prefix_enabled":true,
                    "quick_inline_mode":true,
                    "custom_openai_name":"Custom OpenAI",
                    "custom_openai_url":"",
                    "chat_pinned":false,
                    "chat_send_on_enter":true,
                    "auto_mcp_tools":true,
                    "mcp_allow_readonly_session":false
                },
                "providers":[
                    {"id":"gemini","name":"Google Gemini","is_local":false,"is_cli":false,"cli_installed":false,"base_url":"https://generativelanguage.googleapis.com","has_key":true,"reachable":true,"model_count":1,"supports_tools":true,"supports_vision":true},
                    {"id":"anthropic","name":"Anthropic","is_local":false,"is_cli":false,"cli_installed":false,"base_url":"https://api.anthropic.com","has_key":true,"reachable":true,"model_count":1,"supports_tools":true,"supports_vision":true}
                ],
                "models":[
                    {"id":"gemini-2.5-flash","name":"Gemini 2.5 Flash","provider":"gemini","supports_vision":true,"supports_tools":true,"local_discovered":false},
                    {"id":"claude-sonnet-4-5","name":"Claude Sonnet 4.5","provider":"anthropic","supports_vision":true,"supports_tools":true,"local_discovered":false}
                ],
                "stream":{"stream_id":0,"status":"idle","mode":"quick","chat_id":"","provider":"","model":"","prompt":"","text":"","error":"","context_tags":[],"started_at":0},
                "counts":{"chats":0,"custom_commands":0,"memories":0,"quick_history":0}
            }
            """
        let streamReply = """
            {"stream_id":42,"status":"done","mode":"quick","chat_id":"","provider":"gemini","model":"gemini-2.5-flash",\
            "prompt":"rebase","text":"Use git rebase -i","error":"","context_tags":["@clipboard"],"started_at":1}
            """
        core.state.withLock {
            $0.aiState = stateJSON
            $0.aiReplies["ask"] = streamReply
            $0.aiReplies["cancel"] = streamReply.replacingOccurrences(of: "done", with: "cancelled")
        }

        let ai = AiController(core: core, log: RecordingLogSink())
        ai.ensureLoaded()

        #expect(ai.extractInlinePrefix(from: "? how to rebase") == "how to rebase")
        #expect(ai.extractInlinePrefix(from: "how to rebase") == nil)
        #expect(ai.effectiveQuickProvider == "gemini")
        #expect(ai.effectiveQuickModel == "gemini-2.5-flash")
        #expect(!AiInlineQuickModel.nativeContextTags.map(\.rawValue).contains("@browser"))
        #expect(AiInlineQuickModel.nativeContextTags == [.clipboard, .selection, .window, .notes, .calendar])

        // LauncherController ? prefix triggers inline surface and Enter asks using fast Quick model.
        let fixture = ControllerFixture()
        let inline = AiInlineQuickModel(ai: ai)
        inline.toggleTag(.clipboard)
        var pasted: String?
        inline.onPaste = { pasted = $0 }

        fixture.controller.onInlineQuickAiPrefix = { prompt, _ in
            inline.enteredByPrefix = true
            inline.prompt = prompt
            fixture.controller.presentInlineQuickAi(model: inline, fieldText: nil)
            return true
        }
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "? how to rebase"
        fixture.controller.controlTextDidChange(
            Notification(name: NSControl.textDidChangeNotification, object: fixture.controller.content.field))
        #expect(fixture.controller.isShowingInlineQuickAi)

        let enter = #selector(NSResponder.insertNewline(_:))
        _ = fixture.controller.control(fixture.controller.content.field, textView: NSTextView(), doCommandBy: enter)
        let askJSON = try #require(core.aiCommands(op: "ask").first)
        #expect(askJSON.contains("\"provider\":\"gemini\""))
        #expect(askJSON.contains("\"model\":\"gemini-2.5-flash\""))
        #expect(askJSON.contains("@clipboard"))
        #expect(inline.hasReply)

        // Pressing Enter again once done pastes the reply directly to the last app.
        _ = fixture.controller.control(fixture.controller.content.field, textView: NSTextView(), doCommandBy: enter)
        #expect(pasted == "Use git rebase -i")

        // Pop-out preserves prompt and stream in floating QuickAiModel.
        let popped = QuickAiModel(ai: ai, capture: nil)
        popped.adoptInline(inline)
        #expect(popped.streamID == 42)
        #expect(popped.replyText == "Use git rebase -i")

        // Esc dismisses inline Quick AI cleanly back to Root Search.
        let esc = #selector(NSResponder.cancelOperation(_:))
        _ = fixture.controller.control(fixture.controller.content.field, textView: NSTextView(), doCommandBy: esc)
        #expect(!fixture.controller.isShowingInlineQuickAi)
    }

    // MARK: 3. Selection AI Palette (preset order, recent translate languages, clean_replacement)

    @Test func selectionPalettePresetOrderingRecentLanguagesAndCleanReplacement() throws {
        let suiteName = "flash.test.selection.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let core = FakeCore()
        let commandsJSON = """
            {"commands":[
                {"id":"builtin.find_bugs","title":"Find Bugs","prompt":"Find bugs in {selection}","icon":"ai.find_bugs","provider":"","model":"","temperature":"","slug":"bugs","output_mode":"inline","is_builtin":true,"updated_at":0},
                {"id":"custom-1","title":"Make Pirate","prompt":"Rewrite as pirate: {selection}","icon":"ai.commands","provider":"","model":"","temperature":"","slug":"pirate","output_mode":"replace","is_builtin":false,"updated_at":10},
                {"id":"builtin.fix_spelling","title":"Fix Spelling & Grammar","prompt":"Fix {selection}","icon":"ai.quick_fix","provider":"","model":"","temperature":"","slug":"fix","output_mode":"replace","is_builtin":true,"updated_at":0},
                {"id":"builtin.translate","title":"Translate","prompt":"Translate {selection} to {argument}","icon":"ai.translate","provider":"","model":"","temperature":"","slug":"translate","output_mode":"replace","is_builtin":true,"updated_at":0},
                {"id":"builtin.make_concise","title":"Make Concise","prompt":"Shorten {selection}","icon":"ai.make_concise","provider":"","model":"","temperature":"","slug":"concise","output_mode":"replace","is_builtin":true,"updated_at":0}
            ]}
            """
        let streamReply = """
            {"stream_id":99,"status":"done","mode":"command","chat_id":"","provider":"openai","model":"gpt-4.1-mini",\
            "prompt":"translate","text":"```markdown\\nMerhaba dunya\\n```","error":"","context_tags":[],"started_at":1}
            """
        core.state.withLock {
            $0.aiReplies["command_list"] = commandsJSON
            $0.aiReplies["ask"] = streamReply
            $0.aiReplies["clean_replacement"] = "{\"text\":\"Merhaba dunya\"}"
        }

        let ai = AiController(core: core, log: RecordingLogSink())
        let palette = AiSelectionPaletteModel(
            ai: ai, selection: "Hello world", sourceApp: "Mail", targetBundleID: "com.apple.mail", defaults: defaults)

        // Canonical built-in ordering first, custom presets appended after.
        #expect(
            palette.presets.map(\.id) == [
                AiBuiltinCommand.fixSpelling,
                AiBuiltinCommand.makeConcise,
                AiBuiltinCommand.translate,
                AiBuiltinCommand.findBugs,
                "custom-1",
            ])

        // Recent translate language pills persist, deduplicate case-insensitively, and cap at 3.
        #expect(palette.recentTranslateLanguages == ["English", "Turkish", "German"])
        #expect(palette.runTranslate(language: "Japanese"))
        #expect(palette.recentTranslateLanguages == ["Japanese", "English", "Turkish"])
        palette.recordTranslateLanguage("english")
        #expect(palette.recentTranslateLanguages == ["english", "Japanese", "Turkish"])

        // clean_replacement wired through core strips markdown fences on Replace & Insert Below.
        var replaced: (String, String?)?
        var inserted: (String, String, String?)?
        palette.onReplace = { replaced = ($0, $1) }
        palette.onInsertBelow = { inserted = ($0, $1, $2) }

        #expect(palette.cleanedReply == "Merhaba dunya")
        #expect(!core.aiCommands(op: "clean_replacement").isEmpty)

        palette.replaceSelection()
        #expect(replaced?.0 == "Merhaba dunya")
        #expect(replaced?.1 == "com.apple.mail")

        palette.insertBelowSelection()
        #expect(inserted?.0 == "Hello world")
        #expect(inserted?.1 == "Merhaba dunya")
        #expect(inserted?.2 == "com.apple.mail")
    }

    // MARK: 4. AI Chat Composer Triggers, Ready-Only Filtering, Date Groups, Pin Toggle, Read-Only Tools

    @Test func chatComposerSlashAndMentionTriggersDateGroupsPinToggleAndReadOnlyTools() throws {
        let core = FakeCore()
        let stateJSON = """
            {
                "enabled":true,
                "default_provider":"openai",
                "default_model":"gpt-4.1",
                "effective_default_provider":"openai",
                "effective_default_model":"gpt-4.1",
                "quick_ai_tab":false,
                "temperature":"0.7",
                "reasoning_effort":"medium",
                "profile":"",
                "memory_enabled":false,
                "system_prompt":"",
                "routing":{
                    "quick_provider":"","quick_model":"","quick_prefix_enabled":true,"quick_inline_mode":true,
                    "custom_openai_name":"Custom OpenAI","custom_openai_url":"",
                    "chat_pinned":false,"chat_send_on_enter":true,"auto_mcp_tools":true,"mcp_allow_readonly_session":false
                },
                "providers":[
                    {"id":"openai","name":"OpenAI","is_local":false,"is_cli":false,"cli_installed":false,"base_url":"https://api.openai.com","has_key":true,"reachable":true,"model_count":1,"supports_tools":true,"supports_vision":true},
                    {"id":"anthropic","name":"Anthropic","is_local":false,"is_cli":false,"cli_installed":false,"base_url":"https://api.anthropic.com","has_key":false,"reachable":false,"model_count":0,"supports_tools":true,"supports_vision":true},
                    {"id":"ollama","name":"Ollama","is_local":true,"is_cli":false,"cli_installed":false,"base_url":"http://127.0.0.1:11434","has_key":true,"reachable":false,"model_count":0,"supports_tools":true,"supports_vision":true}
                ],
                "models":[
                    {"id":"gpt-4.1","name":"GPT-4.1","provider":"openai","supports_vision":true,"supports_tools":true,"local_discovered":false},
                    {"id":"claude-sonnet-4-5","name":"Claude Sonnet 4.5","provider":"anthropic","supports_vision":true,"supports_tools":true,"local_discovered":false},
                    {"id":"llama3.2","name":"Llama 3.2","provider":"ollama","supports_vision":false,"supports_tools":true,"local_discovered":false}
                ],
                "stream":{"stream_id":55,"status":"awaiting_tool_approval","mode":"chat","chat_id":"c1","provider":"openai","model":"gpt-4.1","prompt":"check","text":"","error":"","context_tags":[],"started_at":1,"pending_tool_calls":[{"call_id":"tc-1","server":"flash","tool":"notes_search","arguments_preview":"{}","is_mutating":false,"acl_allowed":true}],"tool_events":[]},
                "counts":{"chats":1,"custom_commands":0,"memories":0,"quick_history":0}
            }
            """
        let commandsJSON = """
            {"commands":[
                {"id":"builtin.summarize","title":"Summarize","prompt":"Summarize {selection}","icon":"ai.summarize","provider":"","model":"","temperature":"","slug":"summarize","output_mode":"inline","is_builtin":true,"updated_at":0},
                {"id":"builtin.explain_simply","title":"Explain Simply","prompt":"Explain {selection}","icon":"ai.explain","provider":"","model":"","temperature":"","slug":"explain","output_mode":"inline","is_builtin":true,"updated_at":0}
            ]}
            """
        let chatDetailJSON = """
            {"chat":{"id":"c1","title":"Architecture","provider":"openai","model":"gpt-4.1","pinned":false,"archived":false,"created_at":1,"updated_at":1},"messages":[]}
            """
        core.state.withLock {
            $0.aiState = stateJSON
            $0.aiReplies["command_list"] = commandsJSON
            $0.aiReplies["chat_get"] = chatDetailJSON
            $0.aiReplies["chat_export"] =
                "{\"chat_id\":\"c1\",\"title\":\"Architecture\",\"markdown\":\"# Architecture\\n\"}"
            $0.aiReplies["tool_approve"] = "{\"ok\":true}"
        }

        let ai = AiController(core: core, log: RecordingLogSink())
        ai.ensureLoaded()

        // Ready-only model filtering excludes unconfigured Anthropic and offline Ollama.
        #expect(ai.usableModels.map(\.id) == ["gpt-4.1"])

        let chatCtrl = AiChatWindowController(
            ai: ai, capture: nil, activator: AiOverhaulTestActivator(), scheduler: ManualScheduler(), probe: nil,
            registry: HostedWindows())
        chatCtrl.orderFront = { _ in }
        chatCtrl.isKey = { _ in true }
        let chatModel = chatCtrl.show(chatID: "c1")

        // Unpinned by default (normal window level, not forced .floating); toggling switches level.
        #expect(!chatModel.isPinned)
        #expect(chatCtrl.window?.level == .normal)
        chatModel.togglePinWindow()
        #expect(chatModel.isPinned)
        #expect(chatCtrl.window?.level == .floating)
        chatModel.togglePinWindow()
        #expect(!chatModel.isPinned)
        #expect(chatCtrl.window?.level == .normal)

        // Synced model matches selected chat.
        #expect(chatModel.model?.id == "gpt-4.1")

        // Slash preset trigger & expansion.
        chatModel.composer = "/sum"
        #expect(chatModel.slashQuery == "sum")
        #expect(chatModel.filteredSlashCommands.map(\.id) == ["builtin.summarize"])
        chatModel.applySlashCommand(try #require(chatModel.filteredSlashCommands.first))
        #expect(chatModel.composer.contains("@selection"))

        // Context @ mention trigger excludes @browser and inserts cleanly.
        chatModel.composer = "Check @win"
        #expect(chatModel.mentionQuery == "win")
        #expect(chatModel.filteredMentionTags == [.window])
        #expect(!AiContextTag.allCases.map(\.rawValue).contains("@browser"))
        chatModel.insertMentionTag(.window)
        #expect(chatModel.composer == "Check @window ")

        // Allow Read-Only for Chat sends `allow_readonly_session` decision.
        #expect(chatModel.approveToolCall(callId: "tc-1", allow: true, allowReadOnlySession: true))
        let approveCmd = try #require(core.aiCommands(op: "tool_approve").first)
        #expect(approveCmd.contains("\"decision\":\"allow_readonly_session\""))

        // Export chat invokes handler with Markdown.
        var exported: (String, String)?
        chatModel.exportHandler = { name, md in
            exported = (name, md)
            return true
        }
        #expect(chatModel.exportChat())
        #expect(exported?.0 == "Architecture.md")
        #expect(exported?.1.contains("# Architecture") == true)

        // Date-grouped sidebar buckets.
        let now = Date(timeIntervalSince1970: 1_750_000_000)
        let cal = Calendar(identifier: .gregorian)
        let day: Int64 = 86_400
        let sampleChats = [
            AiChat(
                id: "t", title: "Today", provider: "openai", model: "gpt-4.1", pinned: false, archived: false,
                createdAt: Int64(now.timeIntervalSince1970), updatedAt: Int64(now.timeIntervalSince1970)),
            AiChat(
                id: "y", title: "Yesterday", provider: "openai", model: "gpt-4.1", pinned: false, archived: false,
                createdAt: Int64(now.timeIntervalSince1970) - day, updatedAt: Int64(now.timeIntervalSince1970) - day),
            AiChat(
                id: "w", title: "Week", provider: "openai", model: "gpt-4.1", pinned: false, archived: false,
                createdAt: Int64(now.timeIntervalSince1970) - 3 * day,
                updatedAt: Int64(now.timeIntervalSince1970) - 3 * day),
            AiChat(
                id: "o", title: "Old", provider: "openai", model: "gpt-4.1", pinned: false, archived: false,
                createdAt: Int64(now.timeIntervalSince1970) - 20 * day,
                updatedAt: Int64(now.timeIntervalSince1970) - 20 * day),
        ]
        let groups = AiChatDateBucket.group(sampleChats, now: now, calendar: cal)
        #expect(groups.map(\.bucket) == [.today, .yesterday, .thisWeek, .older])

        chatCtrl.close()
    }
}
