using System.Globalization;
using Flash.Kit.Mcp;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Settings → MCP Hub page: master toggle, gateway status/autostart/bind host/port, Bearer auth and
/// token copy/rotate, built-in Flash Local MCP Server read/write toggles, Flash AI `@mcp` tool bridge
/// toggle, Live Watch capture mode, and custom `mcpgw` config path.
/// </summary>
internal sealed partial class McpPage : UserControl
{
    private readonly McpPageModel _model;
    private readonly Action? _openHub;
    private readonly StackPanel _body = new();
    private string? _hostDraft;
    private string? _portDraft;
    private string? _configPathDraft;

    public McpPage(SettingsPageHost host, McpPageModel model, Action? openHub = null)
    {
        _ = host;
        _model = model;
        _openHub = openHub;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        var s = _model.State;
        _body.Children.Clear();

        _body.Children.Add(Card(
            Row("Enable MCP Hub", Switch(s.Enabled, "Enable MCP Hub", _model.SetEnabled, "flash.settings.mcp.enabled"),
                _model.ErrorOf("enabled") is { } e ? Error(e) : Note("Local-first MCP gateway, client sync, access control, live watch, and Flash AI @mcp tool bridge.")),
            Row("Gateway Status", GatewayControls(s),
                _model.ErrorOf("gateway") is { } gwErr ? Error(gwErr) : Note($"{McpValues.ModeLabel(s)} · {s.Counts.EnabledServers}/{s.Counts.Servers} servers · {s.Counts.SyncedClients} synced clients"))));

        _body.Children.Add(Heading("Gateway"));
        _body.Children.Add(GatewaySettingsCard(s));

        _body.Children.Add(Heading("Security & Token"));
        _body.Children.Add(SecurityCard(s));

        _body.Children.Add(Heading("Local Server & Flash AI"));
        _body.Children.Add(Card(
            Row("Flash Local MCP Server", Switch(s.LocalServerEnabled, "Flash Local MCP Server", _model.SetLocalServerEnabled, "flash.settings.mcp.local"),
                _model.ErrorOf("local_server") is { } lsErr ? Error(lsErr) : Note("Exposes Flash Notes, Tasks, Calendar, non-concealed Clipboard, Snippets, Files, and Window Layouts over MCP.")),
            Row("Allow Mutating Write Tools", Switch(s.LocalServerWriteEnabled, "Allow Mutating Write Tools", _model.SetLocalServerWriteEnabled, "flash.settings.mcp.local-write"),
                _model.ErrorOf("local_write") is { } lwErr ? Error(lwErr) : Note("Off by default. Lets MCP clients create or edit Notes and Tasks.")),
            Row("Flash AI @mcp Tool Bridge", Switch(s.AiToolsEnabled, "Flash AI @mcp Tool Bridge", _model.SetAiToolsEnabled, "flash.settings.mcp.ai-tools"),
                _model.ErrorOf("ai_tools") is { } aiErr ? Error(aiErr) : Note("Lets Flash AI @mcp prompts call ACL-filtered MCP tools with mandatory per-call Allow / Deny approval."))));

        _body.Children.Add(Heading("Traffic & Config"));
        _body.Children.Add(TrafficConfigCard(s));
    }

    private UIElement GatewayControls(McpState s)
    {
        var buttons = new List<UIElement>
        {
            Button(
                s.Running ? (s.IsAttached ? "Disconnect Gateway" : "Stop Gateway") : "Start Gateway",
                () => _ = _model.ToggleGateway(),
                primary: !s.Running,
                automationId: "flash.settings.mcp.toggle-gateway"),
        };
        if (s.Running)
        {
            buttons.Add(Button("Restart Gateway", () => _ = _model.RestartGateway(), automationId: "flash.settings.mcp.restart-gateway"));
        }
        if (_openHub is not null)
        {
            buttons.Add(Button("Open MCP Hub", _openHub, automationId: "flash.settings.mcp.open-hub"));
        }
        return Buttons(buttons.ToArray());
    }

