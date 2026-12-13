import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class McpTestActivator: AppActivator {
    func activate() {}
    func activateIgnoringOtherApps() {}
    func setRegularPolicy(_ regular: Bool) {}
}

/// Real core configured with a hermetic temporary `mcp.config_path` inside `Scratch` so tests
/// never touch `~/.config/mcpgw` or bind live port 8137.
@MainActor
private final class McpCoreFixture {
    let scratch: Scratch
    let configURL: URL
    let core: Core
    let mcp: McpController
    var mcpEvents = 0

    init(_ name: String) throws {
        scratch = Scratch(name)
        configURL = scratch.url.appending(path: "mcpgw/config.toml")
        let box = McpEventBox()
        core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), decimalSeparator: .dot,
            hostServices: AppHostServices(secrets: MemorySecretStore())
        ) { event in
            if case .mcpChanged = event { box.fire?() }
        }
        try core.setSetting("mcp.config_path", TomlList.encodeString(configURL.path(percentEncoded: false)))
        try core.setSetting("mcp.port", "18137")
        mcp = McpController(core: core, log: RecordingLogSink())
        box.fire = { [weak self] in
            self?.mcpEvents += 1
            self?.mcp.coreChanged()
        }
    }
}

@MainActor
private final class McpEventBox {
    var fire: (@MainActor () -> Void)?
}

private let sampleMcpStateJSON = """
    {
      "mode": "embedded",
      "enabled": true,
      "running": true,
      "bind_host": "127.0.0.1",
      "port": 18137,
      "require_auth": true,
      "has_token": true,
      "local_server_enabled": true,
      "local_server_write_enabled": false,
      "ai_tools_enabled": true,
      "capture_mode": "redacted",
      "config_path": "/tmp/flash-test/config.toml",
      "servers": [
        {
          "name": "my_github",
          "enabled": true,
          "transport_type": "stdio",
          "target": "npx",
          "args": ["-y", "@mcp/github"],
          "env_keys": ["GITHUB_TOKEN"],
          "header_keys": [],
          "tags": ["vcs"],
          "calls_per_minute": 60,
          "tools": {"allow": ["list_*"], "deny": ["delete_*"], "drift": "warn"}
        }
      ],
      "clients": [
        {
          "id": "claude-code",
          "name": "Claude Code",
          "detected": true,
          "synced": true,
          "config_path": "/tmp/claude.json",
          "managed_servers": ["flash", "my_github"],
          "max_tools": 40
        }
      ],
      "drifts": {"my_github": ["create_issue"]},
      "counts": {
        "servers": 1,
        "enabled_servers": 1,
        "tools": 14,
        "synced_clients": 1,
        "watch_events": 3,
        "drift_warnings": 1
      }
    }
    """

@MainActor
@Suite struct McpTests {
    // MARK: Symbols & Palette

    @Test func allEightMcpCommandsHaveValidSymbolsAndTealTone() {
        let expected: [(key: String, symbol: String)] = [
            ("mcp.hub", "server.rack"),
            ("mcp.toggle_gateway", "bolt.horizontal.circle"),
            ("mcp.sync_clients", "arrow.triangle.2.circlepath"),
            ("mcp.watch", "waveform.path.ecg"),
            ("mcp.acl", "lock.shield"),
            ("mcp.doctor", "stethoscope"),
            ("mcp.add_server", "plus.circle"),
            ("mcp.settings", "gearshape"),
        ]
        for entry in expected {
            #expect(CommandSymbols.ownSymbol(forIconKey: entry.key) == entry.symbol, "\(entry.key)")
            #expect(NSImage(systemSymbolName: entry.symbol, accessibilityDescription: nil) != nil, "\(entry.symbol)")
            let row = ResultRow(title: entry.key, iconKey: entry.key, kind: ResultRow.commandKind)
            #expect(FlashIconTone.forResultRow(row) == .teal, "\(entry.key) should use .teal")
        }
        #expect(CommandSymbols.symbol(forIconKey: "mcp.future_command") == "server.rack")
        #expect(FlashIconTone.forSettingsPage(.mcpHub) == .teal)
        #expect(SettingsPage.mcpHub.rawValue == "MCP Hub")
        #expect(NSImage(systemSymbolName: SettingsPage.mcpHub.symbol, accessibilityDescription: nil) != nil)
    }

