using Flash.Core;
using Flash.Kit.Shell;
using Flash.Kit.Support;

namespace Flash.Kit.Mcp;

/// <summary>The core's MCP Hub calls; production goes through <see cref="ICoreClient"/>, tests fake it.</summary>
public interface IMcpCore
{
    /// <summary>The state JSON payload (never includes secrets).</summary>
    string State();

    /// <summary>Executes one MCP Hub command JSON and returns its JSON answer.</summary>
    string Command(string json);
}

/// <summary><see cref="IMcpCore"/> over <see cref="ICoreClient"/>.</summary>
public sealed class CoreMcp(ICoreClient core) : IMcpCore
{
    /// <inheritdoc />
    public string State() => core.McpStateJson();

    /// <inheritdoc />
    public string Command(string json) => core.McpCommandJson(json);
}

/// <summary>Desktop host bridge for MCP Hub (clipboard copy for one-shot token copy).</summary>
public interface IMcpHost
{
    /// <summary>Copies text to the clipboard; <paramref name="done"/> gets a failure line or null.</summary>
    void Copy(string text, Action<string?> done);
}

/// <summary>
/// Flash MCP Hub controller on Windows: gateway lifecycle, upstream server CRUD/probing/pins, client sync
/// preview/apply/eject, ACL editor, Live Watch tailer toggle, Doctor diagnostics, and Flash Local MCP Server tools.
/// Tokens, env values, and headers are never logged or retained in memory.
/// </summary>
public sealed class McpController
{
    private readonly IMcpCore _core;
    private readonly IMcpHost _host;
    private readonly Action<string> _status;
    private string _fingerprint = "";

    /// <summary>Creates a controller over the core and desktop host.</summary>
    public McpController(IMcpCore core, IMcpHost host, Action<string> status)
    {
        _core = core;
        _host = host;
        _status = line =>
        {
            LastLine = line;
            status(line);
        };
    }

    /// <summary>Last state read from the core.</summary>
    public McpState Current { get; private set; } = McpState.Empty;

    /// <summary>Last status line shown to the user.</summary>
    public string? LastLine { get; private set; }

    /// <summary>Whether the on-demand Live Watch 500ms tailer is currently active.</summary>
    public bool IsWatchActive { get; private set; }

    /// <summary>Raised when MCP state changed.</summary>
    public event Action? Changed;

    /// <summary>Reads the latest state from the core; returns true when config/counts changed.</summary>
    public bool Refresh()
    {
        McpState state;
        try
        {
            state = McpJson.State(_core.State());
        }
        catch (FlashException e)
        {
            AppLog.Warn($"mcp state not read kind={e.Kind}");
            return false;
        }
        Current = state;
        var next = state.ConfigFingerprint();
        var changed = next != _fingerprint;
        _fingerprint = next;
        Changed?.Invoke();
        return changed;
    }

    /// <summary>Handles <see cref="McpChangedEvent"/> from the core.</summary>
    public bool OnCoreChanged() => Refresh();

    /// <summary>Compact tray status for the Windows notification-area menu, or null when MCP Hub is disabled.</summary>
    public McpTrayStatus? TrayStatus()
    {
        if (!Current.Enabled)
        {
            return null;
        }
        var label = Current.Mode switch
        {
            McpValues.ModeEmbedded => $"MCP Gateway: Running (:{Current.Port})",
            McpValues.ModeAttached => $"MCP Gateway: Attached (:{Current.Port})",
            _ => "MCP Gateway: Stopped",
        };
        return new McpTrayStatus(label, Current.Running, Current.IsAttached);
    }

    // Gateway lifecycle.

    /// <summary>Starts or attaches the loopback MCP gateway.</summary>
    public McpGatewayResult? StartGateway(int? port = null)
    {
        if (!Current.Enabled)
        {
            _status("Flash MCP Hub is off. Turn it on in Settings › MCP Hub.");
            return null;
        }
        if (Send(McpJson.GatewayWithPort("gateway_start", port)) is not { } json)
        {
            return null;
        }
        var result = McpJson.GatewayResult(json);
        _ = Refresh();
        _status(result.Mode == McpValues.ModeAttached
            ? $"Attached to external mcpgw on :{result.Port}"
            : $"MCP Gateway started on :{result.Port}");
        return result;
    }

    /// <summary>Stops the embedded gateway (or disconnects attached state).</summary>
    public McpGatewayResult? StopGateway()
    {
        if (Send(McpJson.Op("gateway_stop")) is not { } json)
        {
            return null;
        }
        var result = McpJson.GatewayResult(json);
        _ = Refresh();
        _status("MCP Gateway stopped");
        return result;
    }

    /// <summary>Restarts the gateway cleanly.</summary>
    public McpGatewayResult? RestartGateway(int? port = null)
    {
        if (Send(McpJson.GatewayWithPort("gateway_restart", port)) is not { } json)
        {
            return null;
        }
        var result = McpJson.GatewayResult(json);
        _ = Refresh();
        _status($"MCP Gateway restarted on :{result.Port}");
        return result;
    }

