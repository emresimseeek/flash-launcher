using Flash.App.Launcher;
using Flash.Kit.Actions;
using Flash.Kit.Launcher;
using Flash.Kit.Settings;
using Flash.Kit.Support;
using Flash.Kit.WebPanel;

namespace Flash.App;

/// <summary>The launcher's Mini Browser: made on its first page, with its profile under the app's data folder.</summary>
public partial class App
{
    private WebPanelController? _webPanel;

    // The core sends this only while its web panel feature is on; the launcher shows first when it was hidden, and
    // the picked row's title stands in until the page names itself, as on the Mac.
    void IActionHost.OpenWebPanel(string url, string initialTitle)
    {
        if (_quitting || WebPanel() is not { } web || _controller is null)
        {
            return;
        }
        HideActionsPanel();
        _ = web.Open(url, initialTitle);
        if (!_controller.IsVisible)
        {
            _controller.Show(ShowSource.Redirect);
        }
    }

    private WebPanelController? WebPanel()
    {
        if (_webPanel is not null || _core is null || _timers is null || _window is not { } window)
        {
            return _webPanel;
        }
        var profile = WebProfileFolder();
        WebPanelController? web = null;
        web = new WebPanelController(new WebPanelDeps(
            new CoreWebPanel(_core),
            () => new WebView2Host(web!, window.WebSlot, profile),
            _timers));
        // Hiding the launcher frees the web view, and these can be raised from inside one of its own events, which
        // must not close it; both run on the next turn instead.
        web.OpenExternal += url => LaterOnUi(window, () =>
        {
            ((IActionHost)this).HideForAction();
            _ = ShellOpen(url);
        });
        web.CopyUrl += url => ((IActionPerformers)this).CopyText(url, failure =>
            ((IActionHost)this).ShowPanelToast(failure ?? "Copied URL to clipboard", failure is not null));
        web.SaveAsQuicklink += (title, url) => LaterOnUi(window, () =>
        {
            ((IActionHost)this).HideForAction();
            OpenSettingsWindow(new SettingsTarget(SettingsTarget.QuicklinksPage, "", SettingsFocus.Quicklink)
            {
                Draft = new QuicklinkDraft(title, url, OpensInFlash: true),
            });
        });
        web.Timing += line => AppLog.Info(line);
        window.AttachWebPanel(web);
        _webPanel = web;
        return web;
    }

    private static void LaterOnUi(LauncherWindow window, Action work)
    {
        if (!window.DispatcherQueue.TryEnqueue(() => work()))
        {
            AppLog.Warn("web panel action not queued");
        }
    }

    // Only the web view's own data lives here, so the Settings clear may remove the whole folder.
    private string WebProfileFolder() => Path.Combine(_paths.Data, "web");

    private Task<bool> ClearWebsiteData() => WebView2Host.ClearWebsiteDataAsync(_webPanel?.Host, WebProfileFolder());

    private void DisposeWebPanel()
    {
        _webPanel?.Free();
        _webPanel = null;
    }
}
