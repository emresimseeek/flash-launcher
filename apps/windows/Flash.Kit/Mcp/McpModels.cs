using System.Globalization;
using System.Text.Json.Serialization;

namespace Flash.Kit.Mcp;

/// <summary>Tabs of the Flash MCP Hub floating window.</summary>
public enum McpHubTab
{
    /// <summary>Upstream MCP servers, probing, and pin drift.</summary>
    Servers,
    /// <summary>Detected IDE/CLI MCP clients with sync preview, apply, and eject.</summary>
    Clients,
    /// <summary>Per-client and per-server tool allow/deny and drift ACL editor.</summary>
    AccessControl,
    /// <summary>Live Watch redacted traffic stream.</summary>
    LiveWatch,
    /// <summary>Static and live MCP diagnostics.</summary>
    Doctor,
    /// <summary>Built-in Flash Local MCP Server tools.</summary>
    LocalTools,
}

/// <summary>Server-level or client-level MCP tool allow/deny and drift rules.</summary>
public sealed record McpToolRules
{
    /// <summary>Glob-lite allow patterns; empty allows all non-denied tools.</summary>
    [JsonPropertyName("allow")]
    public IReadOnlyList<string> Allow { get; set; } = [];

    /// <summary>Glob-lite deny patterns (always wins over allow).</summary>
    [JsonPropertyName("deny")]
    public IReadOnlyList<string> Deny { get; set; } = [];

    /// <summary>Tool definition pin drift behavior: "warn" or "off".</summary>
    [JsonPropertyName("drift")]
    public string Drift { get; set; } = McpValues.DriftWarn;
}

/// <summary>Sanitized upstream MCP server summary (never includes env values, headers, or OAuth secrets).</summary>
public sealed record McpServerSummary
{
    /// <summary>Canonical server identifier.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>Whether routing and sync include this server.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; } = true;

    /// <summary>"stdio" or "http".</summary>
    [JsonPropertyName("transport_type")]
    public string TransportType { get; set; } = McpValues.TransportStdio;

    /// <summary>Executable name/path (stdio) or endpoint URL (http).</summary>
    [JsonPropertyName("target")]
    public string Target { get; set; } = "";

    /// <summary>Stdio argv list (empty for http).</summary>
    [JsonPropertyName("args")]
    public IReadOnlyList<string> Args { get; set; } = [];

    /// <summary>Environment variable names only (values omitted).</summary>
    [JsonPropertyName("env_keys")]
    public IReadOnlyList<string> EnvKeys { get; set; } = [];

    /// <summary>HTTP header names only (values omitted).</summary>
    [JsonPropertyName("header_keys")]
    public IReadOnlyList<string> HeaderKeys { get; set; } = [];

    /// <summary>Optional tags.</summary>
    [JsonPropertyName("tags")]
    public IReadOnlyList<string> Tags { get; set; } = [];

    /// <summary>Optional per-server rate limit in calls per minute.</summary>
    [JsonPropertyName("calls_per_minute")]
    public uint? CallsPerMinute { get; set; }

    /// <summary>Server-level tool rules.</summary>
    [JsonPropertyName("tools")]
    public McpToolRules Tools { get; set; } = new();
}

/// <summary>Input for saving an upstream MCP server; secret maps are redacted from <see cref="ToString"/>.</summary>
public sealed record McpServerSaveInput
{
    /// <summary>Server identifier (`[A-Za-z0-9_-]`, 1..64 chars).</summary>
    public string Name { get; set; } = "";

    /// <summary>Whether the server is enabled (null keeps existing or defaults true).</summary>
    public bool? Enabled { get; set; }

    /// <summary>"stdio" or "http".</summary>
    public string TransportType { get; set; } = McpValues.TransportStdio;

    /// <summary>Stdio executable command.</summary>
    public string Command { get; set; } = "";

    /// <summary>Stdio arguments.</summary>
    public IReadOnlyList<string> Args { get; set; } = [];

    /// <summary>Optional stdio environment variables (sent once to core, never logged).</summary>
    public IReadOnlyDictionary<string, string>? Env { get; set; }

