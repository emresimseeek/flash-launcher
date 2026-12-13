using Flash.App.Mcp;
using Flash.Kit.Actions;
using Flash.Kit.Mcp;
using Flash.Kit.Settings;
using Flash.Kit.Shell;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// Flash MCP Hub on Windows: controller over the core, change events, the 8 launcher commands,
/// tray menu status/toggle, and the floating MCP Hub window (created on first open).
/// Tokens, env values, and headers are never logged.
/// </summary>
public partial class App
{
    private McpController? _mcp;
    private McpHubWindow? _mcpHub;

    private void StartMcp()
    {
        if (_core is null)
        {
            return;
        }
        _mcp = new McpController(
            new CoreMcp(new CoreClient(_core)),
            new McpDesktop(this),
            line => ((IActionHost)this).SetActionStatus(line));
        _ = _mcp.Refresh();
    }

    private void OnMcpChangedEvent()
    {
        if (_mcp?.OnCoreChanged() == true)
        {
            _settings?.OnSettingsChanged(SettingsTarget.McpPage);
        }
    }

    private void OnMcpSettingsChanged() => _ = _mcp?.Refresh();

    private McpTrayStatus? McpTraySection() => _mcp?.TrayStatus();

    private void RunMcpTrayCommand(TrayCommand command)
    {
        switch (command)
        {
            case TrayCommand.OpenMcpHub:
                OpenMcpHub(McpHubTab.Servers);
                break;
            case TrayCommand.McpToggleGateway:
                _ = _mcp?.ToggleGateway();
                break;
            default:
                break;
        }
    }

    private void RunMcpCommand(string name)
    {
        if (_mcp is null)
        {
            ((IActionHost)this).SetActionStatus("Flash MCP Hub needs the core, which did not start");
            return;
        }
        if (!_mcp.Current.Enabled && name != "mcp_settings")
        {
            ((IActionHost)this).SetActionStatus("Flash MCP Hub is off. Turn it on in Settings › MCP Hub.");
            return;
        }
        switch (name)
        {
            case "mcp_hub":
                OpenMcpHub(McpHubTab.Servers);
                break;
            case "mcp_toggle_gateway":
                _ = _mcp.ToggleGateway();
                break;
            case "mcp_sync_clients":
                OpenMcpHub(McpHubTab.Clients);
                break;
            case "mcp_watch":
                OpenMcpHub(McpHubTab.LiveWatch);
                break;
            case "mcp_acl":
                OpenMcpHub(McpHubTab.AccessControl);
                break;
            case "mcp_doctor":
                OpenMcpHub(McpHubTab.Doctor, runDoctor: true);
                break;
            case "mcp_add_server":
                OpenMcpHub(McpHubTab.Servers, openAddServer: true);
                break;
            case "mcp_settings":
                OpenSettingsWindow(new SettingsTarget(SettingsTarget.McpPage, "", SettingsFocus.Plugin));
                break;
            default:
                break;
        }
    }

    private void OpenMcpHub(McpHubTab tab, bool openAddServer = false, bool runDoctor = false)
    {
        if (_quitting || _mcp is null)
        {
            return;
        }
        _mcpHub ??= new McpHubWindow(
            _mcp,
            Appearance(),
            () => OpenSettingsWindow(new SettingsTarget(SettingsTarget.McpPage, "", SettingsFocus.Plugin)));
        _mcpHub.ShowTab(tab, openAddServer, runDoctor);
    }

    private void ApplyMcpAppearance(string? appearance) => _mcpHub?.ApplyAppearance(appearance);

    private void DisposeMcp()
    {
        _mcpHub?.ForceClose();
        _mcpHub = null;
        _mcp = null;
    }

    private sealed class McpDesktop(App app) : IMcpHost
    {
        public void Copy(string text, Action<string?> done) => ((IActionPerformers)app).CopyText(text, done);
    }
}
