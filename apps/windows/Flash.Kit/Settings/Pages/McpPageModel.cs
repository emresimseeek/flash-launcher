using Flash.Kit.Mcp;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Settings model for Flash MCP Hub (`[mcp]` section): master enable, gateway autostart, loopback bind host,
/// port, Bearer auth requirement, token rotation/copy, Flash Local MCP Server read/write toggles, Flash AI
/// `@mcp` tool bridge toggle, traffic capture mode, and custom `config_path`.
/// </summary>
public sealed class McpPageModel : PageModel
{
    /// <summary>Core settings sections that trigger a reload of this page.</summary>
    public static IReadOnlyList<string> Sections { get; } = ["mcp"];

    private readonly McpController _mcp;
    private readonly Action<string> _copy;
    private string _fingerprint = "";

    /// <summary>Creates an MCP settings page model over the core and optional app services.</summary>
    public McpPageModel(ICoreClient core, SettingsServices? services = null) : base(core)
    {
        _copy = services?.CopyText ?? (_ => { });
        _mcp = services?.Mcp ?? new McpController(new CoreMcp(core), new CopyOnlyHost(_copy), line => LastLine = line);
    }

    /// <summary>Latest MCP Hub state.</summary>
    public McpState State { get; private set; } = McpState.Empty;

    /// <summary>Whether `[mcp].gateway_autostart` is enabled.</summary>
    public bool GatewayAutostart { get; private set; }

    /// <summary>Raw `[mcp].config_path` setting (empty means canonical `~/.config/mcpgw/config.toml`).</summary>
    public string CustomConfigPath { get; private set; } = "";

    /// <summary>Last status line from a gateway/token action.</summary>
    public string? LastLine { get; private set; }

    /// <inheritdoc />
    public override void Reload()
    {
        _ = _mcp.Refresh();
        State = _mcp.Current;
        _fingerprint = State.ConfigFingerprint();
        GatewayAutostart = string.Equals(Read("mcp.gateway_autostart")?.Trim(), "true", StringComparison.OrdinalIgnoreCase);
        CustomConfigPath = Read("mcp.config_path") is { } raw ? Toml.String(raw) ?? "" : "";
        RaiseChanged();
    }

    /// <summary>Handles <c>McpChangedEvent</c> without unnecessary redraws while typing.</summary>
    public bool OnMcpChanged()
    {
        _ = _mcp.Refresh();
        if (_mcp.Current.ConfigFingerprint() == _fingerprint)
        {
            return false;
        }
        Reload();
        return true;
    }

    /// <summary>Enables or disables Flash MCP Hub.</summary>
    public void SetEnabled(bool on) => WriteBool("enabled", "mcp.enabled", on);

    /// <summary>Enables or disables automatic gateway startup on Flash launch.</summary>
    public void SetGatewayAutostart(bool on) => WriteBool("autostart", "mcp.gateway_autostart", on);

    /// <summary>Enables or disables Bearer token authentication on gateway requests.</summary>
    public void SetRequireAuth(bool on) => WriteBool("require_auth", "mcp.require_auth", on);

    /// <summary>Enables or disables the built-in Flash Local MCP Server.</summary>
    public void SetLocalServerEnabled(bool on) => WriteBool("local_server", "mcp.local_server_enabled", on);

    /// <summary>Enables or disables mutating write tools on the built-in Flash Local MCP Server.</summary>
    public void SetLocalServerWriteEnabled(bool on) => WriteBool("local_write", "mcp.local_server_write_enabled", on);

    /// <summary>Enables or disables Flash AI `@mcp` tool calling.</summary>
    public void SetAiToolsEnabled(bool on) => WriteBool("ai_tools", "mcp.ai_tools_enabled", on);

    /// <summary>Sets loopback bind host (`127.0.0.1`, `localhost`, or `::1` only).</summary>
    public bool SetBindHost(string host)
    {
        var trimmed = host.Trim();
        if (!McpValues.IsLoopbackHost(trimmed))
        {
            SetError("bind_host", "Use a loopback address: 127.0.0.1, localhost, or ::1.");
            RaiseChanged();
            return false;
        }
        return Write("bind_host", () => Core.SetSetting("mcp.bind_host", Toml.Quote(trimmed)));
    }

    /// <summary>Sets loopback gateway TCP port (`1024..65535`).</summary>
    public bool SetPort(string typed)
    {
        if (McpValues.ParsePort(typed) is not { } port)
        {
            SetError("port", "Port must be an integer between 1024 and 65535.");
            RaiseChanged();
            return false;
        }
        return Write("port", () => Core.SetSetting("mcp.port", port.ToString(System.Globalization.CultureInfo.InvariantCulture)));
    }

    /// <summary>Sets traffic capture mode (`off` or `redacted`).</summary>
    public bool SetCaptureMode(string mode)
    {
        var trimmed = mode.Trim();
        if (!McpValues.IsValidCaptureMode(trimmed))
        {
            SetError("capture_mode", "Capture mode must be \"off\" or \"redacted\".");
            RaiseChanged();
            return false;
        }
        return Write("capture_mode", () => Core.SetSetting("mcp.capture_mode", Toml.Quote(trimmed)));
    }

    /// <summary>Sets optional custom `mcpgw` config.toml path (empty restores canonical path).</summary>
    public bool SetConfigPath(string path)
    {
        var trimmed = path.Trim();
        if (!McpValues.IsValidConfigPath(trimmed))
        {
            SetError("config_path", "Config path must be a single-line path of at most 512 bytes.");
            RaiseChanged();
            return false;
        }
        return Write("config_path", () => Core.SetSetting("mcp.config_path", Toml.Quote(trimmed)));
    }

    /// <summary>Starts or stops the MCP Gateway directly from Settings.</summary>
    public bool ToggleGateway()
    {
        var ok = _mcp.ToggleGateway() is not null;
        LastLine = _mcp.LastLine;
        SetError("gateway", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Restarts the MCP Gateway directly from Settings.</summary>
    public bool RestartGateway()
    {
        var ok = _mcp.RestartGateway() is not null;
        LastLine = _mcp.LastLine;
        SetError("gateway", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Rotates the gateway bearer token.</summary>
    public bool RotateToken()
    {
        var ok = _mcp.RotateToken();
        LastLine = _mcp.LastLine;
        SetError("token", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Copies the gateway bearer token one-shot to the clipboard (never stored or logged).</summary>
    public bool CopyToken()
    {
        var ok = _mcp.CopyToken();
        LastLine = _mcp.LastLine;
        SetError("token", ok ? null : LastLine);
        RaiseChanged();
        return ok;
    }

    private void WriteBool(string control, string key, bool on) =>
        Write(control, () => Core.SetSetting(key, on ? "true" : "false"));

    private sealed class CopyOnlyHost(Action<string> copy) : IMcpHost
    {
        public void Copy(string text, Action<string?> done)
        {
            copy(text);
            done(null);
        }
    }
}
