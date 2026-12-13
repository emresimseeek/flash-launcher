using Flash.Kit.Browser;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Settings model for Flash Browser Extension (<c>[browser]</c> section): master enable, loopback bridge
/// start/stop, detected desktop browsers and Native Messaging host install/uninstall, page content extraction
/// toggle, incognito context toggle, Focus website blocking toggle + manual sync, Quicklink Prefer Existing Tab
/// match mode, and user-defined sensitive domain exclusions.
/// </summary>
public sealed class BrowserExtensionPageModel : PageModel
{
    /// <summary>Core settings sections that trigger a reload of this page.</summary>
    public static IReadOnlyList<string> Sections { get; } = ["browser"];

    private readonly BrowserExtensionController _browser;
    private string _fingerprint = "";

    /// <summary>Creates a Browser Extension settings page model over the core and optional app services.</summary>
    public BrowserExtensionPageModel(ICoreClient core, SettingsServices? services = null) : base(core)
    {
        var copy = services?.CopyText ?? (_ => { });
        var resolveCli = services?.ResolveCliHelper ?? (() => null);
        _browser = services?.BrowserExtension
            ?? new BrowserExtensionController(
                new CoreBrowserExtension(core),
                new SettingsBrowserHost(copy, resolveCli),
                line => LastLine = line);
    }

    /// <summary>Latest redacted Browser Extension bridge state.</summary>
    public BrowserExtensionState State { get; private set; } = BrowserExtensionState.Empty;

    /// <summary>Comma-separated view of <c>[browser].sensitive_domains</c> for editing.</summary>
    public string SensitiveDomainsText => string.Join(", ", State.SensitiveDomains);

    /// <summary>Last status line from a host install/uninstall or bridge action.</summary>
    public string? LastLine { get; private set; }

    /// <inheritdoc />
    public override void Reload()
    {
        _ = _browser.Refresh();
        State = _browser.Current;
        _fingerprint = State.ConfigFingerprint();
        RaiseChanged();
    }

    /// <summary>Handles <c>BrowserBridgeChangedEvent</c> without unnecessary redraws while typing.</summary>
    public bool OnBrowserBridgeChanged()
    {
        _ = _browser.Refresh();
        if (_browser.Current.ConfigFingerprint() == _fingerprint)
        {
            return false;
        }
        Reload();
        return true;
    }

    /// <summary>Enables or disables the Flash Browser Extension loopback bridge.</summary>
    public void SetEnabled(bool on) => WriteBool("enabled", "browser.enabled", on);

    /// <summary>Allows or blocks on-demand sanitized page Markdown extraction (<c>@browser</c> / <c>{browser-tab:markdown}</c>).</summary>
    public void SetAllowPageContent(bool on) => WriteBool("allow_page_content", "browser.allow_page_content", on);

    /// <summary>Allows or blocks reading tab context from incognito/private browser windows.</summary>
    public void SetAllowIncognitoContext(bool on) => WriteBool("allow_incognito", "browser.allow_incognito_context", on);

    /// <summary>Enables or disables automatic Flash Focus website blocking rule sync to connected browsers.</summary>
    public void SetFocusWebsiteBlocking(bool on) => WriteBool("focus_blocking", "browser.focus_website_blocking", on);

    /// <summary>Sets the Quicklink Prefer Existing Tab match granularity (<c>exact</c>, <c>origin_path</c>, or <c>host</c>).</summary>
    public bool SetPreferExistingTabMatch(string mode)
    {
        var trimmed = mode.Trim();
        if (!BrowserExtensionValues.IsValidTabMatchMode(trimmed))
        {
            SetError("tab_match", "Match mode must be \"exact\", \"origin_path\", or \"host\".");
            RaiseChanged();
            return false;
        }
        return Write("tab_match", () => Core.SetSetting("browser.prefer_existing_tab_match", Toml.Quote(trimmed)));
    }

    /// <summary>Parses, validates, and writes <c>[browser].sensitive_domains</c>.</summary>
    public bool SetSensitiveDomains(string raw)
    {
        var parsed = BrowserExtensionValues.ParseSensitiveDomains(raw);
        if (BrowserExtensionValues.ValidateSensitiveDomains(parsed) is { } err)
        {
            SetError("sensitive_domains", err);
            RaiseChanged();
            return false;
        }
        return Write("sensitive_domains", () => Core.SetSetting("browser.sensitive_domains", Toml.Array(parsed)));
    }

    /// <summary>Starts or stops the loopback browser bridge listener directly from Settings.</summary>
    public bool ToggleBridge()
    {
        var ok = _browser.ToggleBridge() is not null;
        LastLine = _browser.LastLine;
        SetError("bridge", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Installs Native Messaging host manifests for <paramref name="browsers"/> (or all detected browsers).</summary>
    public bool InstallHost(IReadOnlyList<string>? browsers = null, string? extensionId = null)
    {
        var result = _browser.InstallHost(browsers, extensionId);
        LastLine = _browser.LastLine;
        var ok = result is { Ok: true };
        SetError("host", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Uninstalls Native Messaging host manifests for <paramref name="browsers"/> (or all installed browsers).</summary>
    public bool UninstallHost(IReadOnlyList<string>? browsers = null)
    {
        var result = _browser.UninstallHost(browsers);
        LastLine = _browser.LastLine;
        var ok = result is { Ok: true };
        SetError("host", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Re-detects installed browsers and refreshes state.</summary>
    public void RefreshBrowsers()
    {
        _ = _browser.DetectBrowsers();
        Reload();
    }

    /// <summary>Pushes current Flash Focus website rules to connected browser extensions.</summary>
    public bool PushFocusRules()
    {
        var ok = _browser.PushFocusRules() is { Ok: true };
        LastLine = _browser.LastLine;
        SetError("focus_blocking", ok ? null : LastLine);
        Reload();
        return ok;
    }

    private void WriteBool(string control, string key, bool on) =>
        Write(control, () => Core.SetSetting(key, on ? "true" : "false"));

    private sealed class SettingsBrowserHost(Action<string> copy, Func<string?> resolveCli) : IBrowserExtensionHost
    {
        public void Copy(string text, Action<string?> done)
        {
            copy(text);
            done(null);
        }

        public string? ResolveFlashBinPath() => resolveCli();
    }
}