    /// <summary>HTTP/HTTPS endpoint URL.</summary>
    public string Url { get; set; } = "";

    /// <summary>Optional static HTTP headers (sent once to core, never logged).</summary>
    public IReadOnlyDictionary<string, string>? Headers { get; set; }

    /// <summary>Optional argv-only header generator command.</summary>
    public IReadOnlyList<string>? HeadersCommand { get; set; }

    /// <summary>Optional descriptive tags.</summary>
    public IReadOnlyList<string>? Tags { get; set; }

    /// <summary>Optional per-server calls/minute limit.</summary>
    public uint? CallsPerMinute { get; set; }

    /// <summary>Optional tool rules.</summary>
    public McpToolRules? Tools { get; set; }

    /// <inheritdoc />
    public override string ToString() =>
        $"McpServerSaveInput {{ Name = {Name}, TransportType = {TransportType}, Enabled = {Enabled}, EnvKeys = {Env?.Count ?? 0}, HeaderKeys = {Headers?.Count ?? 0} }}";
}

/// <summary>One detected IDE or CLI MCP client.</summary>
public sealed record McpClientStatus
{
    /// <summary>Canonical client id ("claude-code", "cursor", "vscode", "codex", "windsurf", etc.).</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Display name.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>Whether the client's config file or directory exists on this machine.</summary>
    [JsonPropertyName("detected")]
    public bool Detected { get; set; }

    /// <summary>Whether at least one server is currently synced for this client.</summary>
    [JsonPropertyName("synced")]
    public bool Synced { get; set; }

    /// <summary>Resolved config file path.</summary>
    [JsonPropertyName("config_path")]
    public string ConfigPath { get; set; } = "";

    /// <summary>Server names currently managed in this client.</summary>
    [JsonPropertyName("managed_servers")]
    public IReadOnlyList<string> ManagedServers { get; set; } = [];

    /// <summary>Configured or default tool cap.</summary>
    [JsonPropertyName("max_tools")]
    public int? MaxTools { get; set; }
}

/// <summary>Summary counters in <see cref="McpState"/>.</summary>
public sealed record McpCounts
{
    /// <summary>Total configured upstream servers.</summary>
    [JsonPropertyName("servers")]
    public int Servers { get; set; }

    /// <summary>Enabled upstream servers.</summary>
    [JsonPropertyName("enabled_servers")]
    public int EnabledServers { get; set; }

    /// <summary>Cached/known MCP tools.</summary>
    [JsonPropertyName("tools")]
    public int Tools { get; set; }

    /// <summary>Synced MCP clients.</summary>
    [JsonPropertyName("synced_clients")]
    public int SyncedClients { get; set; }

    /// <summary>Today's traffic watch events.</summary>
    [JsonPropertyName("watch_events")]
    public int WatchEvents { get; set; }

    /// <summary>Servers with unaccepted tool pin drift.</summary>
    [JsonPropertyName("drift_warnings")]
    public int DriftWarnings { get; set; }
}

/// <summary>Live Flash MCP Hub state returned by <c>mcp_state_json</c> (never contains secrets).</summary>
public sealed record McpState
{
    /// <summary>Empty state before the core answers.</summary>
    public static McpState Empty { get; } = new();

    /// <summary>"stopped", "embedded", or "attached".</summary>
    [JsonPropertyName("mode")]
    public string Mode { get; set; } = McpValues.ModeStopped;

    /// <summary>Whether Flash MCP Hub is enabled.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; } = true;

    /// <summary>Whether the gateway is running (embedded or attached).</summary>
    [JsonPropertyName("running")]
    public bool Running { get; set; }

    /// <summary>Loopback bind host.</summary>
    [JsonPropertyName("bind_host")]
    public string BindHost { get; set; } = McpValues.DefaultBindHost;

    /// <summary>Loopback TCP port.</summary>
    [JsonPropertyName("port")]
    public int Port { get; set; } = McpValues.DefaultPort;

    /// <summary>Whether Bearer token authentication is required.</summary>
    [JsonPropertyName("require_auth")]
    public bool RequireAuth { get; set; } = true;