    // MARK: Real Core Settings & Controller

    @Test func realCoreSettingsRoundTripAndValidation() throws {
        let f = try McpCoreFixture("mcp-settings")
        let settings = McpSettingsModel(core: f.core)
        var hubOpened = false
        settings.onOpenMcpHub = { hubOpened = true }

        #expect(settings.isEnabled)
        #expect(!settings.gatewayAutostart)
        #expect(settings.bindHost == "127.0.0.1")
        #expect(settings.portText == "18137")
        #expect(settings.requireAuth)
        #expect(settings.localServerEnabled)
        #expect(!settings.localServerWriteEnabled)
        #expect(settings.aiToolsEnabled)
        #expect(settings.captureMode == "redacted")

        settings.setGatewayAutostart(true)
        settings.setLocalServerWriteEnabled(true)
        settings.setAiToolsEnabled(false)
        settings.setCaptureMode("off")
        settings.bindHost = "localhost"
        settings.saveBindHost()
        settings.portText = "19137"
        settings.savePort()
        #expect(settings.errorText == nil)

        // Reject non-loopback host and out-of-range port
        settings.bindHost = "0.0.0.0"
        settings.saveBindHost()
        #expect(settings.errorText != nil)
        settings.portText = "80"
        settings.savePort()
        #expect(settings.errorText != nil)

        // Reload in a fresh model to confirm persistence in core
        let reloaded = McpSettingsModel(core: f.core)
        #expect(reloaded.gatewayAutostart)
        #expect(reloaded.localServerWriteEnabled)
        #expect(!reloaded.aiToolsEnabled)
        #expect(reloaded.captureMode == "off")
        #expect(reloaded.bindHost == "localhost")
        #expect(reloaded.portText == "19137")

        settings.openHub()
        #expect(hubOpened)
        settings.detach()
    }

    @Test func realCoreServerCrudAclDoctorWatchAndConcealedToken() throws {
        let f = try McpCoreFixture("mcp-core-flows")
        f.mcp.ensureLoaded()
        let initial = try #require(f.mcp.state)
        #expect(initial.mode == "stopped")
        #expect(initial.port == 18137)

        // Local tools list
        f.mcp.refreshLocalTools()
        let local = try #require(f.mcp.localTools)
        #expect(local.enabled)
        #expect(!local.writeEnabled)
        #expect(!local.tools.isEmpty)

        // Add stdio server with underscore in name (verifies no snake_case key mangling)
        var draft = McpServerDraft()
        draft.name = "my_echo"
        draft.transportType = "stdio"
        draft.command = "/bin/echo"
        draft.argsText = "hello world"
        draft.tagsText = "local, test"
        draft.callsPerMinuteText = "30"
        #expect(f.mcp.saveServer(draft))
        #expect(f.mcp.errorText == nil)

        let saved = try #require(f.mcp.state?.servers.first { $0.name == "my_echo" })
        #expect(saved.enabled)
        #expect(saved.transportType == "stdio")
        #expect(saved.target == "/bin/echo")
        #expect(saved.args == ["hello", "world"])
        #expect(saved.callsPerMinute == 30)

        // Toggle server off
        #expect(f.mcp.toggleServer(name: "my_echo", enabled: false))
        #expect(f.mcp.state?.servers.first { $0.name == "my_echo" }?.enabled == false)

        // ACL save & reload preserves underscore server key verbatim
        let clientRule = McpClientAcl(
            servers: ["flash", "my_echo"], maxTools: 25,
            tools: McpToolRules(allow: ["flash_*"], deny: ["delete_*"], drift: "off"))
        let serverRule = McpToolRules(allow: ["read_*"], deny: ["write_*"], drift: "warn")
        #expect(f.mcp.saveAcl(clients: ["flash-ai": clientRule], servers: ["my_echo": serverRule]))
        f.mcp.loadAcl()
        #expect(f.mcp.acl.clients["flash-ai"] == clientRule)
        #expect(f.mcp.acl.servers["my_echo"] == serverRule)

        // Token rotate & one-shot concealed copy: token never appears in mcpStateJSON()
        var copiedSecret: String?
        f.mcp.copySecretToPasteboard = { copiedSecret = $0 }
        #expect(f.mcp.rotateToken())
        #expect(f.mcp.copyToken())
        let token = try #require(copiedSecret)
        #expect(!token.isEmpty)
        let rawState = try f.core.mcpStateJSON()
        #expect(!rawState.contains(token), "bearer token must never appear in state JSON")

        // Doctor static check
        let report = try #require(f.mcp.runDoctor(probe: false))
        #expect(!report.checks.isEmpty)

        // Watch toggle on & off
        f.mcp.setWatchActive(true)
        #expect(f.mcp.isWatchActive)
        f.mcp.setWatchActive(false)
        #expect(!f.mcp.isWatchActive)

        // Delete server
        #expect(f.mcp.deleteServer(name: "my_echo"))
        #expect(f.mcp.state?.servers.contains { $0.name == "my_echo" } == false)
        f.mcp.detach()
    }

