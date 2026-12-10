using System.Collections.Concurrent;
using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Support;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.Kit.Tests;

public sealed class HomeTests
{
    private readonly FakeCore _core = new();
    private readonly FakeTimers _timers = new();
    private readonly List<PickedAction> _performed = [];
    private readonly Queue<Action> _turns = new();

    private SearchSession Session() => new(_core, _timers, _performed.Add);

    private static FakeBlock Block(ulong q, int rows) =>
        new(q, 1, [.. Enumerable.Range(0, rows).Select(i => ($"row {i}", (ushort)2))]);

    private void Home(int flash, int pinned, int suggested) =>
        _core.HomeAnswer = q => (Block(q, flash + pinned + suggested), new HomeSections(flash, pinned, suggested));

    private void RunTurns()
    {
        while (_turns.Count > 0)
        {
            _turns.Dequeue()();
        }
    }

    [Fact]
    public void HomeLayoutMapsSectionsToRowsAndHeaders()
    {
        var items = HomeLayout.Items(new HomeSections(1, 2, 3), 6);
        Assert.Equal(
            [
                new HomeItem(HomeLine.Row, 0),
                new HomeItem(HomeLine.PinnedHeader, -1),
                new HomeItem(HomeLine.Row, 1),
                new HomeItem(HomeLine.Row, 2),
                new HomeItem(HomeLine.SuggestedHeader, -1),
                new HomeItem(HomeLine.Row, 3),
                new HomeItem(HomeLine.Row, 4),
                new HomeItem(HomeLine.Row, 5),
            ],
            items);
        Assert.Equal(2, HomeLayout.ListIndexOf(items, 1));
        Assert.Equal(-1, HomeLayout.RowAt(items, 1));
        Assert.Equal(3, HomeLayout.RowAt(items, 5));
        Assert.Equal("Pinned", HomeLayout.PinnedTitle);
        Assert.Equal("Suggested", HomeLayout.SuggestedTitle);
    }

    [Fact]
    public void ArrowsSkipHeaders()
    {
        Home(0, 2, 2);
        var s = Session();
        s.LoadHome(keepSelection: false);
        Assert.Equal(SessionView.Home, s.View);
        s.MoveDown();
        s.MoveDown();
        // Block row 2 is the first suggestion; on screen a header sits between it and row 1.
        Assert.Equal(2, s.Selection);
        Assert.Equal(4, HomeLayout.ListIndexOf(s.HomeItems, s.Selection));
        s.MoveUp();
        Assert.Equal(1, s.Selection);
    }

    [Fact]
    public void EmptySectionDrawsNoHeader()
    {
        var items = HomeLayout.Items(new HomeSections(0, 0, 3), 3);
        Assert.DoesNotContain(items, i => i.Line == HomeLine.PinnedHeader);
        Assert.Equal(HomeLine.SuggestedHeader, items[0].Line);
        Assert.Equal(0, HomeLayout.Content(items).Gaps);
    }

    [Fact]
    public void ColdStartShowsSettingsRowAndHint()
    {
        var s = Session();
        s.LoadHome(keepSelection: false);
        Assert.Equal(SessionView.Home, s.View);
        Assert.Equal([new HomeItem(HomeLine.Row, 0), new HomeItem(HomeLine.Hint, -1)], s.HomeItems);
        Assert.Equal("Pin anything with Ctrl+K", HomeLayout.ColdStartHint);
        Assert.False(HomeLayout.ShowsHint(new HomeSections(1, 1, 0)));
    }

    [Fact]
    public void ExpandedEmptyTextCallsHomeNotSearch()
    {
        var s = Session();
        s.TextChanged("p");
        s.OnResults(Block(1, 2));
        s.TextChanged("");
        Assert.Equal(["p"], _core.Searches);
        Assert.Equal(1, _core.HomeCount);
        Assert.True(s.IsHome);
        Assert.Equal(SessionView.Home, s.View);
    }

    [Fact]
    public void CompactModeShowsSearchRowOnlyAndSkipsHome()
    {
        var s = Session();
        s.Mode = WindowMode.Compact;
        s.TextChanged("p");
        s.TextChanged("");
        s.LoadHome(keepSelection: false);
        s.BeforeShow();
        Assert.Equal(0, _core.HomeCount);
        Assert.Equal(SessionView.SearchOnly, s.View);
        Assert.Equal(WindowMode.Compact, WindowModes.Parse("\"compact\""));
        Assert.Equal(WindowMode.Expanded, WindowModes.Parse("expanded"));
        Assert.Equal(WindowMode.Expanded, WindowModes.Parse(null));
    }

    [Fact]
    public void ModeChangeWhileVisibleAppliesAtNextShow()
    {
        var s = Session();
        s.LoadHome(keepSelection: false);
        s.ModeChanged(WindowMode.Compact, visible: true);
        // The shown home stays until the panel hides.
        Assert.Equal(SessionView.Home, s.View);
        s.Clear();
        s.LoadHome(keepSelection: false);
        Assert.Equal(SessionView.SearchOnly, s.View);
        // Hidden, a mode change applies at once: back to expanded builds again on the next prefetch.
        s.ModeChanged(WindowMode.Expanded, visible: false);
        s.LoadHome(keepSelection: false);
        Assert.Equal(SessionView.Home, s.View);
        s.ModeChanged(WindowMode.Compact, visible: false);
        Assert.Null(s.Block);
    }

