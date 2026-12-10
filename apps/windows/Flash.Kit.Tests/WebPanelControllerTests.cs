using Flash.Core;
using Flash.Kit.WebPanel;

namespace Flash.Kit.Tests;

public sealed class WebPanelControllerTests
{
    // The core's check stands in by scheme: https pages and http on localhost load in the panel, mailto goes
    // to the system, everything else is refused. No address ever leaves this process.
    private sealed class FakeWebCore : IWebPanelCore
    {
        public uint KeepMs { get; set; } = 60_000;

        public List<string> Visits { get; } = [];

        public WebState? AskedState { get; private set; }

        public WebCheck WebCheck(string url)
        {
            if (Uri.TryCreate(url, UriKind.Absolute, out var uri))
            {
                if (uri.Scheme == "https")
                {
                    return new WebCheck(WebTarget.Panel, WebCheckFlags.None, uri.Host, KeepMs);
                }
                if (uri.Scheme == "http" && uri.Host == "localhost")
                {
                    return new WebCheck(WebTarget.Panel, WebCheckFlags.NotSecure, uri.Host, KeepMs);
                }
                if (uri.Scheme == "mailto")
                {
                    return new WebCheck(WebTarget.Os, WebCheckFlags.None, "", 0);
                }
            }
            return new WebCheck(WebTarget.Refused, WebCheckFlags.None, "", 0);
        }

        public IReadOnlyList<RowAction> WebActions(WebState state)
        {
            AskedState = state;
            return [new RowAction(RowActionKind.OpenInBrowser, Pick.Alternate, null, "Open in Browser", "", false)];
        }

        public void WebVisit(string url, string title, WebVisitFlags flags) => Visits.Add($"{flags} {url} {title}");
    }

    private sealed class FakeHost : IWebPanelHost
    {
        public List<string> Calls { get; } = [];

        public void Load(string url) => Calls.Add($"load {url}");

        public void GoBack() => Calls.Add("back");

        public void GoForward() => Calls.Add("forward");

        public void Reload() => Calls.Add("reload");

        public void StopLoading() => Calls.Add("stop");

        public void SuspendMediaAndDetach() => Calls.Add("suspend");

        public void ResumeMedia() => Calls.Add("resume");

        public void SetPageZoom(double zoom) => Calls.Add("zoom " + zoom.ToString("0.00", System.Globalization.CultureInfo.InvariantCulture));

        public void Teardown() => Calls.Add("teardown");
    }

    private readonly FakeWebCore _core = new();
    private readonly FakeTimers _timers = new();
    private readonly List<FakeHost> _hosts = [];
    private readonly List<string> _external = [];

    private WebPanelController Panel()
    {
        var panel = new WebPanelController(new WebPanelDeps(_core, () =>
        {
            var host = new FakeHost();
            _hosts.Add(host);
            return host;
        }, _timers));
        panel.OpenExternal += _external.Add;
        return panel;
    }

    private static WebNavigationRequest Link(string url) => new(url, IsMainFrame: true, IsDownload: false, WebNavigationType.LinkActivated);

    [Theory]
    [InlineData("https://example.com/a", "https://example.com/a")]
    [InlineData("HTTP://Example.com", "HTTP://Example.com")]
    [InlineData("localhost:3000", "http://localhost:3000")]
    [InlineData("127.0.0.1:8080/x", "http://127.0.0.1:8080/x")]
    [InlineData("example.com", "https://example.com")]
    [InlineData("  example.com/path  ", "https://example.com/path")]
    [InlineData(".hidden", "https://www.google.com/search?q=.hidden")]
    [InlineData("trailing.", "https://www.google.com/search?q=trailing.")]
    [InlineData("rust lang & more", "https://www.google.com/search?q=rust%20lang%20%26%20more")]
    [InlineData("   ", "")]
    public void AddressInputBecomesAnAddressOrASearch(string raw, string expected) =>
        Assert.Equal(expected, WebPanelController.NormalizeAddressInput(raw));

    [Fact]
    public void OpenDrawsTheFrameNowAndStartsTheWebViewOnTheNextTurn()
    {
        var panel = Panel();
        Assert.True(panel.Open("https://example.com/"));
        Assert.True(panel.IsShown);
        Assert.Equal("example.com", panel.DisplayTitle);
        Assert.Equal("example.com", panel.HostLabel);
        Assert.True(panel.IsLoading);
        Assert.Empty(_hosts);
        _timers.FireAll();
        Assert.Equal(["load https://example.com/"], Assert.Single(_hosts).Calls);
    }