    /// <summary>Toggles gateway running state.</summary>
    public McpGatewayResult? ToggleGateway() => Current.Running ? StopGateway() : StartGateway();

    /// <summary>Probes whether a gateway is reachable on the configured loopback port.</summary>
    public McpGatewayProbe? ProbeGateway() =>
        Send(McpJson.Op("gateway_probe"), quiet: true) is { } json ? McpJson.GatewayProbe(json) : null;

    /// <summary>Rotates the gateway bearer token (never reads or logs the secret).</summary>
    public bool RotateToken()
    {
        if (Send(McpJson.Op("token_rotate")) is null)
        {
            return false;
        }
        _ = Refresh();
        _status("Gateway token rotated");
        return true;
    }

    /// <summary>Fetches the gateway bearer token one-shot and hands it straight to the clipboard; never stored or logged.</summary>
    public bool CopyToken()
    {
        if (Send(McpJson.Op("token_copy")) is not { } json)
        {
            return false;
        }
        var token = McpJson.OneShotToken(json);
        if (string.IsNullOrEmpty(token))
        {
            _status("No gateway token available");
            return false;
        }
        _host.Copy(token, err => _status(err ?? "Gateway token copied"));
        return true;
    }

    // Upstream servers.

    /// <summary>Lists sanitized upstream servers.</summary>
    public IReadOnlyList<McpServerSummary> ListServers() =>
        Send(McpJson.Op("server_list"), quiet: true) is { } json ? McpJson.Servers(json) : [];

    /// <summary>Creates or updates an upstream MCP server.</summary>
    public McpServerSummary? SaveServer(McpServerSaveInput input)
    {
        ArgumentNullException.ThrowIfNull(input);
        if (!McpValues.IsValidServerName(input.Name))
        {
            _status("Server name must use letters, digits, '-' or '_' (1–64 chars).");
            return null;
        }
        if (string.Equals(input.TransportType, McpValues.TransportHttp, StringComparison.OrdinalIgnoreCase))
        {
            var url = input.Url.Trim();
            if (!url.StartsWith("http://", StringComparison.OrdinalIgnoreCase)
                && !url.StartsWith("https://", StringComparison.OrdinalIgnoreCase))
            {
                _status("HTTP server URL must start with http:// or https://");
                return null;
            }
        }
        else if (string.IsNullOrWhiteSpace(input.Command))
        {
            _status("Stdio server needs an executable command.");
            return null;
        }
        if (Send(McpJson.ServerSave(input)) is not { } json)
        {
            return null;
        }
        var saved = McpJson.SavedServer(json);
        _ = Refresh();
        _status($"Saved MCP server '{input.Name.Trim()}'");
        return saved;
    }

    /// <summary>Deletes an upstream server by name.</summary>
    public bool DeleteServer(string name)
    {
        if (Send(McpJson.WithServer("server_delete", name)) is null)
        {
            return false;
        }
        _ = Refresh();
        _status($"Removed MCP server '{name.Trim()}'");
        return true;
    }

    /// <summary>Enables or disables an upstream server.</summary>
    public bool ToggleServer(string name, bool? enabled = null)
    {
        if (Send(McpJson.ServerToggle(name, enabled)) is null)
        {
            return false;
        }
        _ = Refresh();
        return true;
    }

    /// <summary>Probes a server synchronously to list live tools and detect pin drift.</summary>
    public McpServerProbeResult? ProbeServer(string name)
    {
        if (Send(McpJson.WithServer("server_probe", name)) is not { } json)
        {
            return null;
        }
        var result = McpJson.ServerProbe(json);
        _ = Refresh();
        _status(result.Drift.Count > 0
            ? $"Probed '{result.Server}': {result.Tools.Count} tools ({result.Drift.Count} drift)"
            : $"Probed '{result.Server}': {result.Tools.Count} tools");
        return result;
    }

    /// <summary>Probes a server off the UI thread so slow upstreams never stall input.</summary>
    public async Task<McpServerProbeResult?> ProbeServerAsync(string name)
    {
        var cmd = McpJson.WithServer("server_probe", name);
        var (json, error) = await RunOffThreadAsync(cmd).ConfigureAwait(true);
        if (error is not null || json is null)
        {
            _status(error?.Message ?? "Server probe failed");
            AppLog.Warn($"mcp server probe refused kind={error?.Kind}");
            return null;
        }
        var result = McpJson.ServerProbe(json);
        _ = Refresh();
        _status(result.Drift.Count > 0
            ? $"Probed '{result.Server}': {result.Tools.Count} tools ({result.Drift.Count} drift)"
            : $"Probed '{result.Server}': {result.Tools.Count} tools");
        return result;
    }

    /// <summary>Accepts current tool pins for a server, clearing drift warnings.</summary>
    public bool AcceptPin(string name)
    {
        if (Send(McpJson.WithServer("server_accept_pin", name)) is null)
        {
            return false;
        }
        _ = Refresh();
        _status($"Accepted tool pins for '{name.Trim()}'");
        return true;
    }

    // Client sync.

    /// <summary>Lists detected MCP clients.</summary>
    public IReadOnlyList<McpClientStatus> ListClients() =>
        Send(McpJson.Op("client_list"), quiet: true) is { } json ? McpJson.Clients(json) : [];

