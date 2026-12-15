import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
struct AiSettingsRedesignTests {

    // MARK: PR #69 JSON DTO Decoding

    @Test func decodesCustomOpenAiProviderTestResultRoutingCommandAndToolEvents() throws {
        #expect(AiProviderID.normalized("custom_openai") == AiProviderID.customOpenAI)
        #expect(AiProviderID.normalized("custom-openai") == AiProviderID.customOpenAI)
        #expect(AiProviderID.normalized("custom") == AiProviderID.customOpenAI)
        #expect(AiProviderID.cloud.contains(AiProviderID.customOpenAI))
        #expect(!AiProviderID.requiresApiKey(AiProviderID.customOpenAI))

        let testJSON = """
            {"ok":true,"latency_ms":142,"model_count":24,"error_kind":"ok","message":"Connected (24 models)"}
            """
        let probe = try #require(AiJSON.decode(ProviderTestResult.self, testJSON))
        #expect(probe.ok)
        #expect(probe.latencyMs == 142)
        #expect(probe.modelCount == 24)
        #expect(probe.errorKind == "ok")

        let routingJSON = """
            {
                "quick_provider":"gemini",
                "quick_model":"gemini-2.5-flash",
                "quick_prefix_enabled":true,
                "quick_inline_mode":false,
                "custom_openai_name":"Groq",
                "custom_openai_url":"https://api.groq.com/openai/v1",
                "chat_pinned":true,
                "chat_send_on_enter":false,
                "auto_mcp_tools":true,
                "mcp_allow_readonly_session":true
            }
            """
        let routing = try #require(AiJSON.decode(AiRoutingSettings.self, routingJSON))
        #expect(routing.quickProvider == "gemini")
        #expect(routing.quickModel == "gemini-2.5-flash")
        #expect(routing.quickPrefixEnabled)
        #expect(!routing.quickInlineMode)
        #expect(routing.customOpenaiName == "Groq")
        #expect(routing.customOpenaiUrl == "https://api.groq.com/openai/v1")
        #expect(routing.chatPinned)
        #expect(!routing.chatSendOnEnter)
        #expect(routing.autoMcpTools)
        #expect(routing.mcpAllowReadonlySession)

        let cmdJSON = """
            {
                "id":"cmd-1",
                "title":"Polish",
                "prompt":"Polish {selection}",
                "icon":"ai.commands",
                "provider":"anthropic",
                "model":"claude-sonnet-4-5",
                "temperature":"0.3",
                "slug":"polish",
                "output_mode":"replace",
                "is_builtin":false,
                "updated_at":100
            }
            """
        let cmd = try #require(AiJSON.decode(AiCommand.self, cmdJSON))
        #expect(cmd.slug == "polish")
        #expect(cmd.outputMode == "replace")
        #expect(cmd.resolvedOutputMode == .replace)
        #expect(cmd.provider == "anthropic")

        let msgWithToolEventsJson = """
            {
                "id":"m-1",
                "chat_id":"c-1",
                "role":"assistant",
                "content":"Done",
                "model":"gpt-4.1",
                "context_tags":["@window"],
                "tool_events_json":"[{\\"call_id\\":\\"tc1\\",\\"server\\":\\"flash\\",\\"tool\\":\\"notes_search\\",\\"status\\":\\"completed\\",\\"summary\\":\\"2 notes\\",\\"duration_ms\\":18}]",
                "attachments":[{"kind":"file","label":"main.rs","mime":"text/plain","size_bytes":512}],
                "created_at":200
            }
            """
        let msg = try #require(AiJSON.decode(AiMessage.self, msgWithToolEventsJson))
        #expect(msg.toolEvents.count == 1)
        #expect(msg.toolEvents[0].server == "flash")
        #expect(msg.toolEvents[0].tool == "notes_search")
        #expect(msg.toolEvents[0].durationMs == 18)
        #expect(msg.attachments.count == 1)
        #expect(msg.attachments[0].label == "main.rs")
        #expect(msg.attachments[0].sizeBytes == 512)
    }