    [Fact]
    public void ARefusedAddressShowsWhyAndLoadsNothing()
    {
        var panel = Panel();
        Assert.False(panel.Open("file:///C:/secret.txt", "Secret"));
        Assert.Equal(WebPanelController.StatusWords.Refused, panel.StatusMessage);
        Assert.True(panel.HasPresentation);
        _timers.FireAll();
        Assert.Empty(_hosts);
    }

    [Fact]
    public void AHiddenPageIsKeptForTheCoresTimeThenFreed()
    {
        var panel = Panel();
        var freed = 0;
        panel.FreedWhileHidden += () => freed++;
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.OnHide();
        Assert.True(panel.IsKept);
        Assert.Equal(TimeSpan.FromMilliseconds(60_000), _timers.Live.Single().Delay);
        Assert.True(panel.OnShow());
        Assert.True(panel.IsShown);
        Assert.Empty(_timers.Live);
        panel.OnHide();
        _timers.FireAll();
        Assert.False(panel.HasHost);
        Assert.Equal(1, freed);
        Assert.Equal(["load https://example.com/", "suspend", "resume", "suspend", "teardown"], _hosts[0].Calls);
    }

    [Fact]
    public void AZeroKeepTimeFreesAtTheHide()
    {
        _core.KeepMs = 0;
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.OnHide();
        Assert.False(panel.IsKept);
        Assert.False(panel.HasHost);
        Assert.False(panel.OnShow());
    }

