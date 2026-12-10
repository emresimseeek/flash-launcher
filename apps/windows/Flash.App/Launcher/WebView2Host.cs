using System.Globalization;
using Flash.Kit.Support;
using Flash.Kit.WebPanel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.Web.WebView2.Core;

namespace Flash.App.Launcher;

/// <summary>
/// The web panel's web view: a WinUI WebView2 in Flash's own profile folder, with no host objects, no dev
/// tools, no autofill, no default dialogs or context menus, no printing, and every permission, sign-in prompt,
/// download, frame, new window and external app refused or routed through <see cref="WebPanelController"/>. The
/// policy itself lives in the controller.
/// </summary>
internal sealed class WebView2Host : IWebPanelHost
{
    private static Task<CoreWebView2Environment>? _environment;
    private static readonly TimeSpan _browserExitWait = TimeSpan.FromSeconds(3);
    private readonly WebPanelController _panel;
    private readonly Border _slot;
    private readonly WebView2 _view = new();
    // Only the key script knows it, so a page posting the same words itself is ignored.
    private readonly string _keySecret = WebPanelKeys.NewSecret();
    private CoreWebView2? _core;
    private string? _pendingUrl;
    private double _zoom = WebPanelController.DefaultZoom;
    private bool _isLoading;
    private bool _isTornDown;
    private int _hideTurn;

    public WebView2Host(WebPanelController panel, Border slot, string profileFolder)
    {
        _panel = panel;
        _slot = slot;
        _slot.Child = _view;
        _ = StartAsync(profileFolder);
    }

    // An unpackaged app sets its own user data folder; one environment serves every panel of the process.
    private async Task StartAsync(string profileFolder)
    {
        CoreWebView2? started;
        try
        {
            _environment ??= CoreWebView2Environment.CreateWithOptionsAsync(null, profileFolder, new CoreWebView2EnvironmentOptions()).AsTask();
            await _view.EnsureCoreWebView2Async(await _environment);
            started = _view.CoreWebView2;
            if (started is not null && !_isTornDown)
            {
                // Before the first page so no document starts without them; they reach every frame too.
                _ = await started.AddScriptToExecuteOnDocumentCreatedAsync(NoPrintScript);
                _ = await started.AddScriptToExecuteOnDocumentCreatedAsync(WebPanelKeys.ScriptFor(_keySecret));
            }
        }
        catch (Exception ex)
        {
            // A missing runtime, a folder it may not write and a failed browser start each throw their own type;
            // any of them leaves no web view, so every one ends the page instead of leaving it loading.
            AppLog.Warn($"web view not started type={ex.GetType().Name} hr=0x{ex.HResult:X8}");
            FailStart();
            return;
        }
        if (_isTornDown)
        {
            _view.Close();
            return;
        }
        if (started is null)
        {
            // The control can finish its start without a web view (it was closed or lost its window meanwhile).
            AppLog.Warn("web view not started core=none");
            FailStart();
            return;
        }
        _core = started;
        Configure(_core.Settings);
        Hook(_core);
        if (_pendingUrl is { } url)
        {
            _pendingUrl = null;
            _core.Navigate(url);
        }
    }

    // A failed environment stays failed; the next panel builds a fresh one instead of awaiting this one.
    private void FailStart()
    {
        _environment = null;
        Terminate();
    }

    // Printing would open the browser's own dialog over the launcher; the Mac panel has no print either.
    private const string NoPrintScript = "window.print = function () {};";

    // Told on the next turn, never from inside a web view call: the controller tears this host down and must not
    // do it while the host is still being made or is inside one of its own events.
    private void Terminate()
    {
        if (_isTornDown)
        {
            return;
        }
        if (!_view.DispatcherQueue.TryEnqueue(() =>
        {
            if (!_isTornDown)
            {
                _panel.DidTerminate();
            }
        }))
        {
            AppLog.Warn("web view end not queued");
        }
    }