    /// <summary>Whether a gateway token exists (never the token itself).</summary>
    [JsonPropertyName("has_token")]
    public bool HasToken { get; set; }

    /// <summary>Whether the built-in Flash Local MCP Server is enabled.</summary>
    [JsonPropertyName("local_server_enabled")]
    public bool LocalServerEnabled { get; set; } = true;

    /// <summary>Whether mutating write tools are enabled on the built-in local server.</summary>
    [JsonPropertyName("local_server_write_enabled")]
    public bool LocalServerWriteEnabled { get; set; }

    /// <summary>Whether Flash AI @mcp tool calling is enabled.</summary>
    [JsonPropertyName("ai_tools_enabled")]
    public bool AiToolsEnabled { get; set; } = true;

    /// <summary>"redacted" or "off".</summary>
    [JsonPropertyName("capture_mode")]
    public string CaptureMode { get; set; } = McpValues.CaptureRedacted;

    /// <summary>Canonical or overridden config.toml path.</summary>
    [JsonPropertyName("config_path")]
    public string ConfigPath { get; set; } = "";

    /// <summary>Configured upstream servers.</summary>
    [JsonPropertyName("servers")]
    public IReadOnlyList<McpServerSummary> Servers { get; set; } = [];

    /// <summary>Detected and known MCP clients.</summary>
    [JsonPropertyName("clients")]
    public IReadOnlyList<McpClientStatus> Clients { get; set; } = [];

    /// <summary>Map of server name to drifted tool names.</summary>
    [JsonPropertyName("drifts")]
    public IReadOnlyDictionary<string, IReadOnlyList<string>> Drifts { get; set; } = new Dictionary<string, IReadOnlyList<string>>(StringComparer.Ordinal);

    /// <summary>Aggregate counts.</summary>
    [JsonPropertyName("counts")]
    public McpCounts Counts { get; set; } = new();

    /// <summary>True when running in embedded mode.</summary>
    [JsonIgnore]
    public bool IsEmbedded => string.Equals(Mode, McpValues.ModeEmbedded, StringComparison.Ordinal);

    /// <summary>True when attached to an external mcpgw daemon.</summary>
    [JsonIgnore]
    public bool IsAttached => string.Equals(Mode, McpValues.ModeAttached, StringComparison.Ordinal);

    /// <summary>Formatted loopback gateway URL.</summary>
    [JsonIgnore]
    public string EndpointUrl => BindHost.Contains(':', StringComparison.Ordinal)
        ? $"http://[{BindHost}]:{Port}"
        : $"http://{BindHost}:{Port}";

    /// <summary>Fingerprint of config-level state to suppress redundant settings redraws.</summary>
    public string ConfigFingerprint() => string.Join('\u001f',
        Mode, Enabled, Running, BindHost, Port, RequireAuth, HasToken,
        LocalServerEnabled, LocalServerWriteEnabled, AiToolsEnabled, CaptureMode, ConfigPath,
        Counts.Servers, Counts.EnabledServers, Counts.SyncedClients, Counts.DriftWarnings);
}

/// <summary>Result of <c>gateway_start</c>, <c>gateway_stop</c>, or <c>gateway_restart</c>.</summary>
public sealed record McpGatewayResult
{
    /// <summary>True when the operation succeeded.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>"stopped", "embedded", or "attached".</summary>
    [JsonPropertyName("mode")]
    public string Mode { get; set; } = McpValues.ModeStopped;

    /// <summary>Active port if running.</summary>
    [JsonPropertyName("port")]
    public int Port { get; set; }
}

/// <summary>Result of <c>gateway_probe</c>.</summary>
public sealed record McpGatewayProbe
{
    /// <summary>True when a gateway answered on the loopback port.</summary>
    [JsonPropertyName("reachable")]
    public bool Reachable { get; set; }

    /// <summary>True when an external mcpgw process owns the listener.</summary>
    [JsonPropertyName("is_external")]
    public bool IsExternal { get; set; }
}

/// <summary>One MCP tool descriptor returned by <c>server_probe</c> or <c>local_tools_list</c>.</summary>
public sealed record McpToolDescriptor
{
    /// <summary>Tool name.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>Tool description.</summary>
    [JsonPropertyName("description")]
    public string Description { get; set; } = "";