    [Fact]
    public void ReopeningTheKeptAddressResumesTheSamePage()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.OnHide();
        Assert.True(panel.Open("https://example.com/"));
        _timers.FireAll();
        Assert.Single(_hosts);
        Assert.Equal("resume", _hosts[0].Calls[^1]);
    }

    [Fact]
    public void ThePolicyRefusesDownloadsAndForeignPagesAndHandsMailLinksToTheSystem()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        Assert.False(panel.DecideNavigation(new WebNavigationRequest("https://example.com/f.zip", true, IsDownload: true, WebNavigationType.LinkActivated)));
        Assert.Equal(WebPanelController.StatusWords.Download, panel.StatusMessage);
        Assert.True(panel.DecideNavigation(new WebNavigationRequest("about:blank", IsMainFrame: false, false, WebNavigationType.Other)));
        Assert.True(panel.DecideNavigation(Link("https://example.org/")));
        Assert.Null(panel.StatusMessage);
        Assert.False(panel.DecideNavigation(Link("mailto:someone@example.com")));
        Assert.Equal(["mailto:someone@example.com"], _external);
        Assert.False(panel.DecideNavigation(new WebNavigationRequest("mailto:x@example.com", true, false, WebNavigationType.Other)));
        Assert.Single(_external);
        Assert.False(panel.DecideNavigation(Link("ftp://example.com/")));
        Assert.Equal(WebPanelController.StatusWords.Refused, panel.StatusMessage);
    }

    [Fact]
    public void ANewWindowLoadsInThePanelWhenTheCoreAllowsIt()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.DidRequestNewWindow(Link("https://example.org/popup"));
        Assert.Equal("load https://example.org/popup", _hosts[0].Calls[^1]);
        panel.DidRequestNewWindow(Link("javascript:alert(1)"));
        Assert.Equal(WebPanelController.StatusWords.Refused, panel.StatusMessage);
        Assert.Equal(2, _hosts[0].Calls.Count);
    }

    [Fact]
    public void APopupNoClickAskedForIsDroppedQuietly()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        var redraws = 0;
        panel.StateChanged += () => redraws++;
        panel.DidRequestNewWindow(new WebNavigationRequest("https://example.org/ad", true, false, WebNavigationType.Other));
        panel.DidRequestNewWindow(new WebNavigationRequest("mailto:x@example.com", true, false, WebNavigationType.Other));
        Assert.Equal(["load https://example.com/"], _hosts[0].Calls);
        Assert.Empty(_external);
        Assert.Null(panel.StatusMessage);
        Assert.Equal(0, redraws);
    }

    [Fact]
    public void FramesFollowThePagesCheckAndARefusedOneSaysNothing()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        static WebNavigationRequest Frame(string url) => new(url, IsMainFrame: false, false, WebNavigationType.Other);
        Assert.True(panel.DecideNavigation(Frame("about:blank")));
        Assert.True(panel.DecideNavigation(Frame("about:srcdoc")));
        Assert.True(panel.DecideNavigation(Frame("https://video.example.org/embed")));
        Assert.False(panel.DecideNavigation(Frame("http://ads.example.net/frame")));
        Assert.False(panel.DecideNavigation(Frame("javascript:alert(1)")));
        Assert.False(panel.DecideNavigation(Frame("mailto:x@example.com")));
        Assert.Null(panel.StatusMessage);
        Assert.Empty(_external);
    }

    [Fact]
    public void AnotherAppOpensOnlyForAMailLinkTheUserClicked()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.DidRequestExternalApp(new WebNavigationRequest("mailto:x@example.com", true, false, WebNavigationType.Other));
        panel.DidRequestExternalApp(Link("zoommtg://example.zoom.us/join"));
        panel.DidRequestExternalApp(Link("ms-settings:privacy"));
        Assert.Empty(_external);
        panel.DidRequestExternalApp(Link("mailto:x@example.com"));
        Assert.Equal(["mailto:x@example.com"], _external);
    }

    [Fact]
    public void AWebViewThatFailsAsItStartsIsLetGo()
    {
        WebPanelController? panel = null;
        var made = new List<FakeHost>();
        panel = new WebPanelController(new WebPanelDeps(_core, () =>
        {
            var host = new FakeHost();
            made.Add(host);
            panel!.DidTerminate();
            return host;
        }, _timers));
        panel.Open("https://example.com/");
        _timers.FireAll();
        Assert.False(panel.HasHost);
        Assert.False(panel.IsShown);
        Assert.Equal(WebPanelController.StatusWords.Terminated, panel.StatusMessage);
        Assert.Equal(["teardown"], Assert.Single(made).Calls);
    }

    [Fact]
    public void ANewAddressAndALostWebViewStartAtTheDefaultZoom()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.ZoomIn();
        Assert.True(panel.Navigate("https://example.com/"));
        Assert.Equal(1.1, panel.PageZoom, 2);
        Assert.True(panel.Navigate("example.org"));
        Assert.Equal(WebPanelController.DefaultZoom, panel.PageZoom);
        Assert.Contains("zoom 1.00", _hosts[0].Calls);
        panel.ZoomIn();
        panel.DidTerminate();
        Assert.Equal(WebPanelController.DefaultZoom, panel.PageZoom);
        panel.Open("https://example.net/");
        Assert.Equal(WebPanelController.DefaultZoom, panel.PageZoom);
    }

    [Fact]
    public void VisitsAreRecordedOncePerPageAndReloadsOnlyKeepTheTitle()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        Assert.True(panel.DecideNavigation(Link("https://example.com/")));
        panel.DidCommit("https://example.com/", "Example");
        Assert.Equal(["None https://example.com/ Example"], _core.Visits);
        Assert.Equal("Example", panel.DisplayTitle);
        panel.DidUpdateState(new WebPageState("Example", "https://example.com/", false, false, IsLoading: false));
        Assert.Single(_core.Visits);
        panel.Perform(RowActionKind.WebReload);
        panel.DidCommit("https://example.com/", "Example");
        Assert.Single(_core.Visits);
        panel.DidUpdateState(new WebPageState("Example 2", "https://example.com/", true, false, false));
        Assert.Equal("TitleOnly https://example.com/ Example 2", _core.Visits[^1]);
        panel.DidUpdateState(new WebPageState("Example 2", "https://example.com/#b", true, false, false));
        Assert.Equal("None https://example.com/#b Example 2", _core.Visits[^1]);
        Assert.Equal(3, _core.Visits.Count);
    }

    [Fact]
    public void ACommitThatLandsOnARefusedAddressStopsThePage()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.DidCommit("file:///C:/x", "");
        Assert.Equal("stop", _hosts[0].Calls[^1]);
        Assert.Equal(WebPanelController.StatusWords.Refused, panel.StatusMessage);
        Assert.Empty(_core.Visits);
    }

    [Theory]
    [InlineData(WebFailure.Cancelled, null)]
    [InlineData(WebFailure.Offline, WebPanelController.StatusWords.Offline)]
    [InlineData(WebFailure.Other, WebPanelController.StatusWords.Failed)]
    public void FailuresShowTheMacsLines(WebFailure failure, string? line)
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        panel.DidFail(failure);
        Assert.Equal(line, panel.StatusMessage);
        Assert.False(panel.IsLoading);
    }

    [Fact]
    public void ATerminatedPageLetsGoOfTheWebViewAndSaysSo()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.DidTerminate();
        Assert.False(panel.HasHost);
        Assert.False(panel.IsShown);
        Assert.True(panel.HasPresentation);
        Assert.Equal(WebPanelController.StatusWords.Terminated, panel.StatusMessage);
        Assert.Equal("teardown", _hosts[0].Calls[^1]);
    }

    [Fact]
    public void ZoomStepsAndClampsBetweenHalfAndDouble()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        for (var i = 0; i < 20; i++)
        {
            panel.ZoomIn();
        }
        Assert.Equal(2.0, panel.PageZoom);
        Assert.Equal("200%", panel.ZoomLabel);
        for (var i = 0; i < 30; i++)
        {
            panel.ZoomOut();
        }
        Assert.Equal(0.5, panel.PageZoom);
        panel.ZoomReset();
        Assert.Equal(1.0, panel.PageZoom);
        Assert.Equal("zoom 1.10", _hosts[0].Calls[1]);
        Assert.Equal("zoom 1.00", _hosts[0].Calls[^1]);
    }

    [Fact]
    public void TheFooterHintShowsWithAPageAndNamesAZoomThatIsNotTheDefault()
    {
        var panel = Panel();
        Assert.Equal("", panel.KeyHint);
        panel.Open("https://example.com/");
        _timers.FireAll();
        const string Keys = "Ctrl+L Address  ·  Ctrl+[ Ctrl+] History  ·  Ctrl+R Reload  ·  Ctrl+± Zoom";
        Assert.Equal(Keys, panel.KeyHint);
        panel.ZoomIn();
        Assert.Equal(Keys + "  ·  110%", panel.KeyHint);
        panel.ZoomReset();
        Assert.Equal(Keys, panel.KeyHint);
        panel.OnHide();
        Assert.Equal("", panel.KeyHint);
    }

    [Fact]
    public void ActionsFollowThePageAndOnlyRunWhereTheyApply()
    {
        var panel = Panel();
        var copied = new List<string>();
        var saved = new List<string>();
        panel.CopyUrl += copied.Add;
        panel.SaveAsQuicklink += (title, url) => saved.Add($"{title} {url}");
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.DidUpdateState(new WebPageState("Example", "https://example.com/", CanGoBack: true, CanGoForward: false, IsLoading: true));
        Assert.Single(panel.Actions());
        Assert.Equal(WebState.CanGoBack | WebState.Loading, _core.AskedState);
        panel.Perform(RowActionKind.WebBack);
        panel.Perform(RowActionKind.WebForward);
        panel.Perform(RowActionKind.WebReload);
        panel.Perform(RowActionKind.CopyUrl);
        panel.Perform(RowActionKind.SaveAsQuicklink);
        panel.Perform(RowActionKind.OpenInBrowser);
        Assert.Equal(["load https://example.com/", "back", "stop"], _hosts[0].Calls);
        Assert.Equal(["https://example.com/"], copied);
        Assert.Equal(["Example https://example.com/"], saved);
        Assert.Equal(["https://example.com/"], _external);
    }

    [Fact]
    public void TypedInputLoadsInTheOpenPageOrRefuses()
    {
        var panel = Panel();
        panel.Open("https://example.com/");
        _timers.FireAll();
        Assert.True(panel.Navigate("example.org"));
        Assert.Equal("load https://example.org", _hosts[0].Calls[^1]);
        Assert.Equal("example.org", panel.HostLabel);
        Assert.True(panel.Navigate("localhost:5173"));
        Assert.True(panel.IsNotSecure);
        Assert.False(panel.Navigate("http://example.com"));
        Assert.Equal(WebPanelController.StatusWords.Refused, panel.StatusMessage);
        Assert.False(panel.Navigate("  "));
    }

    [Fact]
    public void PageKeysReachTheLauncherOnlyWhileThePanelIsShown()
    {
        var panel = Panel();
        var keys = new List<WebPageKey>();
        panel.PageKey += keys.Add;
        panel.DidPressPageKey(WebPageKey.Escape);
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.DidPressPageKey(WebPageKey.Actions);
        panel.OnHide();
        panel.DidPressPageKey(WebPageKey.Reload);
        Assert.True(panel.OnShow());
        panel.DidPressPageKey(WebPageKey.Address);
        panel.Close();
        panel.DidPressPageKey(WebPageKey.Escape);
        Assert.Equal([WebPageKey.Actions, WebPageKey.Address], keys);
    }

    [Fact]
    public void CloseFreesEverything()
    {
        var panel = Panel();
        var lines = new List<string>();
        panel.Timing += lines.Add;
        panel.Open("https://example.com/");
        _timers.FireAll();
        panel.ZoomIn();
        panel.Close();
        Assert.False(panel.HasHost);
        Assert.Equal("", panel.CurrentUrl);
        Assert.Equal(WebPanelController.DefaultZoom, panel.PageZoom);
        Assert.Equal(["web=freed"], lines);
        Assert.DoesNotContain(lines, l => l.Contains("example", StringComparison.Ordinal));
    }
}
