using System.Text;
using System.Text.Json.Serialization;

namespace Flash.Kit.Browser;

/// <summary>One currently connected browser extension session (redacted: no URLs, titles, or tokens).</summary>
public sealed record ConnectedBrowserInfo
{
    /// <summary>Monotonic connection id.</summary>
    [JsonPropertyName("id")]
    public ulong Id { get; set; }

    /// <summary>Browser identifier ("chrome", "edge", "brave", "arc", "firefox", "zen", etc.).</summary>
    [JsonPropertyName("browser")]
    public string Browser { get; set; } = "";

    /// <summary>Extension version string.</summary>
    [JsonPropertyName("version")]
    public string Version { get; set; } = "";

    /// <summary>Connection timestamp in Unix milliseconds.</summary>
    [JsonPropertyName("connectedAtMs")]
    public long ConnectedAtMs { get; set; }
}

/// <summary>Detection and Native Messaging manifest install status of one desktop browser.</summary>
public sealed record DetectedBrowser
{
    /// <summary>Stable lowercase browser id ("chrome", "arc", "brave", "edge", "chromium", "firefox", "zen").</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Human-readable display name.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>Manifest family: "chromium" or "mozilla".</summary>
    [JsonPropertyName("family")]
    public string Family { get; set; } = BrowserExtensionValues.FamilyChromium;

    /// <summary>True when the browser's profile/config directory exists on disk.</summary>
    [JsonPropertyName("detected")]
    public bool Detected { get; set; }

    /// <summary>True when Flash's Native Messaging host manifest is installed for this browser.</summary>
    [JsonPropertyName("installed")]
    public bool Installed { get; set; }
}

/// <summary>
/// Redacted Flash Browser Extension bridge state returned by <c>browser_state_json</c>.
/// Never holds bridge authentication tokens, tab URLs, page titles, or page content.
/// </summary>
public sealed record BrowserExtensionState
{
    /// <summary>Empty state before the core answers.</summary>
    public static BrowserExtensionState Empty { get; } = new();

    /// <summary>Value of <c>[browser].enabled</c>.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; } = true;

    /// <summary>True while the loopback TCP bridge listener is active.</summary>
    [JsonPropertyName("running")]
    public bool Running { get; set; }

    /// <summary>Bound ephemeral loopback port (0 when stopped).</summary>
    [JsonPropertyName("port")]
    public int Port { get; set; }

    /// <summary>Native Messaging host identifier ("app.flashlauncher.browser").</summary>
    [JsonPropertyName("hostId")]
    public string HostId { get; set; } = BrowserExtensionValues.HostId;

    /// <summary>Currently connected browser extension sessions.</summary>
    [JsonPropertyName("connectedBrowsers")]
    public IReadOnlyList<ConnectedBrowserInfo> ConnectedBrowsers { get; set; } = [];

    /// <summary>Number of connected browser extension sessions.</summary>
    [JsonPropertyName("connectedCount")]
    public int ConnectedCount { get; set; }

    /// <summary>Browser IDs with an installed Native Messaging host manifest.</summary>
    [JsonPropertyName("installedBrowsers")]
    public IReadOnlyList<string> InstalledBrowsers { get; set; } = [];

    /// <summary>Full list of supported desktop browsers with detection and install status.</summary>
    [JsonPropertyName("detectedBrowsers")]
    public IReadOnlyList<DetectedBrowser> DetectedBrowsers { get; set; } = [];

    /// <summary>Value of <c>[browser].focus_website_blocking</c>.</summary>
    [JsonPropertyName("focusBlockingEnabled")]
    public bool FocusBlockingEnabled { get; set; } = true;

    /// <summary>True when compiled Focus website blocking rules are currently active.</summary>
    [JsonPropertyName("focusRulesActive")]
    public bool FocusRulesActive { get; set; }

    /// <summary>Active Focus mode ("block" or "allow").</summary>
    [JsonPropertyName("focusMode")]
    public string FocusMode { get; set; } = "block";

    /// <summary>Number of compiled Focus domains (never exposes the domains themselves here).</summary>
    [JsonPropertyName("focusDomainCount")]
    public int FocusDomainCount { get; set; }

    /// <summary>Value of <c>[browser].allow_page_content</c>.</summary>
    [JsonPropertyName("allowPageContent")]
    public bool AllowPageContent { get; set; } = true;

    /// <summary>Value of <c>[browser].allow_incognito_context</c>.</summary>
    [JsonPropertyName("allowIncognitoContext")]
    public bool AllowIncognitoContext { get; set; }