    // MARK: Usable Models Filtering

    @Test func usableModelsListsOnlyReadyInstalledOrKeyedProviders() throws {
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
                "providers":[
                    {"id":"ollama","name":"Ollama","is_local":true,"is_cli":false,"cli_installed":false,"base_url":"http://127.0.0.1:11434","has_key":true,"reachable":true,"model_count":1,"supports_tools":true,"supports_vision":true},
                    {"id":"lmstudio","name":"LM Studio","is_local":true,"is_cli":false,"cli_installed":false,"base_url":"http://127.0.0.1:1234","has_key":true,"reachable":false,"model_count":0,"supports_tools":true,"supports_vision":true},
                    {"id":"claude_cli","name":"Claude CLI","is_local":false,"is_cli":true,"cli_installed":true,"base_url":"","has_key":true,"reachable":true,"model_count":1,"supports_tools":false,"supports_vision":false},
                    {"id":"codex_cli","name":"Codex CLI","is_local":false,"is_cli":true,"cli_installed":false,"base_url":"","has_key":true,"reachable":false,"model_count":0,"supports_tools":false,"supports_vision":false},
                    {"id":"openai","name":"OpenAI","is_local":false,"is_cli":false,"cli_installed":false,"base_url":"https://api.openai.com","has_key":true,"reachable":true,"model_count":1,"supports_tools":true,"supports_vision":true},
                    {"id":"anthropic","name":"Anthropic","is_local":false,"is_cli":false,"cli_installed":false,"base_url":"https://api.anthropic.com","has_key":false,"reachable":false,"model_count":0,"supports_tools":true,"supports_vision":true},
                    {"id":"custom_openai","name":"Custom OpenAI","is_local":false,"is_cli":false,"cli_installed":false,"base_url":"","has_key":false,"reachable":false,"model_count":0,"supports_tools":true,"supports_vision":true}
                ],
                "models":[
                    {"id":"qwen2.5:7b","name":"Qwen 2.5 7B","provider":"ollama","supports_vision":false,"supports_tools":true,"local_discovered":true},
                    {"id":"llama3.2","name":"Llama 3.2 Starter","provider":"ollama","supports_vision":false,"supports_tools":true,"local_discovered":false},
                    {"id":"lm-dead","name":"Offline LM","provider":"lmstudio","supports_vision":false,"supports_tools":true,"local_discovered":false},
                    {"id":"sonnet","name":"Claude CLI Default","provider":"claude_cli","supports_vision":false,"supports_tools":false,"local_discovered":false},
                    {"id":"codex-default","name":"Uninstalled Codex","provider":"codex_cli","supports_vision":false,"supports_tools":false,"local_discovered":false},
                    {"id":"gpt-4.1","name":"GPT-4.1","provider":"openai","supports_vision":true,"supports_tools":true,"local_discovered":false},
                    {"id":"claude-sonnet-4-5","name":"Claude Sonnet","provider":"anthropic","supports_vision":true,"supports_tools":true,"local_discovered":false},
                    {"id":"custom-dead","name":"Unconfigured Custom","provider":"custom_openai","supports_vision":false,"supports_tools":true,"local_discovered":false}
                ],
                "stream":{"stream_id":0,"status":"idle","mode":"quick","chat_id":"","provider":"","model":"","prompt":"","text":"","error":"","context_tags":[],"started_at":0},
                "counts":{"chats":0,"custom_commands":0,"memories":0,"quick_history":0}
            }
            """
        let fake = FakeCore()
        fake.state.withLock { $0.aiState = stateJSON }
        let controller = AiController(core: fake, log: RecordingLogSink())
        controller.refresh()

        let usableIDs = Set(controller.usableModels.map(\.id))
        #expect(usableIDs == Set(["qwen2.5:7b", "sonnet", "gpt-4.1"]))
        #expect(!usableIDs.contains("llama3.2"), "starter catalog omitted when local discovered models exist")
        #expect(!usableIDs.contains("lm-dead"), "offline local server excluded")
        #expect(!usableIDs.contains("codex-default"), "uninstalled CLI excluded")
        #expect(!usableIDs.contains("claude-sonnet-4-5"), "cloud provider without API key excluded")
        #expect(!usableIDs.contains("custom-dead"), "unconfigured custom OpenAI excluded")
    }

    // MARK: AiSettingsModel testProvider, fetchModels, ai_routing & AiCommandDraft

    @Test func settingsModelTestProviderAndFetchModelsUpdateState() throws {
        let fake = FakeCore()
        fake.state.withLock {
            $0.aiReplies["test_provider"] = """
                {
                    "provider":"openai",
                    "result":{"ok":true,"latency_ms":98,"model_count":12,"error_kind":"ok","message":"Connected (12 models)"},
                    "providers":[
                        {"id":"openai","name":"OpenAI","is_local":false,"is_cli":false,"cli_installed":false,"base_url":"https://api.openai.com","has_key":true,"reachable":true,"latency_ms":98,"model_count":12,"supports_tools":true,"supports_vision":true,"last_error_kind":"ok","last_message":"Connected (12 models)"}
                    ]
                }
                """
            $0.aiReplies["fetch_models"] = """
                {
                    "fetched":[{"provider":"openai","count":2}],
                    "errors":[],
                    "providers":[
                        {"id":"openai","name":"OpenAI","is_local":false,"is_cli":false,"cli_installed":false,"base_url":"https://api.openai.com","has_key":true,"reachable":true,"latency_ms":110,"model_count":2,"supports_tools":true,"supports_vision":true,"last_error_kind":"ok","last_message":"Connected (2 models)"}
                    ],
                    "models":[
                        {"id":"gpt-4.1","name":"GPT-4.1","provider":"openai","supports_vision":true,"supports_tools":true,"local_discovered":true},
                        {"id":"gpt-4.1-mini","name":"GPT-4.1 Mini","provider":"openai","supports_vision":true,"supports_tools":true,"local_discovered":true}
                    ]
                }
                """
        }

        let settings = AiSettingsModel(core: fake)
        let probe = try #require(settings.testProviderSync(AiProviderID.openAI))
        #expect(probe.ok)
        #expect(probe.latencyMs == 98)
        #expect(settings.testResults[AiProviderID.openAI]?.modelCount == 12)
        #expect(settings.noticeText?.contains("98 ms") == true)

        let fetched = try #require(settings.fetchModelsSync(AiProviderID.openAI))
        #expect(fetched.fetched.first?.count == 2)
        #expect(settings.models.map(\.id) == ["gpt-4.1", "gpt-4.1-mini"])
        #expect(settings.readyModels.map(\.id) == ["gpt-4.1", "gpt-4.1-mini"])
        #expect(settings.noticeText?.contains("Fetched 2 models") == true)
    }

    @Test func realCoreAiRoutingAndCommandDraftPreserveProviderSlugAndOutputMode() throws {
        let scratch = Scratch("ai-settings-redesign")
        let secrets = MemorySecretStore()
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), decimalSeparator: .dot,
            hostServices: AppHostServices(secrets: secrets)
        ) { _ in }
        let settings = AiSettingsModel(core: core)

        // `[ai_routing]` writes round-trip cleanly
        settings.setQuickRoute(provider: AiProviderID.gemini, model: "gemini-2.5-flash")
        settings.setQuickPrefixEnabled(false)
        settings.setQuickInlineMode(false)
        settings.setChatPinned(true)
        settings.setChatSendOnEnter(false)
        settings.setAutoMcpTools(false)
        settings.setMcpAllowReadonlySession(true)
        settings.customOpenAIName = "Groq"
        settings.customOpenAIURL = "http://not-https.example.com"
        #expect(!settings.saveCustomOpenAI(), "non-HTTPS custom OpenAI URL rejected")
        #expect(settings.errorText != nil)
        settings.customOpenAIURL = "https://api.groq.com/openai/v1"
        #expect(settings.saveCustomOpenAI())
        #expect(settings.errorText == nil)

        let reloaded = AiSettingsModel(core: core)
        #expect(reloaded.quickProvider == AiProviderID.gemini)
        #expect(reloaded.quickModel == "gemini-2.5-flash")
        #expect(!reloaded.quickPrefixEnabled)
        #expect(!reloaded.quickInlineMode)
        #expect(reloaded.chatPinned)
        #expect(!reloaded.chatSendOnEnter)
        #expect(!reloaded.autoMcpTools)
        #expect(reloaded.mcpAllowReadonlySession)
        #expect(reloaded.customOpenAIName == "Groq")
        #expect(reloaded.customOpenAIURL == "https://api.groq.com/openai/v1")

        // `AiCommandDraft` persists provider, model, slug, outputMode & temperature
        settings.startNewPreset()
        settings.draft.title = "Tighten Tone"
        settings.draft.slug = "/tighten"
        settings.draft.prompt = "Rewrite concisely for {active_app}:\n\n{selection}"
        settings.draft.provider = AiProviderID.anthropic
        settings.draft.model = "claude-haiku-4-5"
        settings.draft.temperature = "0.3"
        settings.draft.resolvedOutputMode = .replace
        #expect(settings.saveDraft())
        #expect(!settings.isPresetSheetPresented)

        let saved = try #require(settings.customCommands.first(where: { $0.title == "Tighten Tone" }))
        #expect(saved.provider == AiProviderID.anthropic)
        #expect(saved.model == "claude-haiku-4-5")
        #expect(saved.slug == "tighten")
        #expect(saved.outputMode == "replace")
        #expect(saved.resolvedOutputMode == .replace)

        // Editing preserves provider & outputMode
        settings.edit(saved)
        #expect(settings.draft.provider == AiProviderID.anthropic)
        #expect(settings.draft.resolvedOutputMode == .replace)
        #expect(settings.draft.slug == "tighten")

        // Duplicating a built-in command creates a custom draft copy
        let builtin = try #require(settings.builtinCommands.first)
        settings.duplicateAsCustom(builtin)
        #expect(settings.draft.id.isEmpty)
        #expect(settings.draft.title.hasSuffix("Copy"))
        #expect(settings.isPresetSheetPresented)
    }

    @Test func realCoreNewControllerOpsCleanReplacementReadAttachmentAndExportChat() throws {
        let scratch = Scratch("ai-controller-ops")
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), decimalSeparator: .dot,
            hostServices: AppHostServices(secrets: MemorySecretStore())
        ) { _ in }
        let ai = AiController(core: core, log: RecordingLogSink())

        #expect(ai.cleanReplacement("```markdown\nHello world.\n```") == "Hello world.")

        let sampleFile = scratch.url.appending(path: "sample.txt")
        try "hello attachment".write(to: sampleFile, atomically: true, encoding: .utf8)
        let read = try #require(ai.readAttachmentFile(path: sampleFile.path()))
        #expect(read.kind == "file")
        #expect(read.label == "sample.txt")
        #expect(read.content == "hello attachment")
        #expect(!read.truncated)

        let chat = try #require(ai.createChat(title: "Export Me"))
        #expect(ai.allowReadOnlyTools(chatID: chat.id, allow: true))
        let detail = try #require(ai.chat(id: chat.id))
        #expect(detail.chat.readonlyToolsAllowed)
        let markdown = try #require(ai.exportChat(chatID: chat.id))
        #expect(markdown.contains("# Export Me"))

        // Generated tokens exposed in AiMetrics are positive
        #expect(AiMetrics.inlineMaxHeight > 0)
        #expect(AiMetrics.attachmentThumbSize > 0)
        #expect(AiMetrics.providerCardRadius > 0)
        #expect(AiMetrics.providerIconSize > 0)
        #expect(AiMetrics.selectionPaletteWidth > 0)
        #expect(AiMetrics.selectionPaletteMaxHeight > 0)
        #expect(AiMetrics.toolPillRadius > 0)
        #expect(AiMetrics.tableCellPadH > 0)
        #expect(AiMetrics.tableCellPadV > 0)
    }
}
