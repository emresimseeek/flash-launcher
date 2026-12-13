using System.Buffers;
using System.Text;
using System.Text.Json;

namespace Flash.Kit.Browser;

/// <summary>Reads core Browser Extension JSON payloads and writes JSON commands without reflection (NativeAOT).</summary>
public static class BrowserExtensionJson
{
    /// <summary>Parses <c>browser_state_json</c> or <c>{"op":"state"}</c>.</summary>
    public static BrowserExtensionState State(string json) =>
        JsonSerializer.Deserialize(json, BrowserExtensionJsonContext.Default.BrowserExtensionState)
        ?? BrowserExtensionState.Empty;

    /// <summary>Parses <c>detect_browsers</c>.</summary>
    public static IReadOnlyList<DetectedBrowser> DetectedBrowsers(string json) =>
        Envelope(json).Browsers ?? [];

    /// <summary>Parses <c>install_host</c>.</summary>
    public static BrowserHostInstallResult InstallResult(string json) =>
        JsonSerializer.Deserialize(json, BrowserExtensionJsonContext.Default.BrowserHostInstallResult)
        ?? new BrowserHostInstallResult();

    /// <summary>Parses <c>uninstall_host</c>.</summary>
    public static BrowserHostUninstallResult UninstallResult(string json) =>
        JsonSerializer.Deserialize(json, BrowserExtensionJsonContext.Default.BrowserHostUninstallResult)
        ?? new BrowserHostUninstallResult();

    /// <summary>Parses <c>start_bridge</c> or <c>stop_bridge</c>.</summary>
    public static BrowserBridgeToggleResult ToggleResult(string json) =>
        JsonSerializer.Deserialize(json, BrowserExtensionJsonContext.Default.BrowserBridgeToggleResult)
        ?? new BrowserBridgeToggleResult();

    /// <summary>Parses <c>focus_or_open_tab</c>.</summary>
    public static BrowserFocusOrOpenResult FocusOrOpenResult(string json) =>
        JsonSerializer.Deserialize(json, BrowserExtensionJsonContext.Default.BrowserFocusOrOpenResult)
        ?? new BrowserFocusOrOpenResult();

    /// <summary>Parses <c>active_tab</c>.</summary>
    public static BrowserActiveTabResult ActiveTabResult(string json) =>
        JsonSerializer.Deserialize(json, BrowserExtensionJsonContext.Default.BrowserActiveTabResult)
        ?? new BrowserActiveTabResult();

    /// <summary>Parses <c>list_tabs</c>.</summary>
    public static IReadOnlyList<BrowserTabInfo> Tabs(string json) =>
        Envelope(json).Tabs ?? [];

    /// <summary>Parses <c>push_focus_rules</c>.</summary>
    public static BrowserPushFocusRulesResult PushFocusRulesResult(string json) =>
        JsonSerializer.Deserialize(json, BrowserExtensionJsonContext.Default.BrowserPushFocusRulesResult)
        ?? new BrowserPushFocusRulesResult();

    /// <summary>Command with only its op (<c>state</c>, <c>detect_browsers</c>, <c>start_bridge</c>, <c>stop_bridge</c>, <c>list_tabs</c>, <c>push_focus_rules</c>).</summary>
    public static string Op(string op) => Command(op, _ => { });

    /// <summary><c>install_host</c> command.</summary>
    public static string InstallHost(
        IReadOnlyList<string>? browsers = null,
        string? extensionId = null,
        IReadOnlyList<string>? extensionIds = null,
        string? flashBinPath = null) => Command("install_host", w =>
    {
        if (browsers is { Count: > 0 })
        {
            WriteStringArray(w, "browsers", browsers);
        }
        WriteIfAny(w, "extensionId", extensionId);
        if (extensionIds is { Count: > 0 })
        {
            WriteStringArray(w, "extensionIds", extensionIds);
        }
        WriteIfAny(w, "flashBinPath", flashBinPath);
    });

    /// <summary><c>uninstall_host</c> command.</summary>
    public static string UninstallHost(IReadOnlyList<string>? browsers = null) => Command("uninstall_host", w =>
    {
        if (browsers is { Count: > 0 })
        {
            WriteStringArray(w, "browsers", browsers);
        }
    });

    /// <summary><c>focus_or_open_tab</c> command.</summary>
    public static string FocusOrOpenTab(string url, string? matchMode = null) => Command("focus_or_open_tab", w =>
    {
        w.WriteString("url", url.Trim());
        WriteIfAny(w, "matchMode", matchMode);
    });

    /// <summary><c>active_tab</c> command.</summary>
    public static string ActiveTab(bool includeMarkdown = false) => Command("active_tab", w =>
    {
        if (includeMarkdown)
        {
            w.WriteBoolean("includeMarkdown", true);
        }
    });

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

    private static BrowserEnvelope Envelope(string json) =>
        JsonSerializer.Deserialize(json, BrowserExtensionJsonContext.Default.BrowserEnvelope)
        ?? new BrowserEnvelope();

    private static void WriteStringArray(Utf8JsonWriter w, string name, IReadOnlyList<string> values)
    {
        w.WriteStartArray(name);
        foreach (var value in values)
        {
            w.WriteStringValue(value);
        }
        w.WriteEndArray();
    }

    private static void WriteIfAny(Utf8JsonWriter w, string name, string? value)
    {
        if (!string.IsNullOrWhiteSpace(value))
        {
            w.WriteString(name, value.Trim());
        }
    }
}
