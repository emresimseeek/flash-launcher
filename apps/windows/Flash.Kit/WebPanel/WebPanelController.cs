using System.Globalization;
using Flash.Core;
using Flash.Kit.Apps;

namespace Flash.Kit.WebPanel;

/// <summary>What the web panel needs.</summary>
/// <param name="Core">The core's web calls.</param>
/// <param name="HostFactory">Makes the web view; called on the turn after the panel frame is drawn.</param>
/// <param name="Timers">The keep-alive and deferred-load timers.</param>
/// <param name="KeepOverrideMs">A keep time that wins over the core's, for tests and diagnostics.</param>
public sealed record WebPanelDeps(IWebPanelCore Core, Func<IWebPanelHost> HostFactory, IUiTimers Timers, uint? KeepOverrideMs = null);

/// <summary>
/// The launcher's web panel, as on the Mac: its lifecycle (shown, kept while hidden, freed), the navigation policy
/// the core decides, visit reporting, zoom, and the Ctrl+K actions. The web view sits behind <see cref="IWebPanelHost"/>.
/// </summary>
public sealed partial class WebPanelController(WebPanelDeps deps)
{
    /// <summary>The status lines the panel shows.</summary>
    public static class StatusWords
    {
        /// <summary>An address the panel will not load.</summary>
        public const string Refused = "Flash opens only web pages here. Ctrl+Enter opens it in your browser.";

        /// <summary>A download the panel will not start.</summary>
        public const string Download = "Flash does not download files. Ctrl+Enter opens it in your browser.";

        /// <summary>A load that failed.</summary>
        public const string Failed = "This page could not be opened.";

        /// <summary>No network.</summary>
        public const string Offline = "You're offline.";

        /// <summary>The browser process went away.</summary>
        public const string Terminated = "This page stopped working.";
    }

    /// <summary>The zoom the panel starts at.</summary>
    public const double DefaultZoom = 1.0;

    /// <summary>The smallest zoom.</summary>
    public const double MinZoom = 0.5;

    /// <summary>The largest zoom.</summary>
    public const double MaxZoom = 2.0;

    /// <summary>One zoom step.</summary>
    public const double ZoomStep = 0.1;

    private enum Lifecycle
    {
        Idle,
        Shown,
        Kept,
    }

    private Lifecycle _lifecycle = Lifecycle.Idle;
    private IWebPanelHost? _host;
    private IDisposable? _keepWork;
    private IDisposable? _deferredLoad;
    private uint _keepMs;
    private WebNavigationType _lastNavigation = WebNavigationType.Other;
    private bool _isNavigationInFlight;
    private string _lastRecordedTitle = "";

    /// <summary>A page or link the system opens (Ctrl+Enter, a <c>mailto:</c> link).</summary>
    public event Action<string>? OpenExternal;

    /// <summary>Copy URL.</summary>
    public event Action<string>? CopyUrl;

    /// <summary>Save as Quicklink: the page's title and address.</summary>
    public event Action<string, string>? SaveAsQuicklink;

    /// <summary>Anything the chrome shows changed.</summary>
    public event Action? StateChanged;

    /// <summary>A kept page was freed while the launcher was hidden.</summary>
    public event Action? FreedWhileHidden;

    /// <summary>Esc, Ctrl+K, Ctrl+L or Ctrl+R pressed while the page had the keys.</summary>
    public event Action<WebPageKey>? PageKey;

    /// <summary>A timing line (never an address).</summary>
    public event Action<string>? Timing;

    /// <summary>The page's address.</summary>
    public string CurrentUrl { get; private set; } = "";

    /// <summary>The title the chrome shows.</summary>
    public string DisplayTitle { get; private set; } = "";

    /// <summary>The host the pill shows.</summary>
    public string HostLabel { get; private set; } = "";

    /// <summary>Plain http on a local host.</summary>
    public bool IsNotSecure { get; private set; }