    /// <summary>Value of <c>[browser].prefer_existing_tab_match</c> ("exact", "origin_path", or "host").</summary>
    [JsonPropertyName("preferExistingTabMatch")]
    public string PreferExistingTabMatch { get; set; } = BrowserExtensionValues.MatchOriginPath;

    /// <summary>User-configured sensitive domains excluded from browser tab context.</summary>
    [JsonPropertyName("sensitiveDomains")]
    public IReadOnlyList<string> SensitiveDomains { get; set; } = [];

    /// <summary>Redacted fingerprint for suppressing redundant settings redraws.</summary>
    public string ConfigFingerprint() => string.Join('\u001f',
        Enabled, Running, Port, ConnectedCount,
        string.Join(',', ConnectedBrowsers.Select(b => $"{b.Id}:{b.Browser}:{b.Version}")),
        string.Join(',', InstalledBrowsers),
        string.Join(',', DetectedBrowsers.Select(b => $"{b.Id}:{(b.Detected ? 1 : 0)}:{(b.Installed ? 1 : 0)}")),
        FocusBlockingEnabled, FocusRulesActive, FocusMode, FocusDomainCount,
        AllowPageContent, AllowIncognitoContext, PreferExistingTabMatch,
        string.Join(',', SensitiveDomains));
}

/// <summary>One browser Native Messaging install failure entry.</summary>
public sealed record BrowserHostInstallFailure
{
    /// <summary>Browser ID.</summary>
    [JsonPropertyName("browser")]
    public string Browser { get; set; } = "";

    /// <summary>Short non-sensitive reason.</summary>
    [JsonPropertyName("reason")]
    public string Reason { get; set; } = "";
}

/// <summary>Response of <c>install_host</c>.</summary>
public sealed record BrowserHostInstallResult
{
    /// <summary>True when the command succeeded.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Browser IDs whose manifests were installed.</summary>
    [JsonPropertyName("installed")]
    public IReadOnlyList<string> Installed { get; set; } = [];

    /// <summary>Browser IDs that failed installation.</summary>
    [JsonPropertyName("failed")]
    public IReadOnlyList<BrowserHostInstallFailure> Failed { get; set; } = [];

    /// <summary>File name of the written OS launcher script.</summary>
    [JsonPropertyName("launcherName")]
    public string LauncherName { get; set; } = "";

    /// <summary>Updated bridge state.</summary>
    [JsonPropertyName("state")]
    public BrowserExtensionState? State { get; set; }
}

/// <summary>Response of <c>uninstall_host</c>.</summary>
public sealed record BrowserHostUninstallResult
{
    /// <summary>True when the command succeeded.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Browser IDs whose manifests were removed.</summary>
    [JsonPropertyName("removed")]
    public IReadOnlyList<string> Removed { get; set; } = [];

    /// <summary>Updated bridge state.</summary>
    [JsonPropertyName("state")]
    public BrowserExtensionState? State { get; set; }
}

/// <summary>Response of <c>start_bridge</c> or <c>stop_bridge</c>.</summary>
public sealed record BrowserBridgeToggleResult
{
    /// <summary>True when the command succeeded.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Whether the bridge is now running.</summary>
    [JsonPropertyName("running")]
    public bool Running { get; set; }

    /// <summary>Bound ephemeral loopback port (0 when stopped).</summary>
    [JsonPropertyName("port")]
    public int Port { get; set; }

    /// <summary>Updated bridge state.</summary>
    [JsonPropertyName("state")]
    public BrowserExtensionState? State { get; set; }
}

/// <summary>Response of <c>focus_or_open_tab</c>.</summary>
public sealed record BrowserFocusOrOpenResult
{
    /// <summary>True when the command completed.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>True when a connected extension handled the request (focused or opened a tab).</summary>
    [JsonPropertyName("handled")]
    public bool Handled { get; set; }

    /// <summary>"focused", "opened", or "unavailable".</summary>
    [JsonPropertyName("action")]
    public string Action { get; set; } = BrowserExtensionValues.ActionUnavailable;

    /// <summary>Browser that handled the request, if any.</summary>
    [JsonPropertyName("browser")]
    public string? Browser { get; set; }

    /// <summary>Browser-specific tab ID, if reported.</summary>
    [JsonPropertyName("tabId")]
    public long? TabId { get; set; }

    /// <summary>Browser-specific window ID, if reported.</summary>
    [JsonPropertyName("windowId")]
    public long? WindowId { get; set; }
}