    private static void Configure(CoreWebView2Settings settings)
    {
        settings.AreDevToolsEnabled = false;
        settings.AreDefaultScriptDialogsEnabled = false;
        settings.AreHostObjectsAllowed = false;
        // The one message channel: WinUI's WebView2 hands the launcher no key pressed inside the page, so the key
        // script posts its few launcher keys here. The host takes nothing else from a page.
        settings.IsWebMessageEnabled = true;
        settings.IsStatusBarEnabled = false;
        settings.IsGeneralAutofillEnabled = false;
        settings.IsPasswordAutosaveEnabled = false;
        settings.IsZoomControlEnabled = false;
        settings.IsBuiltInErrorPageEnabled = true;
        settings.AreDefaultContextMenusEnabled = false;
        // The browser's own keys (print, find, its reload) would act behind the launcher's back.
        settings.AreBrowserAcceleratorKeysEnabled = false;
    }

    private void Hook(CoreWebView2 core)
    {
        core.NavigationStarting += OnNavigationStarting;
        core.FrameNavigationStarting += OnFrameNavigationStarting;
        core.LaunchingExternalUriScheme += OnLaunchingExternalUriScheme;
        core.BasicAuthenticationRequested += OnBasicAuthenticationRequested;
        core.NewWindowRequested += OnNewWindowRequested;
        core.DownloadStarting += OnDownloadStarting;
        core.PermissionRequested += OnPermissionRequested;
        core.ScriptDialogOpening += OnScriptDialogOpening;
        core.SourceChanged += OnSourceChanged;
        core.HistoryChanged += OnPageChanged;
        core.DocumentTitleChanged += OnPageChanged;
        core.NavigationCompleted += OnNavigationCompleted;
        core.ProcessFailed += OnProcessFailed;
        core.WebMessageReceived += OnWebMessageReceived;
    }

    private void Unhook(CoreWebView2 core)
    {
        core.NavigationStarting -= OnNavigationStarting;
        core.FrameNavigationStarting -= OnFrameNavigationStarting;
        core.LaunchingExternalUriScheme -= OnLaunchingExternalUriScheme;
        core.BasicAuthenticationRequested -= OnBasicAuthenticationRequested;
        core.NewWindowRequested -= OnNewWindowRequested;
        core.DownloadStarting -= OnDownloadStarting;
        core.PermissionRequested -= OnPermissionRequested;
        core.ScriptDialogOpening -= OnScriptDialogOpening;
        core.SourceChanged -= OnSourceChanged;
        core.HistoryChanged -= OnPageChanged;
        core.DocumentTitleChanged -= OnPageChanged;
        core.NavigationCompleted -= OnNavigationCompleted;
        core.ProcessFailed -= OnProcessFailed;
        core.WebMessageReceived -= OnWebMessageReceived;
    }

    private static WebNavigationType TypeOf(bool isUserInitiated) =>
        isUserInitiated ? WebNavigationType.LinkActivated : WebNavigationType.Other;

    private void OnNavigationStarting(CoreWebView2 sender, CoreWebView2NavigationStartingEventArgs args)
    {
        var allowed = _panel.DecideNavigation(new WebNavigationRequest(args.Uri, IsMainFrame: true, IsDownload: false, TypeOf(args.IsUserInitiated)));
        args.Cancel = !allowed;
        if (allowed)
        {
            _isLoading = true;
            Report();
        }
    }

    private void OnFrameNavigationStarting(CoreWebView2 sender, CoreWebView2NavigationStartingEventArgs args) =>
        args.Cancel = !_panel.DecideNavigation(new WebNavigationRequest(args.Uri, IsMainFrame: false, IsDownload: false, TypeOf(args.IsUserInitiated)));

    // The web view never starts another app itself; the controller hands a clicked mail link to the system.
    private void OnLaunchingExternalUriScheme(CoreWebView2 sender, CoreWebView2LaunchingExternalUriSchemeEventArgs args)
    {
        args.Cancel = true;
        _panel.DidRequestExternalApp(new WebNavigationRequest(args.Uri, IsMainFrame: true, IsDownload: false, TypeOf(args.IsUserInitiated)));
    }

    // A sign-in box from the page would sit over the launcher and could ask for any account's password.
    private static void OnBasicAuthenticationRequested(CoreWebView2 sender, CoreWebView2BasicAuthenticationRequestedEventArgs args) =>
        args.Cancel = true;