    /// <summary>History behind.</summary>
    public bool CanGoBack { get; private set; }

    /// <summary>History ahead.</summary>
    public bool CanGoForward { get; private set; }

    /// <summary>A load is running.</summary>
    public bool IsLoading { get; private set; }

    /// <summary>The page zoom.</summary>
    public double PageZoom { get; private set; } = DefaultZoom;

    /// <summary>The status line, or null.</summary>
    public string? StatusMessage { get; private set; }

    /// <summary>The panel is up.</summary>
    public bool IsShown => _lifecycle == Lifecycle.Shown;

    /// <summary>The launcher is hidden and the page is kept.</summary>
    public bool IsKept => _lifecycle == Lifecycle.Kept;

    /// <summary>The panel draws: up, or showing why a page is gone or refused.</summary>
    public bool HasPresentation => IsShown || StatusMessage is StatusWords.Terminated or StatusWords.Refused;

    /// <summary>Whether the web view exists.</summary>
    public bool HasHost => _host is not null;

    /// <summary>The web view, once made.</summary>
    public IWebPanelHost? Host => _host;

    /// <summary>The page state the core's actions depend on.</summary>
    public WebState State =>
        (CanGoBack ? WebState.CanGoBack : WebState.None)
        | (CanGoForward ? WebState.CanGoForward : WebState.None)
        | (IsLoading ? WebState.Loading : WebState.None);

    /// <summary>Opens <paramref name="url"/> after the core's check; the frame draws now and the web view
    /// starts on the next turn. False when the address is refused.</summary>
    public bool Open(string url, string initialTitle = "")
    {
        if (Check(url) is not { Target: WebTarget.Panel } checkedUrl)
        {
            Free();
            CurrentUrl = url;
            DisplayTitle = initialTitle;
            StatusMessage = StatusWords.Refused;
            StateChanged?.Invoke();
            return false;
        }
        if (_lifecycle == Lifecycle.Kept && _host is { } kept && url == CurrentUrl)
        {
            CancelTimers();
            _lifecycle = Lifecycle.Shown;
            _keepMs = deps.KeepOverrideMs ?? checkedUrl.KeepMs;
            StatusMessage = null;
            kept.ResumeMedia();
            StateChanged?.Invoke();
            return true;
        }
        CancelTimers();
        _host?.Teardown();
        _host = null;
        _lifecycle = Lifecycle.Shown;
        CurrentUrl = url;
        DisplayTitle = initialTitle.Length == 0 ? checkedUrl.Host : initialTitle;
        _lastRecordedTitle = "";
        PageZoom = DefaultZoom;
        Accept(checkedUrl);
        CanGoBack = CanGoForward = false;
        IsLoading = true;
        StatusMessage = null;
        _isNavigationInFlight = true;
        _lastNavigation = WebNavigationType.Other;
        StateChanged?.Invoke();
        _deferredLoad = deps.Timers.Once(TimeSpan.Zero, () =>
        {
            _deferredLoad = null;
            if (_lifecycle != Lifecycle.Shown)
            {
                return;
            }
            var host = deps.HostFactory();
            // A web view whose start failed at once has already said so; keeping it would leave a dead page up.
            if (_lifecycle != Lifecycle.Shown)
            {
                host.Teardown();
                return;
            }
            _host = host;
            host.Load(url);
            StateChanged?.Invoke();
        });
        return true;
    }

    /// <summary>The launcher hid: the page is kept for the core's keep time, or freed now.</summary>
    public void OnHide()
    {
        if (_lifecycle != Lifecycle.Shown)
        {
            return;
        }
        _deferredLoad?.Dispose();
        _deferredLoad = null;
        if (_host is not { } host || _keepMs == 0)
        {
            Free();
            return;
        }
        host.SuspendMediaAndDetach();
        _lifecycle = Lifecycle.Kept;
        Timing?.Invoke("web=kept");
        _keepWork?.Dispose();
        _keepWork = deps.Timers.Once(TimeSpan.FromMilliseconds(_keepMs), () =>
        {
            _keepWork = null;
            var wasKept = _lifecycle == Lifecycle.Kept;
            Free();
            if (wasKept)
            {
                FreedWhileHidden?.Invoke();
            }
        });
        StateChanged?.Invoke();
    }