/// <summary>Response of <c>active_tab</c>; URL, title, and Markdown are redacted from <see cref="ToString"/>.</summary>
public sealed record BrowserActiveTabResult
{
    /// <summary>True when the command completed.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>True when a non-blocked active tab was available.</summary>
    [JsonPropertyName("available")]
    public bool Available { get; set; }

    /// <summary>Browser identifier.</summary>
    [JsonPropertyName("browser")]
    public string Browser { get; set; } = "";

    /// <summary>Active tab URL (never logged).</summary>
    [JsonPropertyName("url")]
    public string Url { get; set; } = "";

    /// <summary>Active tab title (never logged).</summary>
    [JsonPropertyName("title")]
    public string Title { get; set; } = "";

    /// <summary>Optional bounded sanitized page Markdown (never logged).</summary>
    [JsonPropertyName("markdown")]
    public string? Markdown { get; set; }

    /// <summary>Browser-specific tab ID.</summary>
    [JsonPropertyName("tabId")]
    public long? TabId { get; set; }

    /// <summary>Browser-specific window ID.</summary>
    [JsonPropertyName("windowId")]
    public long? WindowId { get; set; }

    /// <summary>Whether the active tab is incognito/private.</summary>
    [JsonPropertyName("incognito")]
    public bool Incognito { get; set; }

    /// <inheritdoc />
    public override string ToString() =>
        $"BrowserActiveTabResult {{ Ok = {Ok}, Available = {Available}, Browser = {Browser}, HasMarkdown = {!string.IsNullOrEmpty(Markdown)}, Incognito = {Incognito} }}";
}

/// <summary>One open browser tab returned by <c>list_tabs</c>; URL and title are redacted from <see cref="ToString"/>.</summary>
public sealed record BrowserTabInfo
{
    /// <summary>Browser identifier.</summary>
    [JsonPropertyName("browser")]
    public string Browser { get; set; } = "";

    /// <summary>Browser-specific tab ID.</summary>
    [JsonPropertyName("id")]
    public long Id { get; set; }

    /// <summary>Browser-specific window ID.</summary>
    [JsonPropertyName("windowId")]
    public long WindowId { get; set; }

    /// <summary>Tab URL (never logged).</summary>
    [JsonPropertyName("url")]
    public string Url { get; set; } = "";

    /// <summary>Tab title (never logged).</summary>
    [JsonPropertyName("title")]
    public string Title { get; set; } = "";

    /// <summary>True when active in its window.</summary>
    [JsonPropertyName("active")]
    public bool Active { get; set; }

    /// <inheritdoc />
    public override string ToString() =>
        $"BrowserTabInfo {{ Browser = {Browser}, Id = {Id}, WindowId = {WindowId}, Active = {Active} }}";
}

/// <summary>Response of <c>push_focus_rules</c>.</summary>
public sealed record BrowserPushFocusRulesResult
{
    /// <summary>True when the command succeeded.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>True when Focus website rules are active.</summary>
    [JsonPropertyName("active")]
    public bool Active { get; set; }

    /// <summary>Focus mode ("block" or "allow").</summary>
    [JsonPropertyName("mode")]
    public string Mode { get; set; } = "block";

    /// <summary>Compiled domain count.</summary>
    [JsonPropertyName("domainCount")]
    public int DomainCount { get; set; }
}

/// <summary>Constants, labels, and local validation rules for Flash Browser Extension (mirrors core <c>m6_schema.rs</c> 1:1).</summary>
public static class BrowserExtensionValues
{
    /// <summary>Canonical Native Messaging host ID.</summary>
    public const string HostId = "app.flashlauncher.browser";

    /// <summary>Chromium manifest family.</summary>
    public const string FamilyChromium = "chromium";

    /// <summary>Mozilla manifest family.</summary>
    public const string FamilyMozilla = "mozilla";

    /// <summary>Match exact URL (scheme + host + path + query).</summary>
    public const string MatchExact = "exact";

    /// <summary>Match origin + path (ignoring query/fragment).</summary>
    public const string MatchOriginPath = "origin_path";

    /// <summary>Match host/domain only.</summary>
    public const string MatchHost = "host";

    /// <summary>Action value when no connected extension handled <c>focus_or_open_tab</c>.</summary>
    public const string ActionUnavailable = "unavailable";

    /// <summary>Maximum number of custom sensitive domains accepted by the core.</summary>
    public const int MaxSensitiveDomains = 64;

    /// <summary>Maximum UTF-8 byte length of a single domain entry accepted by the core.</summary>
    public const int MaxDomainBytes = 253;

    /// <summary>Allowed <c>[browser].prefer_existing_tab_match</c> modes in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> TabMatchModes { get; } =
    [
        (MatchExact, "Exact URL"),
        (MatchOriginPath, "Origin & Path"),
        (MatchHost, "Host / Domain"),
    ];

