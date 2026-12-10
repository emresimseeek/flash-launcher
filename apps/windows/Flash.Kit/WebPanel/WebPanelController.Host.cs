using Flash.Core;

namespace Flash.Kit.WebPanel;

/// <summary>What the web view reports, and the policy answers the panel gives it.</summary>
public sealed partial class WebPanelController
{
    /// <summary>Whether a navigation may go ahead: downloads never, a page or a frame only where the core puts it in
    /// the panel; a <c>mailto:</c> link the user clicked goes to the system.</summary>
    public bool DecideNavigation(WebNavigationRequest request)
    {
        if (request.IsDownload)
        {
            Show(StatusWords.Download);
            return false;
        }
        if (!request.IsMainFrame)
        {
            return IsFrameAllowed(request.Url);
        }
        var checkedUrl = Check(request.Url);
        switch (checkedUrl?.Target)
        {
            case WebTarget.Panel:
                StatusMessage = null;
                _lastNavigation = request.Type;
                _isNavigationInFlight = true;
                _keepMs = deps.KeepOverrideMs ?? checkedUrl!.KeepMs;
                return true;
            case WebTarget.Os:
                if (request.Type == WebNavigationType.LinkActivated)
                {
                    OpenExternal?.Invoke(request.Url);
                }
                return false;
            default:
                Show(StatusWords.Refused);
                return false;
        }
    }

    /// <summary>The page asked for a new window: a page the panel may show loads in the panel instead. A popup no
    /// click asked for is dropped without a word, since the web view has no popup blocker of its own.</summary>
    public void DidRequestNewWindow(WebNavigationRequest request)
    {
        if (request.Type != WebNavigationType.LinkActivated)
        {
            return;
        }
        if (request.IsDownload)
        {
            Show(StatusWords.Download);
            return;
        }
        var checkedUrl = Check(request.Url);
        if (checkedUrl is { Target: WebTarget.Panel } && _host is { } host)
        {
            StatusMessage = null;
            _lastNavigation = WebNavigationType.Other;
            _isNavigationInFlight = true;
            _keepMs = deps.KeepOverrideMs ?? checkedUrl.KeepMs;
            host.Load(request.Url);
        }
        else if (checkedUrl is { Target: WebTarget.Os } && request.Type == WebNavigationType.LinkActivated)
        {
            OpenExternal?.Invoke(request.Url);
        }
        else
        {
            Show(StatusWords.Refused);
        }
    }

    /// <summary>The page asked the system to open an address in another app. The web view never does it itself; a
    /// <c>mailto:</c> link the user clicked goes to the system as it does from a page, anything else is dropped.</summary>
    public void DidRequestExternalApp(WebNavigationRequest request)
    {
        if (request.Type == WebNavigationType.LinkActivated && Check(request.Url) is { Target: WebTarget.Os })
        {
            OpenExternal?.Invoke(request.Url);
        }
    }

    // A frame is held to the same check as the page; the two empty documents a page builds frames from carry no
    // address of their own, and a refused frame is dropped quietly so an ad frame never covers the page's status.
    private bool IsFrameAllowed(string url) =>
        url is "about:blank" or "about:srcdoc" || Check(url) is { Target: WebTarget.Panel };

    /// <summary>A new document committed: re-checked, then recorded as a visit unless it was a reload.</summary>
    public void DidCommit(string url, string title)
    {
        _isNavigationInFlight = false;
        if (Check(url) is not { Target: WebTarget.Panel } checkedUrl)
        {
            _host?.StopLoading();
            IsLoading = false;
            Show(StatusWords.Refused);
            return;
        }
        CurrentUrl = url;
        HostLabel = checkedUrl.Host;
        IsNotSecure = checkedUrl.Flags.HasFlag(WebCheckFlags.NotSecure);
        if (title.Length > 0)
        {
            DisplayTitle = title;
        }
        if (_lastNavigation != WebNavigationType.Reload)
        {
            _lastRecordedTitle = title;
            Visit(url, title, WebVisitFlags.None);
        }
        else if (title.Length > 0)
        {
            _lastRecordedTitle = title;
        }
        _lastNavigation = WebNavigationType.Other;
        StateChanged?.Invoke();
    }

    /// <summary>A load failed; a cancelled one is not shown.</summary>
    public void DidFail(WebFailure failure)
    {
        _isNavigationInFlight = false;
        IsLoading = false;
        StatusMessage = failure switch
        {
            WebFailure.Cancelled => StatusMessage,
            WebFailure.Offline => StatusWords.Offline,
            _ => StatusWords.Failed,
        };
        StateChanged?.Invoke();
    }

    /// <summary>The browser process went away: the web view is let go and the panel says so.</summary>
    public void DidTerminate()
    {
        CancelTimers();
        _host?.Teardown();
        _host = null;
        _lifecycle = Lifecycle.Idle;
        _lastRecordedTitle = "";
        IsLoading = _isNavigationInFlight = false;
        PageZoom = DefaultZoom;
        StatusMessage = StatusWords.Terminated;
        Timing?.Invoke("web=freed");
        StateChanged?.Invoke();
    }

    /// <summary>The page's history, load or title changed. A same-document address change is a visit; a new
    /// title updates the visit's title only.</summary>
    public void DidUpdateState(WebPageState state)
    {
        var previousUrl = CurrentUrl;
        CanGoBack = state.CanGoBack;
        CanGoForward = state.CanGoForward;
        IsLoading = state.IsLoading;
        if (!_isNavigationInFlight && state.Url.Length > 0 && state.Url != previousUrl)
        {
            if (Check(state.Url) is { Target: WebTarget.Panel } checkedUrl)
            {
                CurrentUrl = state.Url;
                HostLabel = checkedUrl.Host;
                IsNotSecure = checkedUrl.Flags.HasFlag(WebCheckFlags.NotSecure);
                _lastRecordedTitle = state.Title;
                Visit(state.Url, state.Title, WebVisitFlags.None);
            }
            else
            {
                _host?.StopLoading();
                IsLoading = false;
                StatusMessage = StatusWords.Refused;
            }
        }
        if (state.Title.Length > 0)
        {
            DisplayTitle = state.Title;
            if (!_isNavigationInFlight && CurrentUrl.Length > 0 && state.Title != _lastRecordedTitle)
            {
                _lastRecordedTitle = state.Title;
                Visit(CurrentUrl, state.Title, WebVisitFlags.TitleOnly);
            }
        }
        StateChanged?.Invoke();
    }

    /// <summary>A launcher key pressed inside the page. Only a shown panel answers it: a message still in flight
    /// when the panel was hidden must not act on the launcher.</summary>
    public void DidPressPageKey(WebPageKey key)
    {
        if (IsShown)
        {
            PageKey?.Invoke(key);
        }
    }

    private void Show(string line)
    {
        StatusMessage = line;
        StateChanged?.Invoke();
    }
}
