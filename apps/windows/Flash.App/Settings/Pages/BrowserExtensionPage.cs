using Flash.Kit.Browser;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Settings → Browser Extension page: master enable toggle, loopback bridge status and Start/Stop controls,
/// detected browsers with Native Messaging host Install/Uninstall (passing packaged <c>helpers\flash.exe</c>),
/// page content &amp; incognito context toggles, Focus website blocking toggle &amp; sync, Prefer Existing Tab
/// match mode picker, and sensitive domain exclusions.
/// </summary>
internal sealed partial class BrowserExtensionPage : UserControl
{
    private readonly BrowserExtensionPageModel _model;
    private readonly StackPanel _body = new();
    private string? _extensionIdDraft;
    private string? _sensitiveDomainsDraft;

    public BrowserExtensionPage(SettingsPageHost host, BrowserExtensionPageModel model)
    {
        _ = host;
        _model = model;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        var s = _model.State;
        _body.Children.Clear();
        _body.Children.Add(Title("Browser Extension"));

        _body.Children.Add(Card(
            Row("Enable Browser Extension", Switch(s.Enabled, "Enable Browser Extension", _model.SetEnabled, "flash.settings.browser.enabled"),
                _model.ErrorOf("enabled") is { } enErr
                    ? Error(enErr)
                    : Note("Local loopback Native Messaging bridge for active tab context, @browser AI, Quicklinks tab reuse, and Focus website blocking.")),
            Row("Bridge Status", BridgeControls(s),
                _model.ErrorOf("bridge") is { } brErr
                    ? Error(brErr)
                    : Note(BrowserExtensionValues.StatusSummary(s)))));

        _body.Children.Add(Heading("Native Messaging Host"));
        _body.Children.Add(NativeHostCard(s));

        _body.Children.Add(Heading("Context & Privacy"));
        _body.Children.Add(PrivacyCard(s));

        _body.Children.Add(Heading("Focus & Quicklinks"));
        _body.Children.Add(FocusAndQuicklinksCard(s));
    }

    private UIElement BridgeControls(BrowserExtensionState s) => Buttons(
        Button(
            s.Running ? "Stop Bridge" : "Start Bridge",
            () => _ = _model.ToggleBridge(),
            primary: !s.Running && s.Enabled,
            automationId: "flash.settings.browser.toggle-bridge"),
        Button(
            "Refresh Browsers",
            _model.RefreshBrowsers,
            automationId: "flash.settings.browser.refresh"));

    private UIElement NativeHostCard(BrowserExtensionState s)
    {
        var rows = new List<UIElement>();
        var extField = Field(_extensionIdDraft ?? "", "Optional unpacked Chromium extension ID", "flash.settings.browser.extension-id");
        extField.TextChanged += (_, _) => _extensionIdDraft = extField.Text;

        var hostButtons = new List<UIElement>
        {
            Button("Install Native Host", () =>
            {
                _ = _model.InstallHost(extensionId: _extensionIdDraft);
            }, primary: s.InstalledBrowsers.Count == 0, automationId: "flash.settings.browser.install-host"),
        };
        if (s.InstalledBrowsers.Count > 0)
        {
            hostButtons.Add(Button("Uninstall All", () => _ = _model.UninstallHost(), automationId: "flash.settings.browser.uninstall-host"));
        }

        var hostNote = _model.ErrorOf("host") is { } hostErr
            ? Error(hostErr)
            : Note(_model.LastLine is { Length: > 0 } line
                ? line
                : $"Host ID: {s.HostId} · Registers manifests under your user profile (no administrator rights needed).");

        rows.Add(Row("Install or Remove Host", Buttons(hostButtons.ToArray()), hostNote));
        rows.Add(Row("Unpacked Extension ID", extField,
            Note("Optional 32-character Chromium extension ID when loading the unpacked extension in developer mode.")));

        if (s.DetectedBrowsers.Count == 0)
        {
            rows.Add(Row("Detected Browsers", Note("None found"),
                Note("Install Chrome, Edge, Brave, Arc, Chromium, Firefox, or Zen Browser, then click Refresh Browsers.")));
        }
        else
        {
            foreach (var browser in s.DetectedBrowsers)
            {
                var statusLabel = browser.Installed
                    ? "Installed"
                    : browser.Detected ? "Detected" : "Not detected";
                var browserId = browser.Id;
                UIElement control = browser.Installed
                    ? Button("Uninstall", () => _ = _model.UninstallHost([browserId]), automationId: $"flash.settings.browser.uninstall.{browserId}")
                    : browser.Detected
                        ? Button("Install", () => _ = _model.InstallHost([browserId], _extensionIdDraft), automationId: $"flash.settings.browser.install.{browserId}")
                        : Note(statusLabel);
                rows.Add(Row(browser.Name, control, Note($"{statusLabel} · {browser.Family}")));
            }
        }

        return Card(rows.ToArray());
    }

    private UIElement PrivacyCard(BrowserExtensionState s)
    {
        var domainsField = Field(_sensitiveDomainsDraft ?? _model.SensitiveDomainsText, "bank.example.com, internal.corp", "flash.settings.browser.sensitive-domains");
        domainsField.TextChanged += (_, _) => _sensitiveDomainsDraft = domainsField.Text;

        return Card(
            Row("Allow Page Content Extraction", Switch(s.AllowPageContent, "Allow Page Content Extraction", _model.SetAllowPageContent, "flash.settings.browser.allow-page-content"),
                _model.ErrorOf("allow_page_content") is { } pcErr
                    ? Error(pcErr)
                    : Note("Lets @browser and {browser-tab:markdown} extract bounded, sanitized page Markdown on demand (passwords and card fields are stripped).")),
            Row("Allow Incognito / Private Context", Switch(s.AllowIncognitoContext, "Allow Incognito / Private Context", _model.SetAllowIncognitoContext, "flash.settings.browser.allow-incognito"),
                _model.ErrorOf("allow_incognito") is { } incErr
                    ? Error(incErr)
                    : Note("Off by default. When off, incognito and private browser windows are never read by Flash.")),
            Row("Sensitive Domains", Buttons(domainsField, Button("Save Domains", () =>
            {
                if (_model.SetSensitiveDomains(_sensitiveDomainsDraft ?? domainsField.Text))
                {
                    _sensitiveDomainsDraft = null;
                }
            }, automationId: "flash.settings.browser.sensitive-domains-save")),
                _model.ErrorOf("sensitive_domains") is { } domErr
                    ? Error(domErr)
                    : Note("Comma-separated hostnames excluded from active tab context and page Markdown extraction (banking and password managers are excluded by default).")));
    }

    private UIElement FocusAndQuicklinksCard(BrowserExtensionState s) => Card(
        Row("Focus Website Blocking", Buttons(
            Switch(s.FocusBlockingEnabled, "Focus Website Blocking", _model.SetFocusWebsiteBlocking, "flash.settings.browser.focus-blocking"),
            Button("Sync Rules", () => _ = _model.PushFocusRules(), automationId: "flash.settings.browser.sync-focus")),
            _model.ErrorOf("focus_blocking") is { } fbErr
                ? Error(fbErr)
                : Note(BrowserExtensionValues.FocusRulesSummary(s))),
        Row("Prefer Existing Tab Match", Choices("browserTabMatch", BrowserExtensionValues.TabMatchModes, s.PreferExistingTabMatch, v => _ = _model.SetPreferExistingTabMatch(v), "flash.settings.browser.tab-match"),
            _model.ErrorOf("tab_match") is { } tmErr
                ? Error(tmErr)
                : Note("How Quicklinks with Prefer Existing Tab enabled match an already-open browser tab.")));
}