    /// <summary>True when <paramref name="mode"/> is "exact", "origin_path", or "host".</summary>
    public static bool IsValidTabMatchMode(string? mode) =>
        string.Equals(mode?.Trim(), MatchExact, StringComparison.Ordinal)
        || string.Equals(mode?.Trim(), MatchOriginPath, StringComparison.Ordinal)
        || string.Equals(mode?.Trim(), MatchHost, StringComparison.Ordinal);

    /// <summary>Splits comma- or line-separated domain entries into trimmed, distinct non-empty values.</summary>
    public static IReadOnlyList<string> ParseSensitiveDomains(string? raw) =>
        (raw ?? "")
            .Split([',', '\r', '\n'], StringSplitOptions.RemoveEmptyEntries)
            .Select(s => s.Trim())
            .Where(s => s.Length > 0)
            .Distinct(StringComparer.OrdinalIgnoreCase)
            .ToList();

    /// <summary>Validates <paramref name="domains"/> against the core schema limits; returns an error message or null.</summary>
    public static string? ValidateSensitiveDomains(IReadOnlyList<string> domains)
    {
        if (domains.Count > MaxSensitiveDomains)
        {
            return $"At most {MaxSensitiveDomains} sensitive domains are allowed.";
        }
        foreach (var domain in domains)
        {
            var trimmed = domain.Trim();
            if (trimmed.Length == 0 || Encoding.UTF8.GetByteCount(trimmed) > MaxDomainBytes || trimmed.Any(char.IsControl))
            {
                return "Each sensitive domain must be a non-empty single-line hostname (at most 253 bytes).";
            }
        }
        return null;
    }

    /// <summary>Human-readable bridge status summary (never contains URLs or tokens).</summary>
    public static string StatusSummary(BrowserExtensionState state)
    {
        if (!state.Enabled)
        {
            return "Disabled";
        }
        if (!state.Running)
        {
            return state.InstalledBrowsers.Count > 0
                ? $"Stopped · {state.InstalledBrowsers.Count} browser{(state.InstalledBrowsers.Count == 1 ? "" : "s")} installed"
                : "Stopped · Native host not installed";
        }
        if (state.ConnectedCount > 0)
        {
            var names = string.Join(", ", state.ConnectedBrowsers.Select(b => b.Browser).Distinct(StringComparer.OrdinalIgnoreCase));
            var suffix = names.Length > 0 ? $" ({names})" : "";
            return $"Connected: {state.ConnectedCount}{suffix} · Loopback :{state.Port}";
        }
        return $"Listening on loopback :{state.Port} · Waiting for browser extension";
    }

    /// <summary>Human-readable Focus website blocking status note.</summary>
    public static string FocusRulesSummary(BrowserExtensionState state)
    {
        if (!state.FocusBlockingEnabled)
        {
            return "Focus website blocking in the browser is off.";
        }
        if (!state.FocusRulesActive)
        {
            return "Automatically pushes active Flash Focus block/allow website rules to connected browsers.";
        }
        var modeLabel = string.Equals(state.FocusMode, "allow", StringComparison.OrdinalIgnoreCase) ? "Allow-only" : "Block";
        return $"Focus rules active ({modeLabel}: {state.FocusDomainCount} domain{(state.FocusDomainCount == 1 ? "" : "s")}).";
    }
}

/// <summary>Source-generated serializer for Browser Extension JSON payloads (zero reflection under NativeAOT).</summary>
[JsonSerializable(typeof(BrowserExtensionState))]
[JsonSerializable(typeof(BrowserHostInstallResult))]
[JsonSerializable(typeof(BrowserHostUninstallResult))]
[JsonSerializable(typeof(BrowserBridgeToggleResult))]
[JsonSerializable(typeof(BrowserFocusOrOpenResult))]
[JsonSerializable(typeof(BrowserActiveTabResult))]
[JsonSerializable(typeof(BrowserPushFocusRulesResult))]
[JsonSerializable(typeof(BrowserEnvelope))]
internal sealed partial class BrowserExtensionJsonContext : JsonSerializerContext;

/// <summary>Wrapper envelope for list responses from <c>browser_command_json</c>.</summary>
internal sealed record BrowserEnvelope
{
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    [JsonPropertyName("browsers")]
    public IReadOnlyList<DetectedBrowser>? Browsers { get; set; }

    [JsonPropertyName("tabs")]
    public IReadOnlyList<BrowserTabInfo>? Tabs { get; set; }
}
