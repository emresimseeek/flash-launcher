using System.Buffers;
using System.Text;
using System.Text.Json;

namespace Flash.Kit.Mcp;

/// <summary>Reads core MCP Hub JSON payloads and writes MCP Hub JSON commands without reflection (NativeAOT).</summary>
public static class McpJson
{
    /// <summary>Parses <c>mcp_state_json</c>.</summary>
    public static McpState State(string json) =>
        JsonSerializer.Deserialize(json, McpJsonContext.Default.McpState) ?? McpState.Empty;

    /// <summary>Parses <c>gateway_start</c>, <c>gateway_stop</c>, or <c>gateway_restart</c>.</summary>
    public static McpGatewayResult GatewayResult(string json) =>
        JsonSerializer.Deserialize(json, McpJsonContext.Default.McpGatewayResult) ?? new McpGatewayResult();

    /// <summary>Parses <c>gateway_probe</c>.</summary>
    public static McpGatewayProbe GatewayProbe(string json) =>
        JsonSerializer.Deserialize(json, McpJsonContext.Default.McpGatewayProbe) ?? new McpGatewayProbe();

    /// <summary>Parses <c>server_probe</c>.</summary>
    public static McpServerProbeResult ServerProbe(string json) =>
        JsonSerializer.Deserialize(json, McpJsonContext.Default.McpServerProbeResult) ?? new McpServerProbeResult();

    /// <summary>Parses <c>acl_get</c>.</summary>
    public static McpAclSnapshot Acl(string json) =>
        JsonSerializer.Deserialize(json, McpJsonContext.Default.McpAclSnapshot) ?? new McpAclSnapshot();

    /// <summary>Parses <c>doctor_run</c>.</summary>
    public static McpDoctorReport Doctor(string json) =>
        JsonSerializer.Deserialize(json, McpJsonContext.Default.McpDoctorReport) ?? new McpDoctorReport();

    /// <summary>Parses <c>local_tools_list</c>.</summary>
    public static McpLocalToolsResult LocalTools(string json) =>
        JsonSerializer.Deserialize(json, McpJsonContext.Default.McpLocalToolsResult) ?? new McpLocalToolsResult();

    /// <summary>Parses <c>server_list</c>.</summary>
    public static IReadOnlyList<McpServerSummary> Servers(string json) => Envelope(json).Servers ?? [];

    /// <summary>Parses <c>server_save</c>.</summary>
    public static McpServerSummary? SavedServer(string json) => Envelope(json).Server;

    /// <summary>Parses <c>client_list</c>.</summary>
    public static IReadOnlyList<McpClientStatus> Clients(string json) => Envelope(json).Clients ?? [];

    /// <summary>Parses <c>client_sync_preview</c>.</summary>
    public static IReadOnlyList<McpClientSyncPreview> SyncPreviews(string json) => Envelope(json).Previews ?? [];

    /// <summary>Parses <c>client_sync_apply</c> or <c>client_eject</c>.</summary>
    public static IReadOnlyList<McpClientSyncOutcome> SyncOutcomes(string json) => Envelope(json).Outcomes ?? [];

    /// <summary>Parses <c>watch_recent</c>.</summary>
    public static IReadOnlyList<McpTrafficEvent> TrafficEvents(string json) => Envelope(json).Events ?? [];

    /// <summary>Parses one-shot <c>token_copy</c>; callers must never log or retain the returned token.</summary>
    public static string? OneShotToken(string json) => Envelope(json).Token;

    /// <summary>Parses <c>watch_set_active</c>.</summary>
    public static bool WatchActive(string json) => Envelope(json).Active;

    /// <summary>Parses <c>ok</c> flag from a command response.</summary>
    public static bool IsOk(string json) => Envelope(json).Ok;

    /// <summary>Command with only its op.</summary>
    public static string Op(string op) => Command(op, _ => { });

    /// <summary><c>gateway_start</c> or <c>gateway_restart</c> with optional port.</summary>
    public static string GatewayWithPort(string op, int? port) => Command(op, w =>
    {
        if (port is { } p)
        {
            w.WriteNumber("port", p);
        }
    });

    /// <summary>Command naming a server (<c>server_delete</c>, <c>server_probe</c>, <c>server_accept_pin</c>).</summary>
    public static string WithServer(string op, string name) => Command(op, w => w.WriteString("name", name.Trim()));

    /// <summary><c>server_toggle</c>.</summary>
    public static string ServerToggle(string name, bool? enabled) => Command("server_toggle", w =>
    {
        w.WriteString("name", name.Trim());
        if (enabled is { } e)
        {
            w.WriteBoolean("enabled", e);
        }
    });