    /// <summary>True when the tool mutates state.</summary>
    [JsonPropertyName("is_mutating")]
    public bool IsMutating { get; set; }
}

/// <summary>Result of <c>server_probe</c>.</summary>
public sealed record McpServerProbeResult
{
    /// <summary>Probed server name.</summary>
    [JsonPropertyName("server")]
    public string Server { get; set; } = "";

    /// <summary>Discovered tools.</summary>
    [JsonPropertyName("tools")]
    public IReadOnlyList<McpToolDescriptor> Tools { get; set; } = [];

    /// <summary>Drifted tool names compared to the accepted pin.</summary>
    [JsonPropertyName("drift")]
    public IReadOnlyList<string> Drift { get; set; } = [];
}

/// <summary>Dry-run diff preview for syncing one client.</summary>
public sealed record McpClientSyncPreview
{
    /// <summary>Client id.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Display name.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>Target config file path.</summary>
    [JsonPropertyName("config_path")]
    public string ConfigPath { get; set; } = "";

    /// <summary>True when client was detected on disk.</summary>
    [JsonPropertyName("detected")]
    public bool Detected { get; set; }

    /// <summary>Servers that will be added.</summary>
    [JsonPropertyName("add")]
    public IReadOnlyList<string> Add { get; set; } = [];

    /// <summary>Managed servers that will be updated.</summary>
    [JsonPropertyName("update")]
    public IReadOnlyList<string> Update { get; set; } = [];

    /// <summary>Managed servers that will be removed.</summary>
    [JsonPropertyName("remove")]
    public IReadOnlyList<string> Remove { get; set; } = [];

    /// <summary>Foreign entries preserved untouched.</summary>
    [JsonPropertyName("foreign_preserved")]
    public IReadOnlyList<string> ForeignPreserved { get; set; } = [];

    /// <summary>Advisory warnings.</summary>
    [JsonPropertyName("warnings")]
    public IReadOnlyList<string> Warnings { get; set; } = [];
}

/// <summary>Result of applying client sync or eject to one client.</summary>
public sealed record McpClientSyncOutcome
{
    /// <summary>Client id.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>True when succeeded.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Backup path created prior to writing, if any.</summary>
    [JsonPropertyName("backup_path")]
    public string? BackupPath { get; set; }

    /// <summary>Added entry count.</summary>
    [JsonPropertyName("added")]
    public int Added { get; set; }

    /// <summary>Updated entry count.</summary>
    [JsonPropertyName("updated")]
    public int Updated { get; set; }

    /// <summary>Removed entry count.</summary>
    [JsonPropertyName("removed")]
    public int Removed { get; set; }

    /// <summary>Error message when <see cref="Ok"/> is false.</summary>
    [JsonPropertyName("error")]
    public string? Error { get; set; }
}

/// <summary>Per-client ACL and server routing rule.</summary>
public sealed record McpClientRule
{
    /// <summary>Allowed server names (empty means all enabled servers).</summary>
    [JsonPropertyName("servers")]
    public IReadOnlyList<string> Servers { get; set; } = [];

    /// <summary>Optional tool cap for this client.</summary>
    [JsonPropertyName("max_tools")]
    public int? MaxTools { get; set; }

    /// <summary>Client-level tool allow/deny/drift rules.</summary>
    [JsonPropertyName("tools")]
    public McpToolRules Tools { get; set; } = new();
}

/// <summary>ACL snapshot returned by <c>acl_get</c>.</summary>
public sealed record McpAclSnapshot
{
    /// <summary>Per-client rules.</summary>
    [JsonPropertyName("clients")]
    public Dictionary<string, McpClientRule> Clients { get; set; } = new(StringComparer.Ordinal);

    /// <summary>Per-server tool rules.</summary>
    [JsonPropertyName("servers")]
    public Dictionary<string, McpToolRules> Servers { get; set; } = new(StringComparer.Ordinal);
}