    /// <summary>Computes dry-run sync previews for the selected clients (or all detected clients when empty/null).</summary>
    public IReadOnlyList<McpClientSyncPreview> PreviewClientSync(IReadOnlyList<string>? clients = null) =>
        Send(McpJson.ClientSync("client_sync_preview", clients)) is { } json ? McpJson.SyncPreviews(json) : [];

    /// <summary>Applies MCP client sync (with 0600 backups and foreign-entry preservation).</summary>
    public IReadOnlyList<McpClientSyncOutcome> ApplyClientSync(IReadOnlyList<string>? clients = null)
    {
        if (Send(McpJson.ClientSync("client_sync_apply", clients)) is not { } json)
        {
            return [];
        }
        var outcomes = McpJson.SyncOutcomes(json);
        _ = Refresh();
        var okCount = outcomes.Count(o => o.Ok);
        _status($"Synced {okCount} of {outcomes.Count} client{(outcomes.Count == 1 ? "" : "s")}");
        return outcomes;
    }

    /// <summary>Ejects Flash-managed server entries from selected clients without touching foreign entries.</summary>
    public IReadOnlyList<McpClientSyncOutcome> EjectClients(IReadOnlyList<string>? clients = null)
    {
        if (Send(McpJson.ClientSync("client_eject", clients)) is not { } json)
        {
            return [];
        }
        var outcomes = McpJson.SyncOutcomes(json);
        _ = Refresh();
        var okCount = outcomes.Count(o => o.Ok);
        _status($"Ejected {okCount} of {outcomes.Count} client{(outcomes.Count == 1 ? "" : "s")}");
        return outcomes;
    }

    // ACL.

    /// <summary>Reads per-client and per-server ACL rules.</summary>
    public McpAclSnapshot GetAcl() =>
        Send(McpJson.Op("acl_get"), quiet: true) is { } json ? McpJson.Acl(json) : new McpAclSnapshot();

    /// <summary>Saves per-client and/or per-server ACL rules.</summary>
    public bool SaveAcl(
        IReadOnlyDictionary<string, McpClientRule>? clients,
        IReadOnlyDictionary<string, McpToolRules>? servers)
    {
        if (Send(McpJson.AclSave(clients, servers)) is null)
        {
            return false;
        }
        _ = Refresh();
        _status("Saved MCP access control rules");
        return true;
    }

    // Live Watch.

    /// <summary>Reads bounded redacted recent traffic events.</summary>
    public IReadOnlyList<McpTrafficEvent> RecentWatch(
        int limit = 100,
        string? server = null,
        string? client = null,
        string? kind = null) =>
        Send(McpJson.WatchRecent(limit, server, client, kind), quiet: true) is { } json
            ? McpJson.TrafficEvents(json)
            : [];

    /// <summary>Starts or stops the on-demand 500ms Live Watch tailer (active only while Watch UI is visible).</summary>
    public bool SetWatchActive(bool active)
    {
        if (Send(McpJson.WatchSetActive(active), quiet: true) is not { } json)
        {
            return false;
        }
        IsWatchActive = McpJson.WatchActive(json);
        return IsWatchActive;
    }

    // Doctor & Local Server.

    /// <summary>Runs static (or live probe) diagnostics synchronously.</summary>
    public McpDoctorReport? RunDoctor(bool probe = false) =>
        Send(McpJson.DoctorRun(probe)) is { } json ? McpJson.Doctor(json) : null;

    /// <summary>Runs static or live diagnostics off the UI thread.</summary>
    public async Task<McpDoctorReport?> RunDoctorAsync(bool probe = false)
    {
        var cmd = McpJson.DoctorRun(probe);
        var (json, error) = await RunOffThreadAsync(cmd).ConfigureAwait(true);
        if (error is not null || json is null)
        {
            _status(error?.Message ?? "MCP Doctor failed");
            AppLog.Warn($"mcp doctor refused kind={error?.Kind}");
            return null;
        }
        var report = McpJson.Doctor(json);
        _status($"Doctor: {report.Summary.Ok} ok, {report.Summary.Warn} warn, {report.Summary.Error} error");
        return report;
    }

    /// <summary>Lists tools exposed by the built-in Flash Local MCP Server.</summary>
    public McpLocalToolsResult ListLocalTools() =>
        Send(McpJson.Op("local_tools_list"), quiet: true) is { } json
            ? McpJson.LocalTools(json)
            : new McpLocalToolsResult();

    private Task<(string? Json, FlashException? Error)> RunOffThreadAsync(string command) =>
        Task.Run(() =>
        {
            try
            {
                return (_core.Command(command), (FlashException?)null);
            }
            catch (FlashException e)
            {
                return ((string?)null, e);
            }
        });

    private string? Send(string command, bool quiet = false)
    {
        try
        {
            return _core.Command(command);
        }
        catch (FlashException e)
        {
            if (!quiet)
            {
                _status(e.Message);
            }
            AppLog.Warn($"mcp command refused kind={e.Kind}");
            return null;
        }
    }
}
