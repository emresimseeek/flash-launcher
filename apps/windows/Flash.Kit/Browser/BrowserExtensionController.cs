using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Browser;

/// <summary>The core's Browser Extension bridge calls; production goes through <see cref="ICoreClient"/>, tests fake it.</summary>
public interface IBrowserExtensionCore
{
    /// <summary>Returns the redacted state JSON payload (never includes tokens, URLs, or content).</summary>
    string State();

    /// <summary>Executes one Browser Extension JSON command and returns its JSON answer.</summary>
    string Command(string json);
}

/// <summary><see cref="IBrowserExtensionCore"/> over <see cref="ICoreClient"/>.</summary>
public sealed class CoreBrowserExtension(ICoreClient core) : IBrowserExtensionCore
{
    /// <inheritdoc />
    public string State() => core.BrowserStateJson();

    /// <inheritdoc />
    public string Command(string json) => core.BrowserCommandJson(json);
}

/// <summary>Desktop host bridge for Browser Extension actions (clipboard copy and resolving packaged CLI path).</summary>
public interface IBrowserExtensionHost
{
    /// <summary>Copies text to the clipboard; <paramref name="done"/> gets a failure line or null.</summary>
    void Copy(string text, Action<string?> done);

    /// <summary>Resolves the packaged <c>helpers\flash.exe</c> path, or null when unavailable.</summary>
    string? ResolveFlashBinPath() => null;
}

/// <summary>
/// Flash Browser Extension controller on Windows: redacted state refresh, browser detection, Native Messaging
/// host install/uninstall, loopback bridge start/stop, active tab URL/Markdown reads, Quicklink focus-or-open tab
/// delegation with URL fallback, and Focus website blocking rule push.
/// Never logs URLs, tokens, tab titles, or page Markdown.
/// </summary>
public sealed class BrowserExtensionController
{
    private readonly IBrowserExtensionCore _core;
    private readonly IBrowserExtensionHost _host;
    private readonly Action<string> _status;
    private string _fingerprint = "";

    /// <summary>Creates a controller over the core and desktop host.</summary>
    public BrowserExtensionController(
        IBrowserExtensionCore core,
        IBrowserExtensionHost host,
        Action<string> status)
    {
        _core = core;
        _host = host;
        _status = line =>
        {
            LastLine = line;
            status(line);
        };
    }

    /// <summary>Last redacted state read from the core.</summary>
    public BrowserExtensionState Current { get; private set; } = BrowserExtensionState.Empty;

    /// <summary>Last status line shown to the user.</summary>
    public string? LastLine { get; private set; }

    /// <summary>Raised when the bridge state refreshes.</summary>
    public event Action? Changed;

    /// <summary>Reads the latest redacted state from the core; returns true when state changed.</summary>
    public bool Refresh()
    {
        BrowserExtensionState state;
        try
        {
            state = BrowserExtensionJson.State(_core.State());
        }
        catch (FlashException e)
        {
            AppLog.Warn($"browser state not read kind={e.Kind}");
            return false;
        }
        return ApplyState(state);
    }

    /// <summary>Handles <see cref="BrowserBridgeChangedEvent"/> from the core.</summary>
    public bool OnCoreChanged() => Refresh();

    /// <summary>Detects supported browsers on this machine.</summary>
    public IReadOnlyList<DetectedBrowser> DetectBrowsers() =>
        Send(BrowserExtensionJson.Op("detect_browsers"), quiet: true) is { } json
            ? BrowserExtensionJson.DetectedBrowsers(json)
            : [];