    /// <summary>The launcher shows again; true when a kept page came back.</summary>
    public bool OnShow()
    {
        if (_lifecycle != Lifecycle.Kept || _host is not { } host)
        {
            return false;
        }
        _keepWork?.Dispose();
        _keepWork = null;
        _lifecycle = Lifecycle.Shown;
        host.ResumeMedia();
        StateChanged?.Invoke();
        return true;
    }

    /// <summary>Esc back to the list: frees the page now.</summary>
    public void Close() => Free();

    /// <summary>Frees the web view and clears every piece of page state.</summary>
    public void Free()
    {
        var hadPanel = _lifecycle != Lifecycle.Idle || _host is not null || StatusMessage is not null;
        CancelTimers();
        _host?.Teardown();
        _host = null;
        _lifecycle = Lifecycle.Idle;
        _lastNavigation = WebNavigationType.Other;
        CurrentUrl = DisplayTitle = HostLabel = _lastRecordedTitle = "";
        IsNotSecure = CanGoBack = CanGoForward = IsLoading = _isNavigationInFlight = false;
        PageZoom = DefaultZoom;
        StatusMessage = null;
        if (hadPanel)
        {
            Timing?.Invoke("web=freed");
            StateChanged?.Invoke();
        }
    }

    /// <summary>The core's actions for the page state, in Ctrl+K order.</summary>
    public IReadOnlyList<RowAction> Actions()
    {
        try
        {
            return deps.Core.WebActions(State);
        }
        catch (FlashException)
        {
            return [];
        }
    }

    /// <summary>Runs one of the panel's actions.</summary>
    public void Perform(RowActionKind kind)
    {
        switch (kind)
        {
            case RowActionKind.WebBack when CanGoBack:
                _host?.GoBack();
                break;
            case RowActionKind.WebForward when CanGoForward:
                _host?.GoForward();
                break;
            case RowActionKind.WebReload when IsLoading:
                _host?.StopLoading();
                break;
            case RowActionKind.WebReload:
                _lastNavigation = WebNavigationType.Reload;
                _isNavigationInFlight = true;
                _host?.Reload();
                break;
            case RowActionKind.OpenInBrowser when CurrentUrl.Length > 0:
                OpenExternal?.Invoke(CurrentUrl);
                break;
            case RowActionKind.CopyUrl when IsShown && CurrentUrl.Length > 0:
                CopyUrl?.Invoke(CurrentUrl);
                break;
            case RowActionKind.SaveAsQuicklink when IsShown && CurrentUrl.Length > 0:
                SaveAsQuicklink?.Invoke(DisplayTitle, CurrentUrl);
                break;
            default:
                break;
        }
    }

    /// <summary>Loads typed address-bar input in the panel; false when it is refused or empty.</summary>
    public bool Navigate(string input)
    {
        var normalized = NormalizeAddressInput(input);
        if (normalized.Length == 0)
        {
            return false;
        }
        if (Check(normalized) is not { Target: WebTarget.Panel } checkedUrl)
        {
            StatusMessage = StatusWords.Refused;
            StateChanged?.Invoke();
            return false;
        }
        if (_lifecycle != Lifecycle.Shown || _host is not { } host)
        {
            return Open(normalized);
        }
        StatusMessage = null;
        if (normalized != CurrentUrl)
        {
            ResetZoom(host);
        }
        CurrentUrl = normalized;
        Accept(checkedUrl);
        _lastNavigation = WebNavigationType.Other;
        _isNavigationInFlight = true;
        IsLoading = true;
        host.Load(normalized);
        StateChanged?.Invoke();
        return true;
    }