    private UIElement GatewaySettingsCard(McpState s)
    {
        var hostField = Field(_hostDraft ?? s.BindHost, McpValues.DefaultBindHost, "flash.settings.mcp.bind-host");
        hostField.TextChanged += (_, _) => _hostDraft = hostField.Text;
        var portField = Field(_portDraft ?? s.Port.ToString(CultureInfo.InvariantCulture), "8137", "flash.settings.mcp.port");
        portField.TextChanged += (_, _) => _portDraft = portField.Text;

        return Card(
            Row("Autostart Gateway", Switch(_model.GatewayAutostart, "Autostart Gateway", _model.SetGatewayAutostart, "flash.settings.mcp.autostart"),
                _model.ErrorOf("autostart") is { } aErr ? Error(aErr) : Note("Off by default so Flash listens on zero sockets until you start or opt in.")),
            Row("Bind Host", Buttons(hostField, Button("Save Host", () =>
            {
                if (_model.SetBindHost(_hostDraft ?? hostField.Text))
                {
                    _hostDraft = null;
                }
            }, automationId: "flash.settings.mcp.bind-host-save")),
                _model.ErrorOf("bind_host") is { } hErr ? Error(hErr) : Note("Loopback only: 127.0.0.1, localhost, or ::1.")),
            Row("Port", Buttons(portField, Button("Save Port", () =>
            {
                if (_model.SetPort(_portDraft ?? portField.Text))
                {
                    _portDraft = null;
                }
            }, automationId: "flash.settings.mcp.port-save")),
                _model.ErrorOf("port") is { } pErr ? Error(pErr) : Note("TCP port 1024–65535 (canonical mcpgw default: 8137).")));
    }

    private UIElement SecurityCard(McpState s) => Card(
        Row("Require Bearer Token", Switch(s.RequireAuth, "Require Bearer Token", _model.SetRequireAuth, "flash.settings.mcp.require-auth"),
            _model.ErrorOf("require_auth") is { } rErr ? Error(rErr) : Note("Protects loopback requests with a 0600 gateway.token and Origin DNS-rebinding guard.")),
        Row("Gateway Token", Buttons(
            Button("Copy Token", () => _ = _model.CopyToken(), automationId: "flash.settings.mcp.copy-token"),
            Button("Rotate Token", () => _ = _model.RotateToken(), automationId: "flash.settings.mcp.rotate-token")),
            _model.ErrorOf("token") is { } tErr ? Error(tErr) : Note(s.HasToken ? "Token stored locally with 0600 permissions (never shown or logged)." : "Token will be generated on first start.")));

    private UIElement TrafficConfigCard(McpState s)
    {
        var pathField = Field(_configPathDraft ?? _model.CustomConfigPath, "Empty uses ~/.config/mcpgw/config.toml", "flash.settings.mcp.config-path");
        pathField.TextChanged += (_, _) => _configPathDraft = pathField.Text;
        return Card(
            Row("Live Watch Capture", Choices("mcpCaptureMode", McpValues.CaptureModes, s.CaptureMode, v => _ = _model.SetCaptureMode(v), "flash.settings.mcp.capture-mode"),
                _model.ErrorOf("capture_mode") is { } cErr ? Error(cErr) : Note("Redacts secrets before truncating to 2048B in daily traffic JSONL.")),
            StackedRow("Config Path",
                _model.ErrorOf("config_path") is { } cpErr ? Error(cpErr) : Note($"Active config: {s.ConfigPath}"),
                FieldWithActions(pathField, Button("Save Path", () =>
                {
                    if (_model.SetConfigPath(_configPathDraft ?? pathField.Text))
                    {
                        _configPathDraft = null;
                    }
                }, automationId: "flash.settings.mcp.config-path-save"))));
    }
}