    /// <summary>Installs Native Messaging host manifests for <paramref name="browsers"/> (or all detected browsers when null/empty).</summary>
    public BrowserHostInstallResult? InstallHost(
        IReadOnlyList<string>? browsers = null,
        string? extensionId = null,
        string? flashBinPath = null)
    {
        var binPath = string.IsNullOrWhiteSpace(flashBinPath) ? _host.ResolveFlashBinPath() : flashBinPath.Trim();
        var cmd = BrowserExtensionJson.InstallHost(browsers, extensionId, flashBinPath: binPath);
        if (Send(cmd) is not { } json)
        {
            return null;
        }
        var result = BrowserExtensionJson.InstallResult(json);
        if (result.State is not null)
        {
            _ = ApplyState(result.State);
        }
        else
        {
            _ = Refresh();
        }
        if (result.Installed.Count > 0)
        {
            var suffix = result.Failed.Count > 0 ? $" ({result.Failed.Count} failed)" : "";
            _status($"Installed browser extension host for {result.Installed.Count} browser{(result.Installed.Count == 1 ? "" : "s")}{suffix}");
        }
        else if (result.Failed.Count > 0)
        {
            _status($"Browser extension host install failed: {result.Failed[0].Reason}");
        }
        else
        {
            _status("No supported browsers detected for Native Messaging host install");
        }
        return result;
    }

    /// <summary>Uninstalls Native Messaging host manifests for <paramref name="browsers"/> (or all browsers when null/empty).</summary>
    public BrowserHostUninstallResult? UninstallHost(IReadOnlyList<string>? browsers = null)
    {
        if (Send(BrowserExtensionJson.UninstallHost(browsers)) is not { } json)
        {
            return null;
        }
        var result = BrowserExtensionJson.UninstallResult(json);
        if (result.State is not null)
        {
            _ = ApplyState(result.State);
        }
        else
        {
            _ = Refresh();
        }
        _status(result.Removed.Count > 0
            ? $"Removed browser extension host from {result.Removed.Count} browser{(result.Removed.Count == 1 ? "" : "s")}"
            : "No browser extension host manifests were installed");
        return result;
    }

    /// <summary>Starts the loopback browser bridge listener.</summary>
    public BrowserBridgeToggleResult? StartBridge()
    {
        if (!Current.Enabled)
        {
            _status("Flash Browser Extension is off. Turn it on in Settings › Browser Extension.");
            return null;
        }
        if (Send(BrowserExtensionJson.Op("start_bridge")) is not { } json)
        {
            return null;
        }
        var result = BrowserExtensionJson.ToggleResult(json);
        if (result.State is not null)
        {
            _ = ApplyState(result.State);
        }
        else
        {
            _ = Refresh();
        }
        _status($"Browser bridge listening on loopback :{result.Port}");
        return result;
    }

    /// <summary>Stops the loopback browser bridge listener.</summary>
    public BrowserBridgeToggleResult? StopBridge()
    {
        if (Send(BrowserExtensionJson.Op("stop_bridge")) is not { } json)
        {
            return null;
        }
        var result = BrowserExtensionJson.ToggleResult(json);
        if (result.State is not null)
        {
            _ = ApplyState(result.State);
        }
        else
        {
            _ = Refresh();
        }
        _status("Browser bridge stopped");
        return result;
    }

    /// <summary>Starts or stops the loopback bridge depending on current state.</summary>
    public BrowserBridgeToggleResult? ToggleBridge() => Current.Running ? StopBridge() : StartBridge();

    /// <summary>Reads the active browser tab metadata, and optionally sanitized page Markdown.</summary>
    public BrowserActiveTabResult? GetActiveTab(bool includeMarkdown = false)
    {
        if (!Current.Enabled)
        {
            return new BrowserActiveTabResult { Ok = true, Available = false };
        }
        return Send(BrowserExtensionJson.ActiveTab(includeMarkdown), quiet: true) is { } json
            ? BrowserExtensionJson.ActiveTabResult(json)
            : null;
    }

    /// <summary>Lists open non-blocked tabs across connected browser extensions.</summary>
    public IReadOnlyList<BrowserTabInfo> ListTabs() =>
        Current.Enabled && Send(BrowserExtensionJson.Op("list_tabs"), quiet: true) is { } json
            ? BrowserExtensionJson.Tabs(json)
            : [];