/// <summary>One redacted traffic event from Live Watch (<c>watch_recent</c>).</summary>
public sealed record McpTrafficEvent
{
    /// <summary>ISO-8601 UTC timestamp.</summary>
    [JsonPropertyName("ts")]
    public string Timestamp { get; set; } = "";

    /// <summary>Session identifier.</summary>
    [JsonPropertyName("session")]
    public string Session { get; set; } = "";

    /// <summary>Downstream client tag.</summary>
    [JsonPropertyName("client")]
    public string? Client { get; set; }

    /// <summary>Gateway endpoint path.</summary>
    [JsonPropertyName("endpoint")]
    public string? Endpoint { get; set; }

    /// <summary>Target server name.</summary>
    [JsonPropertyName("server")]
    public string Server { get; set; } = "";

    /// <summary>Tool name when applicable.</summary>
    [JsonPropertyName("tool")]
    public string? Tool { get; set; }

    /// <summary>Event kind ("call", "list", "denied", "drift", "throttled", etc.).</summary>
    [JsonPropertyName("kind")]
    public string Kind { get; set; } = "";

    /// <summary>Round-trip duration in milliseconds.</summary>
    [JsonPropertyName("duration_ms")]
    public ulong DurationMs { get; set; }

    /// <summary>True when succeeded.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Concise error message when failed.</summary>
    [JsonPropertyName("error")]
    public string? Error { get; set; }

    /// <summary>Redacted, bounded arguments preview.</summary>
    [JsonPropertyName("args")]
    public string? Args { get; set; }

    /// <summary>Redacted, bounded response preview.</summary>
    [JsonPropertyName("response")]
    public string? Response { get; set; }
}

/// <summary>One diagnostic check from <c>doctor_run</c>.</summary>
public sealed record McpDoctorCheck
{
    /// <summary>Stable check identifier.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Grouping category ("config", "security", "server", "client", "gateway").</summary>
    [JsonPropertyName("category")]
    public string Category { get; set; } = "";

    /// <summary>"ok", "warn", or "error".</summary>
    [JsonPropertyName("severity")]
    public string Severity { get; set; } = McpValues.SeverityOk;

    /// <summary>Short finding title.</summary>
    [JsonPropertyName("title")]
    public string Title { get; set; } = "";

    /// <summary>Detailed finding text.</summary>
    [JsonPropertyName("detail")]
    public string Detail { get; set; } = "";

    /// <summary>Optional fix guidance.</summary>
    [JsonPropertyName("fix_hint")]
    public string? FixHint { get; set; }
}

/// <summary>Aggregated counts for a doctor report.</summary>
public sealed record McpDoctorSummary
{
    /// <summary>Number of passing checks.</summary>
    [JsonPropertyName("ok")]
    public int Ok { get; set; }

    /// <summary>Number of warnings.</summary>
    [JsonPropertyName("warn")]
    public int Warn { get; set; }

    /// <summary>Number of errors.</summary>
    [JsonPropertyName("error")]
    public int Error { get; set; }
}

/// <summary>Structured report from <c>doctor_run</c>.</summary>
public sealed record McpDoctorReport
{
    /// <summary>Diagnostic checks.</summary>
    [JsonPropertyName("checks")]
    public IReadOnlyList<McpDoctorCheck> Checks { get; set; } = [];

    /// <summary>Aggregated counts.</summary>
    [JsonPropertyName("summary")]
    public McpDoctorSummary Summary { get; set; } = new();
}

/// <summary>Result of <c>local_tools_list</c>.</summary>
public sealed record McpLocalToolsResult
{
    /// <summary>Whether the Flash Local MCP Server is enabled.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; }

    /// <summary>Whether mutating write tools are enabled.</summary>
    [JsonPropertyName("write_enabled")]
    public bool WriteEnabled { get; set; }

    /// <summary>Exposed local tools.</summary>
    [JsonPropertyName("tools")]
    public IReadOnlyList<McpToolDescriptor> Tools { get; set; } = [];
}

/// <summary>Constants, labels, and local validation rules for Flash MCP Hub (mirrors core rules 1:1).</summary>
public static class McpValues
{
    /// <summary>Default loopback bind host.</summary>
    public const string DefaultBindHost = "127.0.0.1";

