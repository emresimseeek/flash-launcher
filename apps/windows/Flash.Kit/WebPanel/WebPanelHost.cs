using Flash.Core;

namespace Flash.Kit.WebPanel;

/// <summary>The core calls the web panel makes.</summary>
public interface IWebPanelCore
{
    /// <summary>Classifies an address: the panel, the OS, or refused.</summary>
    WebCheck WebCheck(string url);

    /// <summary>The panel's Ctrl+K actions for a page state.</summary>
    IReadOnlyList<RowAction> WebActions(WebState state);

    /// <summary>Records a visit, or only a new title for the address.</summary>
    void WebVisit(string url, string title, WebVisitFlags flags);
}

/// <summary>The web panel calls on the running core.</summary>
public sealed class CoreWebPanel(Core.Core core) : IWebPanelCore
{
    /// <inheritdoc />
    public WebCheck WebCheck(string url) => core.WebCheck(url);

    /// <inheritdoc />
    public IReadOnlyList<RowAction> WebActions(WebState state) => core.WebActions(state);

    /// <inheritdoc />
    public void WebVisit(string url, string title, WebVisitFlags flags) => core.WebVisit(url, title, flags);
}

/// <summary>How a navigation started.</summary>
public enum WebNavigationType
{
    /// <summary>The user followed a link.</summary>
    LinkActivated,
    /// <summary>A reload.</summary>
    Reload,
    /// <summary>Anything else (typed, scripted, redirected).</summary>
    Other,
}

/// <summary>A navigation or new-window request the page made.</summary>
/// <param name="Url">The address.</param>
/// <param name="IsMainFrame">Whether it replaces the page rather than a frame in it.</param>
/// <param name="IsDownload">Whether it would download a file.</param>
/// <param name="Type">How it started.</param>
public sealed record WebNavigationRequest(string Url, bool IsMainFrame, bool IsDownload, WebNavigationType Type);

/// <summary>Why a page failed to load.</summary>
public enum WebFailure
{
    /// <summary>Cancelled, by the user or by the panel's own policy: not shown.</summary>
    Cancelled,
    /// <summary>No network.</summary>
    Offline,
    /// <summary>Any other failure.</summary>
    Other,
}

/// <summary>The page's state as the web view reports it.</summary>
/// <param name="Title">The document title.</param>
/// <param name="Url">The current address.</param>
/// <param name="CanGoBack">Whether there is history behind.</param>
/// <param name="CanGoForward">Whether there is history ahead.</param>
/// <param name="IsLoading">Whether a load is running.</param>
public sealed record WebPageState(string Title, string Url, bool CanGoBack, bool CanGoForward, bool IsLoading);

/// <summary>The web view behind the panel; the app's is WebView2, tests use a fake.</summary>
public interface IWebPanelHost
{
    /// <summary>Loads an address the controller checked.</summary>
    void Load(string url);

    /// <summary>One step back in the page history.</summary>
    void GoBack();

    /// <summary>One step forward in the page history.</summary>
    void GoForward();

    /// <summary>Reloads the page.</summary>
    void Reload();

    /// <summary>Stops the running load.</summary>
    void StopLoading();

    /// <summary>The launcher hid with the page kept: mute it and let it sleep.</summary>
    void SuspendMediaAndDetach();

    /// <summary>The kept page shows again.</summary>
    void ResumeMedia();

    /// <summary>Sets the page zoom (1 is 100%).</summary>
    void SetPageZoom(double zoom);

    /// <summary>Lets go of the web view and its browser process.</summary>
    void Teardown();
}