    // No second window ever opens; a page the panel may show replaces the current one. The web view has no popup
    // blocker, so a popup no click asked for is dropped here.
    private void OnNewWindowRequested(CoreWebView2 sender, CoreWebView2NewWindowRequestedEventArgs args)
    {
        args.Handled = true;
        if (!args.IsUserInitiated)
        {
            return;
        }
        _panel.DidRequestNewWindow(new WebNavigationRequest(args.Uri, IsMainFrame: true, IsDownload: false, TypeOf(args.IsUserInitiated)));
    }

    private void OnDownloadStarting(CoreWebView2 sender, CoreWebView2DownloadStartingEventArgs args)
    {
        args.Cancel = true;
        args.Handled = true;
        _ = _panel.DecideNavigation(new WebNavigationRequest(sender.Source, IsMainFrame: true, IsDownload: true, WebNavigationType.Other));
    }

    private static void OnPermissionRequested(CoreWebView2 sender, CoreWebView2PermissionRequestedEventArgs args) =>
        args.State = CoreWebView2PermissionState.Deny;

    // With the default dialogs off, a dialog the handler does not accept is dismissed.
    private static void OnScriptDialogOpening(CoreWebView2 sender, CoreWebView2ScriptDialogOpeningEventArgs args)
    {
    }

    private void OnSourceChanged(CoreWebView2 sender, CoreWebView2SourceChangedEventArgs args)
    {
        if (args.IsNewDocument)
        {
            _panel.DidCommit(sender.Source, sender.DocumentTitle);
        }
        else
        {
            Report();
        }
    }

    private void OnPageChanged(CoreWebView2 sender, object args) => Report();

    private void OnNavigationCompleted(CoreWebView2 sender, CoreWebView2NavigationCompletedEventArgs args)
    {
        _isLoading = false;
        if (!args.IsSuccess)
        {
            _panel.DidFail(args.WebErrorStatus switch
            {
                CoreWebView2WebErrorStatus.OperationCanceled or CoreWebView2WebErrorStatus.ConnectionAborted => WebFailure.Cancelled,
                CoreWebView2WebErrorStatus.Disconnected => WebFailure.Offline,
                _ => WebFailure.Other,
            });
        }
        else if (Math.Abs(_zoom - WebPanelController.DefaultZoom) > double.Epsilon)
        {
            ApplyZoom();
        }
        Report();
    }

    private void OnProcessFailed(CoreWebView2 sender, CoreWebView2ProcessFailedEventArgs args)
    {
        if (args.ProcessFailedKind == CoreWebView2ProcessFailedKind.BrowserProcessExited)
        {
            // The browser process belonged to the shared environment, so the next panel starts a new one.
            _environment = null;
        }
        if (args.ProcessFailedKind is CoreWebView2ProcessFailedKind.BrowserProcessExited or CoreWebView2ProcessFailedKind.RenderProcessExited)
        {
            Terminate();
        }
    }

    // A message counts only with this host's secret, which page code cannot read, and the script posts only for
    // real key presses in the top document. The key can hide the launcher and free this web view, so it acts on the next turn, never inside
    // the web view's own event.
    private void OnWebMessageReceived(CoreWebView2 sender, CoreWebView2WebMessageReceivedEventArgs args)
    {
        if (WebPanelKeys.Parse(args.WebMessageAsJson, _keySecret) is not { } key)
        {
            return;
        }
        if (!_view.DispatcherQueue.TryEnqueue(() =>
        {
            if (!_isTornDown)
            {
                _panel.DidPressPageKey(key);
            }
        }))
        {
            AppLog.Warn("web page key not queued");
        }
    }

    private void Report()
    {
        if (_core is { } core)
        {
            _panel.DidUpdateState(new WebPageState(core.DocumentTitle, core.Source, core.CanGoBack, core.CanGoForward, _isLoading));
        }
    }

    /// <inheritdoc />
    public void Load(string url)
    {
        if (_core is { } core)
        {
            core.Navigate(url);
        }
        else
        {
            _pendingUrl = url;
        }
    }

    /// <inheritdoc />
    public void GoBack() => _core?.GoBack();

    /// <inheritdoc />
    public void GoForward() => _core?.GoForward();

    /// <inheritdoc />
    public void Reload() => _core?.Reload();

    /// <inheritdoc />
    public void StopLoading()
    {
        _core?.Stop();
        _isLoading = false;
    }