    /// <summary>Canonical mcpgw default loopback port.</summary>
    public const int DefaultPort = 8137;

    /// <summary>Minimum allowed non-privileged port.</summary>
    public const int MinPort = 1024;

    /// <summary>Maximum allowed TCP port.</summary>
    public const int MaxPort = 65535;

    /// <summary>Maximum UTF-8 byte length for custom config_path.</summary>
    public const int MaxConfigPathBytes = 512;

    /// <summary>Gateway stopped mode.</summary>
    public const string ModeStopped = "stopped";

    /// <summary>Gateway embedded mode (hosted inside Flash).</summary>
    public const string ModeEmbedded = "embedded";

    /// <summary>Gateway attached mode (external mcpgw daemon).</summary>
    public const string ModeAttached = "attached";

    /// <summary>Stdio server transport.</summary>
    public const string TransportStdio = "stdio";

    /// <summary>HTTP server transport.</summary>
    public const string TransportHttp = "http";

    /// <summary>Traffic capture off.</summary>
    public const string CaptureOff = "off";

    /// <summary>Traffic capture redacted.</summary>
    public const string CaptureRedacted = "redacted";

    /// <summary>Drift policy warn.</summary>
    public const string DriftWarn = "warn";

    /// <summary>Drift policy off.</summary>
    public const string DriftOff = "off";

    /// <summary>Doctor severity ok.</summary>
    public const string SeverityOk = "ok";

    /// <summary>Doctor severity warn.</summary>
    public const string SeverityWarn = "warn";

    /// <summary>Doctor severity error.</summary>
    public const string SeverityError = "error";

    /// <summary>Allowed capture modes in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> CaptureModes { get; } =
    [
        (CaptureRedacted, "Redacted (Recommended)"),
        (CaptureOff, "Off"),
    ];

    /// <summary>Allowed drift policies in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> DriftPolicies { get; } =
    [
        (DriftWarn, "Warn on drift"),
        (DriftOff, "Ignore drift"),
    ];

    /// <summary>True when <paramref name="host"/> is an allowed loopback bind address.</summary>
    public static bool IsLoopbackHost(string? host)
    {
        var trimmed = host?.Trim() ?? "";
        return string.Equals(trimmed, "127.0.0.1", StringComparison.Ordinal)
            || string.Equals(trimmed, "localhost", StringComparison.OrdinalIgnoreCase)
            || string.Equals(trimmed, "::1", StringComparison.Ordinal);
    }

    /// <summary>Parses a TCP port string within <see cref="MinPort"/>..<see cref="MaxPort"/>, or returns null.</summary>
    public static int? ParsePort(string? typed)
    {
        if (!int.TryParse(typed?.Trim(), NumberStyles.None, CultureInfo.InvariantCulture, out var port))
        {
            return null;
        }
        return IsValidPort(port) ? port : null;
    }

    /// <summary>True when <paramref name="port"/> is within 1024..65535.</summary>
    public static bool IsValidPort(int port) => port is >= MinPort and <= MaxPort;

    /// <summary>True when <paramref name="mode"/> is "off" or "redacted".</summary>
    public static bool IsValidCaptureMode(string? mode) =>
        string.Equals(mode?.Trim(), CaptureOff, StringComparison.Ordinal)
        || string.Equals(mode?.Trim(), CaptureRedacted, StringComparison.Ordinal);

    /// <summary>True when <paramref name="path"/> is a single-line path of at most 512 UTF-8 bytes.</summary>
    public static bool IsValidConfigPath(string? path)
    {
        var value = path ?? "";
        return System.Text.Encoding.UTF8.GetByteCount(value) <= MaxConfigPathBytes
            && !value.Any(char.IsControl);
    }

    /// <summary>True when <paramref name="name"/> is a canonical MCP server name (`[A-Za-z0-9_-]`, 1..64 chars).</summary>
    public static bool IsValidServerName(string? name)
    {
        var value = name?.Trim() ?? "";
        return value.Length is >= 1 and <= 64
            && value.All(c => char.IsAsciiLetterOrDigit(c) || c is '-' or '_');
    }