    // MARK: Scripted Controller & Window Lifecycle

    @Test func scriptedGatewaySyncWatchAndProbeFlows() throws {
        let core = FakeCore()
        core.state.withLock {
            $0.mcpState = sampleMcpStateJSON
            $0.mcpReplies["gateway_start"] = #"{"ok":true,"mode":"embedded","port":18137}"#
            $0.mcpReplies["gateway_stop"] = #"{"ok":true,"mode":"stopped"}"#
            $0.mcpReplies["gateway_probe"] = #"{"reachable":true,"is_external":false}"#
            $0.mcpReplies["server_probe"] = """
                {"server":"my_github","tools":[{"name":"list_issues","description":"List issues","is_mutating":false}],\
                "drift":["create_issue"]}
                """
            $0.mcpReplies["server_accept_pin"] = #"{"ok":true}"#
            $0.mcpReplies["client_sync_preview"] = """
                {"previews":[{"id":"claude-code","name":"Claude Code","config_path":"/tmp/claude.json",\
                "detected":true,"add":["flash"],"update":["my_github"],"remove":[],\
                "foreign_preserved":["custom"],"warnings":[]}]}
                """
            $0.mcpReplies["client_sync_apply"] = """
                {"outcomes":[{"id":"claude-code","ok":true,"backup_path":"/tmp/bak","added":1,"updated":1,"removed":0}]}
                """
            $0.mcpReplies["client_eject"] = """
                {"outcomes":[{"id":"claude-code","ok":true,"backup_path":"/tmp/bak2","added":0,"updated":0,"removed":2}]}
                """
            $0.mcpReplies["watch_recent"] = """
                {"events":[{"ts":"2026-12-13T04:00:00Z","session":"s1","client":"flash-ai","endpoint":"/s/flash",\
                "server":"flash","tool":"flash_notes_list","kind":"call","duration_ms":4,"ok":true,\
                "args":"{}","response":"[REDACTED]"}]}
                """
        }

        let mcp = McpController(core: core, log: RecordingLogSink())
        mcp.ensureLoaded()
        let state = try #require(mcp.state)
        #expect(state.isGatewayActive)
        #expect(state.drifts["my_github"] == ["create_issue"])
        #expect(mcp.menuSummary == "MCP Gateway \u{00B7} Embedded (:18137)")

        #expect(mcp.startGateway(port: 18137))
        #expect(mcp.probeGateway()?.reachable == true)
        let probed = try #require(mcp.probeServer(name: "my_github"))
        #expect(probed.tools.map(\.name) == ["list_issues"])
        #expect(probed.drift == ["create_issue"])
        #expect(mcp.acceptPin(name: "my_github"))

        mcp.previewSync(clients: ["claude-code"])
        #expect(mcp.syncPreviews.first?.foreignPreserved == ["custom"])
        let applied = mcp.applySync(clients: ["claude-code"])
        #expect(applied.first?.added == 1)
        let ejected = mcp.ejectClients(clients: ["claude-code"])
        #expect(ejected.first?.removed == 2)

        mcp.refreshWatch(server: "flash", client: "flash-ai", kind: "call")
        #expect(mcp.watchEvents.count == 1)
        #expect(mcp.watchEvents.first?.tool == "flash_notes_list")
        #expect(mcp.stopGateway())
    }