    /// <inheritdoc />
    public void SuspendMediaAndDetach()
    {
        if (_core is not { } core)
        {
            return;
        }
        core.IsMuted = true;
        // Suspending needs the control hidden; it pauses the page's scripts and media until it shows again.
        _view.Visibility = Visibility.Collapsed;
        _ = SuspendAsync(core, ++_hideTurn);
    }

    // WinUI tells the web view it is hidden only a moment after the control collapses, and suspending a web view
    // that still counts as visible fails; the suspend waits past that delay.
    private static readonly TimeSpan _suspendWait = TimeSpan.FromMilliseconds(300);

    private async Task SuspendAsync(CoreWebView2 core, int hideTurn)
    {
        await Task.Delay(_suspendWait);
        // A show, a later hide or the end of the page in the meantime makes this suspend stale.
        if (_isTornDown || hideTurn != _hideTurn || !ReferenceEquals(_core, core) || _view.Visibility != Visibility.Collapsed)
        {
            return;
        }
        try
        {
            _ = await core.TrySuspendAsync();
        }
        catch (Exception ex) when (ex is System.Runtime.InteropServices.COMException or InvalidOperationException)
        {
            AppLog.Info($"web view not suspended hr=0x{ex.HResult:X8}");
        }
    }

    /// <inheritdoc />
    public void ResumeMedia()
    {
        _hideTurn++;
        _view.Visibility = Visibility.Visible;
        if (_core is { } core)
        {
            core.Resume();
            core.IsMuted = false;
        }
    }

    // WinUI's WebView2 has no zoom factor of its own, so the page's root element is zoomed instead.
    /// <inheritdoc />
    public void SetPageZoom(double zoom)
    {
        _zoom = zoom;
        ApplyZoom();
    }

    private void ApplyZoom()
    {
        var value = _zoom.ToString("0.##", CultureInfo.InvariantCulture);
        _ = _core?.ExecuteScriptAsync($"document.documentElement.style.zoom='{value}'");
    }

    /// <summary>
    /// Clears the panel's cookies, caches and site data: through the live page's profile while one is up, else by
    /// removing the profile folder, which the next page builds again. False when the folder is still held after
    /// the browser process had its time to end.
    /// </summary>
    public static async Task<bool> ClearWebsiteDataAsync(IWebPanelHost? live, string profileFolder)
    {
        try
        {
            if (live is WebView2Host { _core: { } core })
            {
                await core.Profile.ClearBrowsingDataAsync();
                return true;
            }
        }
        catch (System.Runtime.InteropServices.COMException ex)
        {
            AppLog.Warn($"website data not cleared hr=0x{ex.HResult:X8}");
            return false;
        }
        if (!TryDeleteProfile(profileFolder))
        {
            await WaitForBrowserExitAsync();
            if (!TryDeleteProfile(profileFolder))
            {
                return false;
            }
        }
        _environment = null;
        return true;
    }

    // The browser process can outlive the last web view for a moment and still hold the folder's files; the folder
    // is removed only after it ended, or after a short wait when its end was missed.
    private static async Task WaitForBrowserExitAsync()
    {
        if (_environment is not { IsCompletedSuccessfully: true } started)
        {
            return;
        }
        var environment = started.Result;
        var exited = new TaskCompletionSource();
        void OnExited(CoreWebView2Environment sender, CoreWebView2BrowserProcessExitedEventArgs args) => exited.TrySetResult();
        environment.BrowserProcessExited += OnExited;
        try
        {
            _ = await Task.WhenAny(exited.Task, Task.Delay(_browserExitWait));
        }
        finally
        {
            environment.BrowserProcessExited -= OnExited;
        }
    }

    private static bool TryDeleteProfile(string profileFolder)
    {
        try
        {
            if (Directory.Exists(profileFolder))
            {
                Directory.Delete(profileFolder, recursive: true);
            }
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Info($"web profile still held type={ex.GetType().Name}");
            return false;
        }
    }

    /// <inheritdoc />
    public void Teardown()
    {
        _isTornDown = true;
        if (_core is { } core)
        {
            Unhook(core);
        }
        _core = null;
        if (ReferenceEquals(_slot.Child, _view))
        {
            _slot.Child = null;
        }
        _view.Close();
    }
}