    private (SearchSession Session, HomePrefetch Prefetch, LauncherController Controller) Prefetched()
    {
        var s = Session();
        var panel = new FakePanel();
        var controller = new LauncherController(panel);
        var prefetch = new HomePrefetch(_turns.Enqueue,
            () => s.Mode == WindowMode.Expanded && (!controller.IsVisible || s.Text.Trim().Length == 0),
            () => s.LoadHome(keepSelection: controller.IsVisible));
        return (s, prefetch, controller);
    }

    [Fact]
    public void PrefetchRunsAfterHideAndOnStaleHomeUiEvents()
    {
        var (s, prefetch, controller) = Prefetched();
        controller.Show(ShowSource.Hotkey);
        controller.Hide(HideReason.Escape);
        s.Clear();
        // A hide, then a stale event and two settings events in the same turn: one home call.
        prefetch.Request();
        prefetch.Request();
        prefetch.Request();
        prefetch.Request();
        Assert.Equal(0, _core.HomeCount);
        RunTurns();
        Assert.Equal(1, _core.HomeCount);
        Assert.True(s.IsHome);
    }

    [Fact]
    public void PrefetchRechecksStateWhenItRuns()
    {
        var (s, prefetch, controller) = Prefetched();
        controller.Show(ShowSource.Hotkey);
        prefetch.Request();
        // The user typed before the turn ran: no home replaces the query's rows.
        s.TextChanged("p");
        RunTurns();
        Assert.Equal(0, _core.HomeCount);
        s.Mode = WindowMode.Compact;
        controller.Hide(HideReason.Escape);
        s.Clear();
        prefetch.Request();
        RunTurns();
        Assert.Equal(0, _core.HomeCount);
    }

    [Fact]
    public void ShowDoesNoCoreCallWhenPrefetched()
    {
        var (s, prefetch, controller) = Prefetched();
        prefetch.Request();
        RunTurns();
        var calls = _core.HomeCount;
        s.BeforeShow();
        controller.Show(ShowSource.Hotkey);
        Assert.Equal(calls, _core.HomeCount);
        Assert.Empty(_core.Searches);
        Assert.Empty(_core.Activated);
    }

    [Fact]
    public void PrefetchFallbackCallsHomeOnShow()
    {
        Assert.True(HomePrefetch.Enabled);
        var s = Session();
        s.PrefetchHome = false;
        s.BeforeShow();
        Assert.Equal(1, _core.HomeCount);
        s.BeforeShow();
        Assert.Equal(1, _core.HomeCount);
    }

    [Fact]
    public void HomeRefreshKeepsTheSelectionClamped()
    {
        Home(0, 4, 0);
        var s = Session();
        s.LoadHome(keepSelection: false);
        s.MoveDown();
        s.MoveDown();
        s.MoveDown();
        Assert.Equal(3, s.Selection);
        Home(0, 2, 0);
        s.LoadHome(keepSelection: true);
        Assert.Equal(1, s.Selection);
        s.LoadHome(keepSelection: false);
        Assert.Equal(0, s.Selection);
    }

    [Fact]
    public void HomeNotFoundRehomesAndRetriesOnce()
    {
        Home(0, 3, 0);
        var s = Session();
        s.LoadHome(keepSelection: false);
        s.MoveDown();
        _core.Activations.Enqueue((_, _, _) => throw new FlashException(FlashErrorKind.NotFound, "gone", ""));
        _core.Activations.Enqueue((_, _, _) => new FlashAction(FlashActionKind.OpenApp, "app"));
        s.Activate();
        Assert.Equal(2, _core.HomeCount);
        Assert.Equal(2, _core.Activated.Count);
        Assert.Equal(1u, _core.Activated[1].Row);
        Assert.Single(_performed);

        // A second NOT_FOUND keeps the panel open and performs nothing.
        _performed.Clear();
        _core.Activations.Enqueue((_, _, _) => throw new FlashException(FlashErrorKind.NotFound, "gone", ""));
        _core.Activations.Enqueue((_, _, _) => throw new FlashException(FlashErrorKind.NotFound, "gone", ""));
        s.Activate();
        Assert.Empty(_performed);
        Assert.Equal(4, _core.Activated.Count);
    }

    [Fact]
    public void CtrlEnterRetryOnAnAppRowDelegatesToCore()
    {
        _core.HomeAnswer = q => (new FakeBlock(q, 1, [("first", (ushort)2), (q == 1 ? "command" : "app", q == 1 ? (ushort)2 : SearchSession.AppKind)]), new HomeSections(0, 2, 0));
        var s = Session();
        s.LoadHome(keepSelection: false);
        s.MoveDown();
        _core.Activations.Enqueue((_, _, _) => throw new FlashException(FlashErrorKind.NotFound, "gone", ""));
        s.Activate(Pick.Alternate);
        Assert.Equal(2, _core.HomeCount);
        Assert.Equal(2, _core.Activated.Count);
        Assert.Single(_performed);
        Assert.Equal(Pick.Alternate, _performed[0].Pick);
    }

