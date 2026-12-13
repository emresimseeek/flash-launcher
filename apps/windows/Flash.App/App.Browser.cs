using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Browser;
using Flash.Kit.Settings;
using Flash.Kit.Support;
using Windows.Win32.Foundation;

namespace Flash.App;

/// <summary>
/// Flash Browser Extension &amp; Web Context Bridge on Windows: controller over the core, change events,
/// the 5 launcher commands, Quicklink Prefer Existing Tab delegation with URL fallback, and Native Messaging
/// host helper resolution (<c>helpers\flash.exe</c>). URLs, tokens, titles, and page content are never logged.
/// </summary>
public partial class App
{
    private BrowserExtensionController? _browser;

    private void StartBrowserExtension()
    {
        if (_core is null)
        {
            return;
        }
        _browser = new BrowserExtensionController(
            new CoreBrowserExtension(new CoreClient(_core)),
            new BrowserDesktop(this),
            line => ((IActionHost)this).SetActionStatus(line));
        _ = _browser.Refresh();
    }

    private void OnBrowserBridgeChangedEvent()
    {
        if (_browser?.OnCoreChanged() == true)
        {
            _settings?.OnSettingsChanged("browser");
        }
    }

    private void OnBrowserSettingsChanged() => _ = _browser?.Refresh();

    private void DisposeBrowserExtension() => _browser = null;

    private bool TryFocusOrOpenQuicklinkTab(RenderedQuicklink rendered) =>
        rendered.PreferExistingTab
        && rendered.Kind == QuicklinkLinkKind.Url
        && _browser?.FocusOrOpenTab(rendered.Link) is { Handled: true };

    string? IActionPerformers.FocusBrowserTab(string payload)
    {
        // For ext_focus payloads, Rust core already dispatched focus_tab to the browser extension;
        // raise the matching browser window without ever double-opening the URL.
        if (!BrowserTabFocus.TryParseExtFocus(payload, out var target))
        {
            return null;
        }
        var own = _window?.Handle ?? HWND.Null;
        foreach (var window in Win32WindowManager.EnumerateOpenWindows(own))
        {
            var appId = _runningApps?.AppIdOf(window.ProcessId);
            if (BrowserTabFocus.MatchesBrowserProcess(target.Browser, appId))
            {
                _ = Win32WindowManager.FocusWindow(window.Token);
                return null;
            }
        }
        return null;
    }

    private void RunBrowserCommand(string name)
    {
        if (_browser is null)
        {
            ((IActionHost)this).SetActionStatus("Flash Browser Extension needs the core, which did not start");
            return;
        }
        switch (name)
        {
            case "browser_settings":
                OpenSettingsWindow(new SettingsTarget(SettingsTarget.BrowserExtensionPage, "", SettingsFocus.Plugin));
                break;
            case "browser_copy_url":
                _ = _browser.CopyActiveTabUrl();
                break;
            case "browser_copy_markdown":
                _ = _browser.CopyActiveTabMarkdown();
                break;
            case "browser_ask_ai":
                OpenQuickAiWithContext("@browser");
                break;
            case "browser_install_host":
                _ = _browser.InstallHost();
                break;
            default:
                break;
        }
    }

    private sealed class BrowserDesktop(App app) : IBrowserExtensionHost
    {
        public void Copy(string text, Action<string?> done) => ((IActionPerformers)app).CopyText(text, done);

        public string? ResolveFlashBinPath() => CoreStart.ResolveCliHelper(AppContext.BaseDirectory);
    }
}