    /// <summary>Address-bar input as an address: web addresses kept, a local host over http, a bare domain over
    /// https, anything else a web search.</summary>
    public static string NormalizeAddressInput(string raw)
    {
        var trimmed = raw.Trim();
        if (trimmed.Length == 0)
        {
            return "";
        }
        if (trimmed.StartsWith("https://", StringComparison.OrdinalIgnoreCase) || trimmed.StartsWith("http://", StringComparison.OrdinalIgnoreCase))
        {
            return trimmed;
        }
        if (trimmed.StartsWith("localhost", StringComparison.OrdinalIgnoreCase) || trimmed.StartsWith("127.0.0.1", StringComparison.Ordinal))
        {
            return "http://" + trimmed;
        }
        if (!trimmed.Any(char.IsWhiteSpace) && trimmed.Contains('.', StringComparison.Ordinal) && !trimmed.StartsWith('.') && !trimmed.EndsWith('.'))
        {
            return "https://" + trimmed;
        }
        return "https://www.google.com/search?q=" + Uri.EscapeDataString(trimmed);
    }

    /// <summary>One zoom step in.</summary>
    public void ZoomIn() => ApplyZoom(PageZoom + ZoomStep);

    /// <summary>One zoom step out.</summary>
    public void ZoomOut() => ApplyZoom(PageZoom - ZoomStep);

    /// <summary>Back to 100%.</summary>
    public void ZoomReset() => ApplyZoom(DefaultZoom);

    /// <summary>The zoom as a percentage, for the chrome.</summary>
    public string ZoomLabel => string.Create(CultureInfo.InvariantCulture, $"{Math.Round(PageZoom * 100)}%");

    /// <summary>
    /// The footer's key hint while a page is shown, with the zoom when it is not 100%, as the Mac footer's leading
    /// line; empty otherwise.
    /// </summary>
    public string KeyHint => CurrentUrl.Length == 0 || !IsShown
        ? ""
        : "Ctrl+L Address  ·  Ctrl+[ Ctrl+] History  ·  Ctrl+R Reload  ·  Ctrl+± Zoom"
            + (Math.Abs(PageZoom - DefaultZoom) < 0.005 ? "" : "  ·  " + ZoomLabel);

    private void ApplyZoom(double next)
    {
        var rounded = Math.Round(Math.Clamp(next, MinZoom, MaxZoom), 2);
        if (Math.Abs(rounded - PageZoom) < 0.01)
        {
            return;
        }
        PageZoom = rounded;
        _host?.SetPageZoom(rounded);
        StateChanged?.Invoke();
    }

    // A typed address is a new page, so it starts at the default zoom as a freshly opened one does.
    private void ResetZoom(IWebPanelHost host)
    {
        if (Math.Abs(PageZoom - DefaultZoom) >= 0.01)
        {
            PageZoom = DefaultZoom;
            host.SetPageZoom(DefaultZoom);
        }
    }

    private WebCheck? Check(string url)
    {
        try
        {
            return deps.Core.WebCheck(url);
        }
        catch (FlashException)
        {
            return null;
        }
    }

    private void Accept(WebCheck checkedUrl)
    {
        HostLabel = checkedUrl.Host;
        IsNotSecure = checkedUrl.Flags.HasFlag(WebCheckFlags.NotSecure);
        _keepMs = deps.KeepOverrideMs ?? checkedUrl.KeepMs;
    }

    private void CancelTimers()
    {
        _keepWork?.Dispose();
        _keepWork = null;
        _deferredLoad?.Dispose();
        _deferredLoad = null;
    }

    private void Visit(string url, string title, WebVisitFlags flags)
    {
        try
        {
            deps.Core.WebVisit(url, title, flags);
        }
        catch (FlashException)
        {
            Timing?.Invoke("web visit not recorded");
        }
    }
}