    /// <summary>Splits comma- or line-separated tokens into trimmed, non-empty distinct values.</summary>
    public static IReadOnlyList<string> SplitList(string? raw) =>
        (raw ?? "")
            .Split([',', '\r', '\n'], StringSplitOptions.RemoveEmptyEntries)
            .Select(s => s.Trim())
            .Where(s => s.Length > 0)
            .Distinct(StringComparer.Ordinal)
            .ToList();

    /// <summary>Splits whitespace-separated stdio arguments (supports simple quoted segments).</summary>
    public static IReadOnlyList<string> SplitArgs(string? raw)
    {
        var input = raw?.Trim() ?? "";
        if (input.Length == 0)
        {
            return [];
        }
        var args = new List<string>();
        var current = new System.Text.StringBuilder();
        var quote = '\0';
        foreach (var ch in input)
        {
            if (quote != '\0')
            {
                if (ch == quote)
                {
                    quote = '\0';
                }
                else
                {
                    _ = current.Append(ch);
                }
            }
            else if (ch is '"' or '\'')
            {
                quote = ch;
            }
            else if (char.IsWhiteSpace(ch))
            {
                if (current.Length > 0)
                {
                    args.Add(current.ToString());
                    _ = current.Clear();
                }
            }
            else
            {
                _ = current.Append(ch);
            }
        }
        if (current.Length > 0)
        {
            args.Add(current.ToString());
        }
        return args;
    }

    /// <summary>Parses KEY=VALUE lines into a map (used for stdio env or HTTP headers).</summary>
    public static Dictionary<string, string> ParseKeyValues(string? raw, char separator = '=')
    {
        var map = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var line in (raw ?? "").Split(['\r', '\n'], StringSplitOptions.RemoveEmptyEntries))
        {
            var idx = line.IndexOf(separator, StringComparison.Ordinal);
            if (idx <= 0)
            {
                continue;
            }
            var key = line[..idx].Trim();
            var val = line[(idx + 1)..].Trim();
            if (key.Length > 0)
            {
                map[key] = val;
            }
        }
        return map;
    }

    /// <summary>Human-readable gateway mode label.</summary>
    public static string ModeLabel(McpState state) => state.Mode switch
    {
        ModeEmbedded => $"Running on {state.EndpointUrl}",
        ModeAttached => $"Attached to mcpgw on {state.EndpointUrl}",
        _ => "Stopped",
    };
}

/// <summary>Source-generated serializer for MCP Hub JSON payloads (zero reflection under NativeAOT).</summary>
[JsonSerializable(typeof(McpState))]
[JsonSerializable(typeof(McpGatewayResult))]
[JsonSerializable(typeof(McpGatewayProbe))]
[JsonSerializable(typeof(McpServerProbeResult))]
[JsonSerializable(typeof(McpAclSnapshot))]
[JsonSerializable(typeof(McpDoctorReport))]
[JsonSerializable(typeof(McpLocalToolsResult))]
[JsonSerializable(typeof(McpEnvelope))]
internal sealed partial class McpJsonContext : JsonSerializerContext;

/// <summary>Wrapper envelope for list/action responses from <c>mcp_command_json</c>.</summary>
internal sealed record McpEnvelope
{
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    [JsonPropertyName("active")]
    public bool Active { get; set; }

    [JsonPropertyName("has_token")]
    public bool HasToken { get; set; }

    [JsonPropertyName("token")]
    public string? Token { get; set; }

    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; }

    [JsonPropertyName("server")]
    public McpServerSummary? Server { get; set; }

    [JsonPropertyName("servers")]
    public IReadOnlyList<McpServerSummary>? Servers { get; set; }

    [JsonPropertyName("clients")]
    public IReadOnlyList<McpClientStatus>? Clients { get; set; }

    [JsonPropertyName("previews")]
    public IReadOnlyList<McpClientSyncPreview>? Previews { get; set; }

    [JsonPropertyName("outcomes")]
    public IReadOnlyList<McpClientSyncOutcome>? Outcomes { get; set; }

    [JsonPropertyName("events")]
    public IReadOnlyList<McpTrafficEvent>? Events { get; set; }
}