    [Fact]
    public void HomeBlockIsTheOnlyBlockHeld()
    {
        var s = Session();
        s.LoadHome(keepSelection: false);
        s.LoadHome(keepSelection: true);
        s.TextChanged("p");
        var search = Block((ulong)_core.HomeCount + 1, 1);
        s.OnResults(search);
        s.TextChanged("");
        Assert.Equal(3, _core.HomeBlocks.Count);
        Assert.True(((FakeBlock)_core.HomeBlocks[0]).Disposed);
        Assert.True(((FakeBlock)_core.HomeBlocks[1]).Disposed);
        Assert.True(search.Disposed);
        Assert.False(((FakeBlock)_core.HomeBlocks[2]).Disposed);
        s.Clear();
        Assert.True(((FakeBlock)_core.HomeBlocks[2]).Disposed);
        Assert.Null(s.Block);
    }

    [Fact]
    public void PanelHeightCountsHeadersRowsAndHint()
    {
        var cold = HomeLayout.Content(HomeLayout.Items(new HomeSections(1, 0, 0), 1));
        Assert.Equal(new PanelContent.Home(1, 0, 0, true), cold);
        var fixedParts = L.SearchHeight + L.DividerWidth + L.ListTopPadding + LauncherLayout.ListBottomPadding + L.DividerWidth + L.FooterHeight;
        Assert.Equal(fixedParts + L.RowHeight + L.RowHeight, PanelFrame.Height(cold));

        var full = HomeLayout.Content(HomeLayout.Items(new HomeSections(1, 2, 3), 6));
        Assert.Equal(new PanelContent.Home(6, 2, 2, false), full);
        Assert.Equal(fixedParts + (2 * L.SectionHeaderHeight) + (2 * L.SectionGap) + (6 * L.RowHeight), PanelFrame.Height(full));

        var many = HomeLayout.Content(HomeLayout.Items(new HomeSections(0, 20, 6), 26));
        Assert.Equal(fixedParts + (2 * L.SectionHeaderHeight) + L.SectionGap + (L.MaxVisibleRows * L.RowHeight), PanelFrame.Height(many));
    }

    // The real core: a hand edit of [home] pins (the real-app step's eight items, an app among them)
    // raises the home section's event, and the next home holds all eight under Pinned.
    [Fact]
    public void HandEditedPinsReachTheHome()
    {
        using var scratch = new Scratch("home-pins");
        using var events = new BlockingCollection<FlashEvent>();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = events.Add });
        const string paint = "Microsoft.Paint_8wekyb3d8bbwe!App";
        core.AppsSync([new AppRecord(paint, "Paint", [], paint, paint, 0)]);
        var client = new CoreClient(core);
        var (cold, coldSections) = client.Home(0, false);
        using (cold)
        {
            Assert.Equal(new HomeSections(1, 0, 0), coldSections);
            Assert.Equal("Flash Settings", cold.Record(0).Title);
        }
        string[] pins =
        [
            "commands:clipboard.history", "commands:flash.settings", "commands:flash.reload_apps", "commands:flash.quit",
            "commands:system.lock", "commands:system.sleep", "commands:system.empty_trash", "apps:" + paint,
        ];
        var temp = Path.Combine(scratch.Path, "config.toml.edit");
        File.WriteAllText(temp, $"[home]\npins = [{string.Join(", ", pins.Select(p => $"\"{p}\""))}]\n");
        File.Move(temp, Path.Combine(scratch.Path, "config.toml"), overwrite: true);
        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(5);
        var seen = false;
        while (!seen && events.TryTake(out var e, deadline - DateTime.UtcNow > TimeSpan.Zero ? deadline - DateTime.UtcNow : TimeSpan.Zero))
        {
            seen = e is SettingsChangedEvent { Section: "home" };
            (e as ResultsEvent)?.Block.Dispose();
        }
        Assert.True(seen, "no settings event for the home within 5 s");
        var (home, sections) = client.Home(0, false);
        using (home)
        {
            Assert.Equal(8, sections.Pinned);
            Assert.Equal("apps:" + paint, client.RowItemKey(home.QueryNo, home.BlockNo, (uint)(sections.FlashRows + 7)));
            Assert.Equal(Flash.Kit.Actions.RecordKinds.App, home.Record(sections.FlashRows + 7).Kind);
        }
    }

    [Fact]
    public void HideClearsQueryAndSelectionThenPrefetchesHome()
    {
        var (s, prefetch, controller) = Prefetched();
        controller.Show(ShowSource.Hotkey);
        s.TextChanged("p");
        s.OnResults(Block(1, 3));
        s.MoveDown();
        controller.Hide(HideReason.Escape);
        s.Clear();
        prefetch.Request();
        RunTurns();
        Assert.Equal("", s.Text);
        Assert.Equal(0, s.Selection);
        Assert.True(s.IsHome);
    }
}