    /// <summary><c>server_save</c>; env and header values pass directly to core and are never logged.</summary>
    public static string ServerSave(McpServerSaveInput input) => Command("server_save", w =>
    {
        w.WriteString("name", input.Name.Trim());
        if (input.Enabled is { } enabled)
        {
            w.WriteBoolean("enabled", enabled);
        }
        var transport = string.Equals(input.TransportType, McpValues.TransportHttp, StringComparison.OrdinalIgnoreCase)
            ? McpValues.TransportHttp
            : McpValues.TransportStdio;
        w.WriteString("transport_type", transport);
        if (transport == McpValues.TransportHttp)
        {
            w.WriteString("url", input.Url.Trim());
            if (input.Headers is not null)
            {
                WriteStringMap(w, "headers", input.Headers);
            }
            if (input.HeadersCommand is not null)
            {
                WriteStringArray(w, "headers_command", input.HeadersCommand);
            }
        }
        else
        {
            w.WriteString("command", input.Command.Trim());
            WriteStringArray(w, "args", input.Args);
            if (input.Env is not null)
            {
                WriteStringMap(w, "env", input.Env);
            }
        }
        if (input.Tags is not null)
        {
            WriteStringArray(w, "tags", input.Tags);
        }
        if (input.CallsPerMinute is { } cpm and >= 1)
        {
            w.WriteNumber("calls_per_minute", cpm);
        }
        if (input.Tools is not null)
        {
            w.WritePropertyName("tools");
            WriteToolRules(w, input.Tools);
        }
    });

    /// <summary>Client sync command (<c>client_sync_preview</c>, <c>client_sync_apply</c>, <c>client_eject</c>).</summary>
    public static string ClientSync(string op, IReadOnlyList<string>? clients) => Command(op, w =>
    {
        if (clients is { Count: > 0 })
        {
            WriteStringArray(w, "clients", clients);
        }
    });

    /// <summary><c>acl_save</c>.</summary>
    public static string AclSave(
        IReadOnlyDictionary<string, McpClientRule>? clients,
        IReadOnlyDictionary<string, McpToolRules>? servers) => Command("acl_save", w =>
    {
        if (clients is not null)
        {
            w.WriteStartObject("clients");
            foreach (var (clientId, rule) in clients)
            {
                w.WriteStartObject(clientId);
                WriteStringArray(w, "servers", rule.Servers);
                if (rule.MaxTools is { } max)
                {
                    w.WriteNumber("max_tools", max);
                }
                else
                {
                    w.WriteNull("max_tools");
                }
                w.WritePropertyName("tools");
                WriteToolRules(w, rule.Tools);
                w.WriteEndObject();
            }
            w.WriteEndObject();
        }
        if (servers is not null)
        {
            w.WriteStartObject("servers");
            foreach (var (serverName, rules) in servers)
            {
                w.WritePropertyName(serverName);
                WriteToolRules(w, rules);
            }
            w.WriteEndObject();
        }
    });

    /// <summary><c>watch_recent</c>.</summary>
    public static string WatchRecent(int limit, string? server, string? client, string? kind) => Command("watch_recent", w =>
    {
        w.WriteNumber("limit", Math.Clamp(limit, 1, 500));
        WriteIfAny(w, "server", server);
        WriteIfAny(w, "client", client);
        WriteIfAny(w, "kind", kind);
    });

    /// <summary><c>watch_set_active</c>.</summary>
    public static string WatchSetActive(bool active) => Command("watch_set_active", w => w.WriteBoolean("active", active));

    /// <summary><c>doctor_run</c>.</summary>
    public static string DoctorRun(bool probe) => Command("doctor_run", w => w.WriteBoolean("probe", probe));

    internal static string Command(string op, Action<Utf8JsonWriter> fields)
    {
        var buffer = new ArrayBufferWriter<byte>();
        using (var w = new Utf8JsonWriter(buffer))
        {
            w.WriteStartObject();
            w.WriteString("op", op);
            fields(w);
            w.WriteEndObject();
        }
        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }

    private static McpEnvelope Envelope(string json) =>
        JsonSerializer.Deserialize(json, McpJsonContext.Default.McpEnvelope) ?? new McpEnvelope();

    private static void WriteToolRules(Utf8JsonWriter w, McpToolRules rules)
    {
        w.WriteStartObject();
        WriteStringArray(w, "allow", rules.Allow);
        WriteStringArray(w, "deny", rules.Deny);
        w.WriteString("drift", string.IsNullOrWhiteSpace(rules.Drift) ? McpValues.DriftWarn : rules.Drift);
        w.WriteEndObject();
    }

    private static void WriteStringArray(Utf8JsonWriter w, string name, IReadOnlyList<string> values)
    {
        w.WriteStartArray(name);
        foreach (var value in values)
        {
            w.WriteStringValue(value);
        }
        w.WriteEndArray();
    }

    private static void WriteStringMap(Utf8JsonWriter w, string name, IReadOnlyDictionary<string, string> values)
    {
        w.WriteStartObject(name);
        foreach (var (key, value) in values)
        {
            w.WriteString(key, value);
        }
        w.WriteEndObject();
    }

    private static void WriteIfAny(Utf8JsonWriter w, string name, string? value)
    {
        if (!string.IsNullOrWhiteSpace(value))
        {
            w.WriteString(name, value.Trim());
        }
    }
}