    /// <summary>Asks a connected browser extension to focus an existing matching tab or open <paramref name="url"/>.</summary>
    public BrowserFocusOrOpenResult? FocusOrOpenTab(string url, string? matchMode = null)
    {
        if (string.IsNullOrWhiteSpace(url) || !Current.Enabled)
        {
            return new BrowserFocusOrOpenResult { Ok = true, Handled = false, Action = BrowserExtensionValues.ActionUnavailable };
        }
        return Send(BrowserExtensionJson.FocusOrOpenTab(url, matchMode), quiet: true) is { } json
            ? BrowserExtensionJson.FocusOrOpenResult(json)
            : null;
    }

    /// <summary>
    /// Opens a rendered URL quicklink: when <paramref name="preferExistingTab"/> is true, first asks the
    /// Browser Extension to focus or open a matching tab, falling back cleanly to <paramref name="fallbackOpenUrl"/>
    /// whenever the bridge is unavailable or returns <c>handled == false</c>.
    /// </summary>
    public bool TryOpenQuicklinkUrl(string url, bool preferExistingTab, Func<Uri, bool> fallbackOpenUrl)
    {
        ArgumentNullException.ThrowIfNull(fallbackOpenUrl);
        if (preferExistingTab && FocusOrOpenTab(url) is { Handled: true })
        {
            return true;
        }
        return Uri.TryCreate(url, UriKind.Absolute, out var uri) && fallbackOpenUrl(uri);
    }

    /// <summary>Copies the active browser tab URL to the clipboard (never logs the URL).</summary>
    public bool CopyActiveTabUrl()
    {
        if (!Current.Enabled)
        {
            _status("Flash Browser Extension is off. Turn it on in Settings › Browser Extension.");
            return false;
        }
        var tab = GetActiveTab(includeMarkdown: false);
        if (tab is not { Available: true } || string.IsNullOrEmpty(tab.Url))
        {
            _status("No active browser tab available. Connect the Flash Browser Extension first.");
            return false;
        }
        _host.Copy(tab.Url, err => _status(err ?? "Active tab URL copied"));
        return true;
    }

    /// <summary>Copies the active browser tab sanitized Markdown to the clipboard (never logs URL or page content).</summary>
    public bool CopyActiveTabMarkdown()
    {
        if (!Current.Enabled)
        {
            _status("Flash Browser Extension is off. Turn it on in Settings › Browser Extension.");
            return false;
        }
        if (!Current.AllowPageContent)
        {
            _status("Page content extraction is off in Settings › Browser Extension.");
            return false;
        }
        var tab = GetActiveTab(includeMarkdown: true);
        if (tab is not { Available: true })
        {
            _status("No active browser tab available. Connect the Flash Browser Extension first.");
            return false;
        }
        if (string.IsNullOrWhiteSpace(tab.Markdown))
        {
            _status("No page Markdown available for this tab (grant page access in the extension popup if needed).");
            return false;
        }
        _host.Copy(tab.Markdown, err => _status(err ?? "Active tab Markdown copied"));
        return true;
    }

    /// <summary>Recompiles and pushes current Flash Focus website rules to connected browser extensions.</summary>
    public BrowserPushFocusRulesResult? PushFocusRules()
    {
        if (Send(BrowserExtensionJson.Op("push_focus_rules")) is not { } json)
        {
            return null;
        }
        var result = BrowserExtensionJson.PushFocusRulesResult(json);
        _ = Refresh();
        _status(result.Active
            ? $"Synced {result.DomainCount} Focus domain{(result.DomainCount == 1 ? "" : "s")} to connected browsers"
            : "Cleared browser Focus website rules");
        return result;
    }

    private bool ApplyState(BrowserExtensionState state)
    {
        Current = state;
        var next = state.ConfigFingerprint();
        var changed = next != _fingerprint;
        _fingerprint = next;
        Changed?.Invoke();
        return changed;
    }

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
            AppLog.Warn($"browser command refused kind={e.Kind}");
            return null;
        }
    }
}
