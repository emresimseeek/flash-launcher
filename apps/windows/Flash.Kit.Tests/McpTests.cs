using System.Globalization;
using System.Net;
using System.Net.Sockets;
using Flash.Kit.Actions;
using Flash.Kit.AI;
using Flash.Kit.App;
using Flash.Kit.Icons;
using Flash.Kit.Mcp;
using Flash.Kit.Secrets;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Shell;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

internal sealed class FakeMcpHost : IMcpHost
{
    public List<string> Copied { get; } = [];

    public void Copy(string text, Action<string?> done)
    {
        Copied.Add(text);
        done(null);
    }
}

/// <summary>
/// Milestone M5 (Flash MCP Hub &amp; Flash AI @mcp tool approval) tests on Windows:
/// hermetic real-core [mcp] settings, McpController lifecycle/CRUD/ACL/watch/doctor/local tools,
/// McpPageModel validation, all 8 mcp.* row glyphs, tray status, and AI @mcp + tool_approve flows.
/// Never touches the user's live ~/.config/mcpgw or port 8137.
/// </summary>
public sealed class McpTests
{
    private const string SecretEnvValue = "ghp_flash_mcp_test_secret_987654321";
    private const string SecretHeaderValue = "Bearer sk-mcp-header-secret-123456";

    private static (Flash.Core.Core Core, CoreClient Client, string ConfigPath) HermeticCore(Scratch scratch)
    {
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Error);
        var core = start.Core!;
        var client = new CoreClient(core);
        var mcpDir = Path.Combine(scratch.Path, "mcpgw");
        Directory.CreateDirectory(mcpDir);
        var configPath = Path.Combine(mcpDir, "config.toml");
        client.SetSetting("mcp.config_path", Toml.Quote(configPath));
        return (core, client, configPath);
    }

    private static int FreeLoopbackPort()
    {
        using var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        return ((IPEndPoint)listener.LocalEndpoint).Port;
    }

    // 1. Real-core [mcp] settings & McpPageModel validation.

    [Fact]
    public void McpPageModelValidatesSettingsAndRoundTripsWithRealCore()
    {
        using var scratch = new Scratch("mcp-settings");
        var (core, client, configPath) = HermeticCore(scratch);
        using (core)
        {
            var page = new McpPageModel(client);
            page.Reload();

            Assert.True(page.State.Enabled);
            Assert.False(page.GatewayAutostart);
            Assert.Equal("127.0.0.1", page.State.BindHost);
            Assert.Equal(8137, page.State.Port);
            Assert.True(page.State.RequireAuth);
            Assert.True(page.State.LocalServerEnabled);
            Assert.False(page.State.LocalServerWriteEnabled);
            Assert.True(page.State.AiToolsEnabled);
            Assert.Equal("redacted", page.State.CaptureMode);
            Assert.Equal(configPath, page.CustomConfigPath);

            // Loopback-only bind host validation.
            Assert.False(page.SetBindHost("0.0.0.0"));
            Assert.NotNull(page.ErrorOf("bind_host"));
            Assert.False(page.SetBindHost("192.168.1.10"));
            Assert.NotNull(page.ErrorOf("bind_host"));
            Assert.True(page.SetBindHost("localhost"));
            Assert.Null(page.ErrorOf("bind_host"));
            Assert.Equal("localhost", page.State.BindHost);
            Assert.True(page.SetBindHost("::1"));
            Assert.Equal("::1", page.State.BindHost);
            Assert.True(page.SetBindHost("127.0.0.1"));
            Assert.Equal("127.0.0.1", page.State.BindHost);

            // Port range validation (1024..65535).
            Assert.False(page.SetPort("80"));
            Assert.NotNull(page.ErrorOf("port"));
            Assert.False(page.SetPort("70000"));
            Assert.NotNull(page.ErrorOf("port"));
            Assert.False(page.SetPort("not-a-port"));
            Assert.NotNull(page.ErrorOf("port"));
            var freePort = FreeLoopbackPort();
            Assert.True(page.SetPort(freePort.ToString(CultureInfo.InvariantCulture)));
            Assert.Null(page.ErrorOf("port"));
            Assert.Equal(freePort, page.State.Port);

            // Capture mode validation (off | redacted).
            Assert.False(page.SetCaptureMode("full"));
            Assert.NotNull(page.ErrorOf("capture_mode"));
            Assert.True(page.SetCaptureMode("off"));
            Assert.Null(page.ErrorOf("capture_mode"));
            Assert.Equal("off", page.State.CaptureMode);
            Assert.True(page.SetCaptureMode("redacted"));
            Assert.Equal("redacted", page.State.CaptureMode);

            // Config path validation.
            Assert.False(page.SetConfigPath("bad\npath"));
            Assert.NotNull(page.ErrorOf("config_path"));
            Assert.False(page.SetConfigPath(new string('a', 600)));
            Assert.NotNull(page.ErrorOf("config_path"));

            // Boolean toggles round-trip through real core.
            page.SetGatewayAutostart(true);
            Assert.True(page.GatewayAutostart);
            page.SetLocalServerWriteEnabled(true);
            Assert.True(page.State.LocalServerWriteEnabled);
            page.SetAiToolsEnabled(false);
            Assert.False(page.State.AiToolsEnabled);
            page.SetRequireAuth(false);
            Assert.False(page.State.RequireAuth);
            page.SetEnabled(false);
            Assert.False(page.State.Enabled);
        }
    }

    // 2. McpController gateway, server CRUD (secret redaction), ACL, sync preview, watch, doctor, local tools.

    [Fact]
    public void GatewayStartsProbesRestartsStopsAndCopiesTokenWithoutLeakingItInState()
    {
        using var scratch = new Scratch("mcp-gateway");
        var (core, client, _) = HermeticCore(scratch);
        using (core)
        {
            var freePort = FreeLoopbackPort();
            client.SetSetting("mcp.port", freePort.ToString(CultureInfo.InvariantCulture));
            var host = new FakeMcpHost();
            var lines = new List<string>();
            var mcp = new McpController(new CoreMcp(client), host, lines.Add);
            _ = mcp.Refresh();

            Assert.Equal(McpValues.ModeStopped, mcp.Current.Mode);
            Assert.False(mcp.Current.Running);

            var started = mcp.StartGateway(freePort);
            Assert.NotNull(started);
            Assert.True(started!.Ok);
            Assert.Equal(McpValues.ModeEmbedded, started.Mode);
            Assert.Equal(freePort, started.Port);
            Assert.True(mcp.Current.Running);

            try
            {
                var probe = mcp.ProbeGateway();
                Assert.NotNull(probe);
                Assert.True(probe!.Reachable);

                Assert.True(mcp.RotateToken());
                Assert.True(mcp.Current.HasToken);
                Assert.True(mcp.CopyToken());
                var copiedToken = Assert.Single(host.Copied);
                Assert.True(copiedToken.Length >= 32);
                Assert.DoesNotContain(copiedToken, client.McpStateJson(), StringComparison.Ordinal);
                Assert.DoesNotContain(lines, l => l.Contains(copiedToken, StringComparison.Ordinal));

                var restarted = mcp.RestartGateway(freePort);
                Assert.NotNull(restarted);
                Assert.True(restarted!.Ok);
                Assert.True(mcp.Current.Running);
            }
            finally
            {
                var stopped = mcp.StopGateway();
                Assert.NotNull(stopped);
                Assert.Equal(McpValues.ModeStopped, stopped!.Mode);
                Assert.False(mcp.Current.Running);
            }
        }
    }

    [Fact]
    public void ServerCrudAclWatchDoctorAndLocalToolsWorkHermetically()
    {
        using var scratch = new Scratch("mcp-ops");
        var (core, client, _) = HermeticCore(scratch);
        using (core)
        {
            var host = new FakeMcpHost();
            var lines = new List<string>();
            var mcp = new McpController(new CoreMcp(client), host, lines.Add);
            _ = mcp.Refresh();

            // Save stdio and http servers with secrets and verify secrets never appear in state/summary/ToString.
            var stdioInput = new McpServerSaveInput
            {
                Name = "demo_stdio",
                TransportType = McpValues.TransportStdio,
                Command = "echo",
                Args = ["hello"],
                Env = new Dictionary<string, string>(StringComparer.Ordinal) { ["DEMO_TOKEN"] = SecretEnvValue },
                Tags = ["dev"],
                CallsPerMinute = 30,
            };
            Assert.DoesNotContain(SecretEnvValue, stdioInput.ToString(), StringComparison.Ordinal);
            var savedStdio = mcp.SaveServer(stdioInput);
            Assert.NotNull(savedStdio);
            Assert.Equal("demo_stdio", savedStdio!.Name);
            Assert.Contains("DEMO_TOKEN", savedStdio.EnvKeys);

            var httpInput = new McpServerSaveInput
            {
                Name = "demo_http",
                TransportType = McpValues.TransportHttp,
                Url = "https://127.0.0.1:9999/mcp",
                Headers = new Dictionary<string, string>(StringComparer.Ordinal) { ["Authorization"] = SecretHeaderValue },
            };
            Assert.DoesNotContain(SecretHeaderValue, httpInput.ToString(), StringComparison.Ordinal);
            var savedHttp = mcp.SaveServer(httpInput);
            Assert.NotNull(savedHttp);
            Assert.Contains("Authorization", savedHttp!.HeaderKeys);

            var rawState = client.McpStateJson();
            Assert.DoesNotContain(SecretEnvValue, rawState, StringComparison.Ordinal);
            Assert.DoesNotContain(SecretHeaderValue, rawState, StringComparison.Ordinal);
            Assert.Equal(2, mcp.ListServers().Count);

            // Toggle and delete.
            Assert.True(mcp.ToggleServer("demo_stdio", false));
            Assert.False(mcp.Current.Servers.Single(s => s.Name == "demo_stdio").Enabled);
            Assert.True(mcp.DeleteServer("demo_http"));
            Assert.Single(mcp.ListServers());

            // ACL save and round-trip.
            var clientsAcl = new Dictionary<string, McpClientRule>(StringComparer.Ordinal)
            {
                ["flash-ai"] = new McpClientRule
                {
                    Servers = ["flash", "demo_stdio"],
                    MaxTools = 25,
                    Tools = new McpToolRules { Allow = ["flash_*"], Deny = ["*_delete"], Drift = McpValues.DriftWarn },
                },
            };
            var serversAcl = new Dictionary<string, McpToolRules>(StringComparer.Ordinal)
            {
                ["demo_stdio"] = new McpToolRules { Allow = ["read_*"], Deny = ["write_*"], Drift = McpValues.DriftOff },
            };
            Assert.True(mcp.SaveAcl(clientsAcl, serversAcl));
            var acl = mcp.GetAcl();
            Assert.True(acl.Clients.ContainsKey("flash-ai"));
            Assert.Equal(25, acl.Clients["flash-ai"].MaxTools);
            Assert.Contains("flash_*", acl.Clients["flash-ai"].Tools.Allow);
            Assert.Contains("*_delete", acl.Clients["flash-ai"].Tools.Deny);
            Assert.Equal(McpValues.DriftOff, acl.Servers["demo_stdio"].Drift);

            // Client sync dry-run preview (read-only).
            var previews = mcp.PreviewClientSync(["cursor"]);
            Assert.NotEmpty(previews);

            // Live Watch tailer toggle & recent read.
            Assert.True(mcp.SetWatchActive(true));
            Assert.True(mcp.IsWatchActive);
            _ = mcp.RecentWatch(50);
            Assert.False(mcp.SetWatchActive(false));
            Assert.False(mcp.IsWatchActive);

            // Doctor static check.
            var doctor = mcp.RunDoctor(probe: false);
            Assert.NotNull(doctor);
            Assert.NotEmpty(doctor!.Checks);

            // Flash Local MCP Server tools (read-only vs write-enabled).
            var readOnlyTools = mcp.ListLocalTools();
            Assert.True(readOnlyTools.Enabled);
            Assert.False(readOnlyTools.WriteEnabled);
            Assert.NotEmpty(readOnlyTools.Tools);
            Assert.DoesNotContain(readOnlyTools.Tools, t => t.IsMutating);

            client.SetSetting("mcp.local_server_write_enabled", "true");
            var writeTools = mcp.ListLocalTools();
            Assert.True(writeTools.WriteEnabled);
            Assert.Contains(writeTools.Tools, t => t.IsMutating);
        }
    }

    // 3. All 8 mcp.* row glyphs & tray menu model.

    [Theory]
    [InlineData("mcp.hub", "AllApps")]
    [InlineData("mcp.toggle_gateway", "SwitchApps")]
    [InlineData("mcp.sync_clients", "Sync")]
    [InlineData("mcp.watch", "Preview")]
    [InlineData("mcp.acl", "Permissions")]
    [InlineData("mcp.doctor", "Repair")]
    [InlineData("mcp.add_server", "Add")]
    [InlineData("mcp.settings", "Setting")]
    public void EveryMcpCommandHasItsDedicatedRowGlyph(string key, string expectedSymbol)
    {
        Assert.True(RowGlyphs.ByIconKey.TryGetValue(key, out var symbol), $"missing glyph for {key}");
        Assert.Equal(expectedSymbol, symbol);
        Assert.NotEqual(RowGlyphs.CommandFallback, symbol);
        Assert.Contains(symbol, RowGlyphs.AllNames);
        Assert.Equal(symbol, RowGlyphs.For(RecordKinds.Command, key));
    }

    [Fact]
    public void TrayMenuModelShowsMcpGatewayStatusAndToggleWhenPresent()
    {
        var stopped = new McpTrayStatus("MCP Gateway: Stopped", IsRunning: false);
        var itemsStopped = TrayMenuModel.Items("Alt+Space", null, null, mcp: stopped);
        Assert.Contains(itemsStopped, i => i.Title == "MCP Gateway: Stopped" && !i.Enabled);
        Assert.Contains(itemsStopped, i => i.Command == TrayCommand.OpenMcpHub && i.Enabled);
        Assert.Contains(itemsStopped, i => i.Command == TrayCommand.McpToggleGateway && i.Title == "Start MCP Gateway" && !i.Checked);

        var running = new McpTrayStatus("MCP Gateway: Running (:8137)", IsRunning: true);
        var itemsRunning = TrayMenuModel.Items("Alt+Space", null, null, mcp: running);
        Assert.Contains(itemsRunning, i => i.Command == TrayCommand.McpToggleGateway && i.Title == "Stop MCP Gateway" && i.Checked);

        var attached = new McpTrayStatus("MCP Gateway: Attached (:8137)", IsRunning: true, IsAttached: true);
        var itemsAttached = TrayMenuModel.Items("Alt+Space", null, null, mcp: attached);
        Assert.Contains(itemsAttached, i => i.Command == TrayCommand.McpToggleGateway && i.Title == "Disconnect MCP Gateway" && i.Checked);

        var none = TrayMenuModel.Items("Alt+Space", null, null);
        Assert.DoesNotContain(none, i => i.Command is TrayCommand.OpenMcpHub or TrayCommand.McpToggleGateway);
    }

    // 4. Flash AI @mcp context resolution and mandatory tool approval gate.

    [Fact]
    public void AiResolvesMcpContextTagAndServerFilter()
    {
        using var scratch = new Scratch("mcp-ai-ctx");
        var (core, client, _) = HermeticCore(scratch);
        using (core)
        {
            var ai = new AiController(new CoreAi(client), new FakeAiHost(), _ => { });
            _ = ai.Refresh();
            var resolved = ai.ResolveContext("list open issues with @mcp:github", ["@mcp"]);
            Assert.True(resolved.WantsMcp);
            Assert.Equal("github", resolved.McpServerFilter);
            Assert.Contains("@mcp", AiValues.ContextTags);
        }
    }

    [Fact]
    public void AiToolApprovalFlowParsesPendingCallsAndSendsAllowOrDeny()
    {
        var awaitingJson = """
        {
          "stream_id": 42,
          "status": "awaiting_tool_approval",
          "mode": "quick",
          "prompt": "list my notes @mcp",
          "text": "",
          "error": "",
          "context_tags": ["@mcp"],
          "started_at": 1000,
          "pending_tool_calls": [
            {
              "call_id": "call_1",
              "server": "flash",
              "tool": "flash_notes_list",
              "arguments_preview": "{\"limit\":5}",
              "is_mutating": false,
              "acl_allowed": true
            }
          ],
          "tool_events": [
            {
              "call_id": "call_0",
              "server": "flash",
              "tool": "flash_tasks_list",
              "status": "completed",
              "summary": "3 tasks",
              "duration_ms": 6
            }
          ]
        }
        """;
        var doneJson = """
        {
          "stream_id": 42,
          "status": "done",
          "mode": "quick",
          "prompt": "list my notes @mcp",
          "text": "Here are your notes.",
          "error": "",
          "context_tags": ["@mcp"],
          "started_at": 1000,
          "pending_tool_calls": [],
          "tool_events": [
            {
              "call_id": "call_1",
              "server": "flash",
              "tool": "flash_notes_list",
              "status": "completed",
              "summary": "2 notes",
              "duration_ms": 4
            }
          ]
        }
        """;

        var currentSnap = awaitingJson;
        var scripted = new ScriptedAi
        {
            StateJson = $$"""{"enabled":true,"stream":{{awaitingJson}}}""",
            Answer = cmd =>
            {
                if (cmd.Contains("\"op\":\"tool_approve\"", StringComparison.Ordinal))
                {
                    currentSnap = doneJson;
                    return """{"ok":true,"stream_id":42,"call_id":"call_1"}""";
                }
                if (cmd.Contains("\"op\":\"stream_snapshot\"", StringComparison.Ordinal))
                {
                    return currentSnap;
                }
                return null;
            },
        };

        var ai = new AiController(scripted, new FakeAiHost(), _ => { });
        var streamChanges = 0;
        ai.StreamChanged += () => streamChanges++;
        _ = ai.Refresh();

        Assert.True(ai.Stream.IsAwaitingToolApproval);
        Assert.True(ai.Stream.IsActive);
        Assert.Equal("Waiting for MCP tool approval…", AiValues.StatusLine(ai.Stream));
        var pending = Assert.Single(ai.Stream.PendingToolCalls);
        Assert.Equal("call_1", pending.CallId);
        Assert.Equal("flash", pending.Server);
        Assert.Equal("flash_notes_list", pending.Tool);
        Assert.False(pending.IsMutating);
        Assert.True(pending.AclAllowed);
        Assert.Single(ai.Stream.ToolEvents);

        // Approve (Allow Once).
        Assert.True(ai.ApproveToolCall(42, "call_1", allow: true));
        Assert.Contains(scripted.Sent, s => s.Contains("\"op\":\"tool_approve\"", StringComparison.Ordinal)
            && s.Contains("\"stream_id\":42", StringComparison.Ordinal)
            && s.Contains("\"call_id\":\"call_1\"", StringComparison.Ordinal)
            && s.Contains("\"decision\":\"allow\"", StringComparison.Ordinal));
        Assert.Equal(AiValues.StatusDone, ai.Stream.Status);
        Assert.Empty(ai.Stream.PendingToolCalls);
        Assert.True(streamChanges >= 1);

        // Deny path.
        Assert.True(ai.ApproveToolCall(42, "call_2", allow: false));
        Assert.Contains(scripted.Sent, s => s.Contains("\"op\":\"tool_approve\"", StringComparison.Ordinal)
            && s.Contains("\"call_id\":\"call_2\"", StringComparison.Ordinal)
            && s.Contains("\"decision\":\"deny\"", StringComparison.Ordinal));
    }
}