    @Test func hubWindowEnablesWatchOnOpenAndStopsItOnClose() {
        let core = FakeCore()
        core.state.withLock {
            $0.mcpState = sampleMcpStateJSON
            $0.mcpReplies["watch_set_active"] = #"{"active":true}"#
            $0.mcpReplies["watch_recent"] = #"{"events":[]}"#
            $0.mcpReplies["local_tools_list"] = #"{"enabled":true,"write_enabled":false,"tools":[]}"#
        }
        let mcp = McpController(core: core, log: RecordingLogSink())
        let controller = McpHubWindowController(
            mcp: mcp, activator: McpTestActivator(), scheduler: ManualScheduler(), probe: nil,
            registry: HostedWindows())
        controller.orderFront = { _ in }

        let model = controller.show(tab: .watch)
        #expect(controller.isOpen)
        #expect(model.selectedTab == .watch)
        #expect(mcp.isWatchActive)
        #expect(core.mcpCommands(op: "watch_set_active").last?.contains("true") == true)

        core.state.withLock { $0.mcpReplies["watch_set_active"] = #"{"active":false}"# }
        controller.close()
        #expect(!controller.isOpen)
        #expect(controller.model == nil)
        #expect(!mcp.isWatchActive)
        #expect(core.mcpCommands(op: "watch_set_active").last?.contains("false") == true)
    }

    // MARK: Flash AI @mcp & Tool Approval

    @Test func aiContextTagSupportsMcpAndServerScopedFilter() {
        #expect(AiContextTag.allCases.contains(.mcp))
        #expect(AiContextTag.mcp.rawValue == "@mcp")
        #expect(NSImage(systemSymbolName: AiContextTag.mcp.symbol, accessibilityDescription: nil) != nil)
        #expect(AiContextTag.mentioned(in: "List my notes @mcp") == [.mcp])
        #expect(AiContextTag.mentioned(in: "Check issues @mcp:github") == [.mcp])
        #expect(AiContextChips.toggled(.mcp, in: "Summarize") == "Summarize @mcp ")
        #expect(AiContextChips.toggled(.mcp, in: "Summarize @mcp") == "Summarize")
    }

    @Test func aiToolApprovalStateTransitionsForQuickAiAndChat() throws {
        let awaitingQuickJSON = """
            {"stream_id":11,"status":"awaiting_tool_approval","mode":"quick","chat_id":"","provider":"ollama",\
            "model":"llama3.2","prompt":"list notes @mcp","text":"","error":"","context_tags":["@mcp"],\
            "started_at":1,"pending_tool_calls":[{"call_id":"c1","server":"flash","tool":"flash_notes_list",\
            "arguments_preview":"{\\"limit\\":5}","is_mutating":false,"acl_allowed":true}],"tool_events":[]}
            """
        let completedQuickJSON = """
            {"stream_id":11,"status":"done","mode":"quick","chat_id":"","provider":"ollama",\
            "model":"llama3.2","prompt":"list notes @mcp","text":"Found 2 notes.","error":"",\
            "context_tags":["@mcp"],"started_at":1,"pending_tool_calls":[],\
            "tool_events":[{"call_id":"c1","server":"flash","tool":"flash_notes_list","status":"completed",\
            "summary":"2 notes","duration_ms":4}]}
            """
        let core = FakeCore()
        core.state.withLock {
            $0.settings["ai.enabled"] = "true"
            $0.aiReplies["ask"] = awaitingQuickJSON
            $0.aiReplies["tool_approve"] = #"{"ok":true,"stream_id":11,"call_id":"c1"}"#
            $0.aiReplies["stream_snapshot"] = completedQuickJSON
        }
        let ai = AiController(core: core, log: RecordingLogSink())
        let quick = QuickAiModel(ai: ai, capture: nil)
        quick.prompt = "list notes @mcp"
        quick.submit()

        #expect(quick.isAwaitingToolApproval)
        #expect(quick.isActiveStream)
        #expect(!quick.isStreaming)
        #expect(quick.reply?.pendingToolCalls.count == 1)
        #expect(quick.reply?.pendingToolCalls.first?.tool == "flash_notes_list")

        // Approve once -> sends tool_approve with decision="allow" and transitions to done with event pill
        #expect(quick.approveToolCall(callId: "c1", allow: true))
        let approveCmd = try #require(core.aiCommands(op: "tool_approve").last)
        #expect(approveCmd.contains("\"decision\":\"allow\""))
        #expect(approveCmd.contains("\"call_id\":\"c1\""))
        #expect(quick.reply?.isDone == true)
        #expect(quick.reply?.pendingToolCalls.isEmpty == true)
        #expect(quick.reply?.toolEvents.first?.status == "completed")

        // AI Chat awaiting_tool_approval + Deny flow
        let awaitingChatJSON = """
            {"stream_id":12,"status":"awaiting_tool_approval","mode":"chat","chat_id":"chat-1","provider":"ollama",\
            "model":"llama3.2","prompt":"create note @mcp","text":"","error":"","context_tags":["@mcp"],\
            "started_at":2,"pending_tool_calls":[{"call_id":"c2","server":"flash","tool":"flash_notes_create",\
            "arguments_preview":"{\\"title\\":\\"Todo\\"}","is_mutating":true,"acl_allowed":true}],"tool_events":[]}
            """
        let deniedChatJSON = """
            {"stream_id":12,"status":"done","mode":"chat","chat_id":"chat-1","provider":"ollama",\
            "model":"llama3.2","prompt":"create note @mcp","text":"Okay, cancelled.","error":"",\
            "context_tags":["@mcp"],"started_at":2,"pending_tool_calls":[],\
            "tool_events":[{"call_id":"c2","server":"flash","tool":"flash_notes_create","status":"denied",\
            "summary":"Denied by user","duration_ms":0}]}
            """
        core.state.withLock {
            $0.aiReplies["chat_list"] = """
                {"chats":[{"id":"chat-1","title":"MCP","provider":"ollama","model":"llama3.2",\
                "pinned":false,"archived":false,"created_at":1,"updated_at":1}]}
                """
            $0.aiReplies["chat_get"] = """
                {"chat":{"id":"chat-1","title":"MCP","provider":"ollama","model":"llama3.2",\
                "pinned":false,"archived":false,"created_at":1,"updated_at":1},"messages":[]}
                """
            $0.aiReplies["chat_send"] = awaitingChatJSON
            $0.aiReplies["stream_snapshot"] = deniedChatJSON
        }
        let chat = AiChatModel(ai: ai, capture: nil)
        chat.select("chat-1")
        chat.composer = "create note @mcp"
        chat.send()
        #expect(chat.liveReply?.isAwaitingToolApproval == true)
        #expect(chat.liveReply?.pendingToolCalls.first?.isMutating == true)

        #expect(chat.approveToolCall(callId: "c2", allow: false))
        let denyCmd = try #require(core.aiCommands(op: "tool_approve").last)
        #expect(denyCmd.contains("\"decision\":\"deny\""))
        #expect(ai.stream.toolEvents.first?.status == "denied")
        #expect(chat.liveReply == nil, "done stream is no longer active")
    }
}
