using Flash.Design;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

public sealed class FlashDockTests : IDisposable
{
    private static readonly DockPin _editor = new(@"C:\Apps\Editor\editor.exe", @"c:\apps\editor\editor.exe", "Editor");
    private static readonly DockPin _store = new(@"shell:AppsFolder\Store.App_1!App", "store.app_1!app", "Store");
    private readonly string _dir;

    public FlashDockTests()
    {
        _dir = Path.Combine(Path.GetTempPath(), $"flash-dock-{Guid.NewGuid():N}");
        _ = Directory.CreateDirectory(_dir);
    }

    public void Dispose()
    {
        try
        {
            Directory.Delete(_dir, recursive: true);
        }
        catch (IOException)
        {
            // A scanner may still hold a file; the temp folder is cleaned by the system.
        }
    }

    private static DockWindow Window(nint handle, string? exe, string? appId = null, bool minimized = false, string name = "App") =>
        new(handle, (uint)handle, appId, exe, name, $"Window {handle}", minimized);

    // ---- the switches ----

    [Fact]
    public void DockIsOffByDefaultAndNeverHidesTheTaskbarUnasked()
    {
        var d = DesktopShellSettings.Default.Dock;
        Assert.False(d.Enabled);
        Assert.Equal(DockEdge.Bottom, d.Edge);
        Assert.Equal(DockMonitorMode.Primary, d.Monitors);
        Assert.Equal(DockAutoHideMode.AlwaysVisible, d.AutoHide);
        Assert.False(d.ReserveSpace);
        Assert.False(d.HideNativeTaskbar);
        Assert.True(d.ShowRecycleBin && d.Magnify);
        Assert.Equal(FlashTokens.Dock.IconSize, d.IconSize);
        Assert.Empty(d.Pins);
        Assert.Empty(d.Stacks);
    }

    [Fact]
    public void DockSettingsRoundTripThroughTheFile()
    {
        var path = Path.Combine(_dir, "desktop-shell.json");
        var store = new FileDesktopShellStore(path);
        var saved = DesktopShellSettings.Default with
        {
            TopBarEnabled = true,
            Dock = new DockSettings
            {
                Enabled = true,
                Edge = DockEdge.Right,
                Monitors = DockMonitorMode.Cursor,
                IconSize = 56,
                Spacing = 10,
                Magnify = false,
                Magnification = 0.4,
                AutoHide = DockAutoHideMode.Smart,
                ReserveSpace = true,
                HideNativeTaskbar = true,
                ShowRecycleBin = false,
                Pins = [_editor, _store],
                Stacks = [@"C:\Users\me\Downloads"],
            },
        };
        store.Save(saved);
        var loaded = new FileDesktopShellStore(path).Load();
        Assert.Equal(saved, loaded);
        Assert.Equal(saved.Dock.GetHashCode(), loaded.Dock.GetHashCode());
    }

    [Fact]
    public void AFileWithoutADockReadsTheDefaultsAndBadValuesAreClamped()
    {
        Assert.Equal(DockSettings.Default, FileDesktopShellStore.Parse("{\"island\":true}"u8).Dock);
        var odd = FileDesktopShellStore.Parse(
            "{\"dock\":{\"enabled\":true,\"edge\":\"Top\",\"monitors\":\"7\",\"icon_size\":500,\"spacing\":-3,\"magnification\":9,\"auto_hide\":3,\"pins\":[{\"target\":\"\"},{\"target\":\"a.exe\",\"match\":\"A.EXE\"},{\"target\":\"b.exe\",\"match\":\"a.exe\"}],\"stacks\":[\"C:\\\\X\",\"c:\\\\x\",5]}}"u8).Dock;
        Assert.True(odd.Enabled);
        Assert.Equal(DockEdge.Bottom, odd.Edge);
        Assert.Equal(DockMonitorMode.Primary, odd.Monitors);
        Assert.Equal(FlashTokens.Dock.IconSizeMax, odd.IconSize);
        Assert.Equal(0, odd.Spacing);
        Assert.Equal(FlashTokens.Dock.MagnificationMax, odd.Magnification);
        Assert.Equal(DockAutoHideMode.AlwaysVisible, odd.AutoHide);
        Assert.Equal("a.exe", Assert.Single(odd.Pins).MatchKey);
        Assert.Single(odd.Stacks);
    }

    [Fact]
    public void ToggleSavesOnceAndLogsNoPathOrName()
    {
        var store = new InMemoryDesktopShellStore();
        var session = new DesktopShellSession(store);
        var changes = 0;
        session.Changed += () => changes++;
        Assert.Equal("Flash Dock on", session.ToggleDock());
        Assert.True(session.Settings.Dock.Enabled);
        session.SetDock(true);
        Assert.Equal((1, 1), (store.Saves, changes));
        session.Pin(_editor);
        session.AddStack(@"C:\Secret\Folder");
        var line = session.LogLine();
        Assert.Contains("dock=True", line, StringComparison.Ordinal);
        Assert.Contains("pins=1 stacks=1", line, StringComparison.Ordinal);
        Assert.DoesNotContain("Editor", line, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("Secret", line, StringComparison.OrdinalIgnoreCase);
        Assert.Equal("Flash Dock off", session.ToggleDock());
    }

    [Fact]
    public void PinUnpinReorderAndStacks()
    {
        var session = new DesktopShellSession(new InMemoryDesktopShellStore());
        session.Pin(_editor);
        session.Pin(_store, 0);
        Assert.Equal([_store, _editor], session.Settings.Dock.Pins);
        session.Pin(_editor, 0);
        Assert.Equal([_editor, _store], session.Settings.Dock.Pins);
        session.MovePin(0, 5);
        Assert.Equal([_store, _editor], session.Settings.Dock.Pins);
        session.MovePin(7, 0);
        Assert.Equal([_store, _editor], session.Settings.Dock.Pins);
        session.Unpin("STORE.APP_1!APP");
        Assert.Equal([_editor], session.Settings.Dock.Pins);
        session.AddStack(@"C:\Docs");
        session.AddStack(@"c:\docs");
        session.AddStack(" ");
        Assert.Single(session.Settings.Dock.Stacks);
        session.RemoveStack(@"C:\DOCS");
        Assert.Empty(session.Settings.Dock.Stacks);
    }

    [Fact]
    public void ADockEditLeavesTheBarSwitchesEqual()
    {
        var a = DesktopShellSettings.Default with { TopBarEnabled = true };
        var b = a with { Dock = a.Dock with { Enabled = true } };
        Assert.NotEqual(a, b);
        Assert.Equal(a with { Dock = DockSettings.Default }, b with { Dock = DockSettings.Default });
    }

    [Fact]
    public void PresetsAreTokenValuesAndMagnificationOffClearsTheSwitch()
    {
        Assert.Equal([FlashTokens.Dock.IconSizeMin, FlashTokens.Dock.IconSize, FlashTokens.Dock.IconSizeMax], DockPresets.IconSizes.Select(p => p.Value));
        Assert.Equal(1, DockPresets.Nearest(DockPresets.IconSizes, 50));
        Assert.Equal(2, DockPresets.Nearest(DockPresets.Spacings, 99));
        Assert.Equal(2, DockPresets.MagnificationIndex(DockSettings.Default));
        Assert.Equal(0, DockPresets.MagnificationIndex(DockSettings.Default with { Magnify = false }));
        var off = DockPresets.WithMagnification(DockSettings.Default, 0);
        Assert.False(off.Magnify);
        Assert.Equal(FlashTokens.Dock.Magnification, off.Magnification);
        var strong = DockPresets.WithMagnification(off, 3);
        Assert.True(strong.Magnify);
        Assert.Equal(FlashTokens.Dock.MagnificationMax, strong.Magnification);
        Assert.Equal(3, DockPresets.MagnificationIndex(strong));
        Assert.Equal(1, DockPresets.MagnificationIndex(DockSettings.Default with { Magnification = 0.01 }));
        Assert.Equal(["Bottom", "Left", "Right"], DockPresets.Edges.Select(e => e.Label));
        Assert.Equal(3, DockPresets.MonitorModes.Count);
        Assert.Equal(3, DockPresets.AutoHideModes.Count);
        Assert.Equal("0.6", DockPresets.Key(0.6));
    }

    // ---- the items ----

    [Fact]
    public void PinnedAndRunningAppsMergeIntoSectionsWithDividers()
    {
        var settings = DockSettings.Default with { Pins = [_editor, _store], Stacks = [@"C:\Users\me\Downloads\"] };
        var windows = new[]
        {
            Window(1, @"C:\Apps\Editor\editor.exe"),
            Window(2, @"C:\Tools\term.exe", name: "Terminal"),
            Window(3, @"C:\APPS\EDITOR\EDITOR.EXE"),
            Window(4, @"C:\Tools\term.exe", name: "Terminal"),
            Window(5, @"C:\Program Files\WindowsApps\Store\store.exe", appId: "Store.App_1!App"),
        };
        var items = DockModel.Build(settings, windows, foreground: 4, recycleFull: true);
        Assert.Equal(
            [DockItemKind.App, DockItemKind.App, DockItemKind.Divider, DockItemKind.App, DockItemKind.Divider, DockItemKind.Stack, DockItemKind.RecycleBin],
            items.Select(i => i.Kind));
        Assert.Equal([1, 3], items[0].Windows.Select(w => (int)w.Handle));
        Assert.True(items[0].Pinned && items[0].Running && !items[0].Active);
        Assert.Equal([5], items[1].Windows.Select(w => (int)w.Handle));
        var term = items[3];
        Assert.False(term.Pinned);
        Assert.True(term.Active);
        Assert.Equal("Terminal", term.Label);
        Assert.Equal([2, 4], term.Windows.Select(w => (int)w.Handle));
        Assert.Equal("Downloads", items[5].Label);
        Assert.True(items[6].Full);
        Assert.Equal((5, 2), DockModel.Count(items));
    }

    [Fact]
    public void AnEmptySectionGetsNoDivider()
    {
        Assert.Equal([DockItemKind.RecycleBin], DockModel.Build(DockSettings.Default, [], 0, false).Select(i => i.Kind));
        Assert.Empty(DockModel.Build(DockSettings.Default with { ShowRecycleBin = false }, [], 0, false));
        var running = DockModel.Build(DockSettings.Default with { ShowRecycleBin = false }, [Window(9, @"C:\a.exe")], 0, false);
        Assert.Equal(DockItemKind.App, Assert.Single(running).Kind);
    }

    [Fact]
    public void ARunningPackagedAppPinsByItsIdAndAProgramByItsPath()
    {
        var packaged = DockKeys.PinFor(Window(1, @"C:\Program Files\WindowsApps\X\x.exe", appId: "X.App!Main", name: "X"));
        Assert.Equal(new DockPin(@"shell:AppsFolder\X.App!Main", "x.app!main", "X"), packaged);
        Assert.Equal("X.App!Main", DockKeys.AppIdOf(packaged!.Target));
        var program = DockKeys.PinFor(Window(2, @"C:\Tools\T.exe", name: "T"));
        Assert.Equal(new DockPin(@"C:\Tools\T.exe", @"c:\tools\t.exe", "T"), program);
        Assert.Null(DockKeys.PinFor(Window(3, null)));
        // A program that sets its own window id still meets the pin made from its path.
        Assert.True(DockKeys.Matches(@"c:\tools\t.exe", Window(4, @"C:\Tools\T.exe", appId: "Vendor.Tool")));
    }

    [Fact]
    public void ADropOnASlotLandsAtThePinnedIndexBeforeIt()
    {
        var settings = DockSettings.Default with { Pins = [_editor, _store] };
        var items = DockModel.Build(settings, [Window(1, @"C:\x.exe")], 0, false);
        Assert.Equal(0, DockModel.PinIndexAt(items, 0));
        Assert.Equal(1, DockModel.PinIndexAt(items, 1));
        Assert.Equal(2, DockModel.PinIndexAt(items, 5));
        Assert.Equal(DockDrop.Pin, DockActions.Drop(@"C:\x\Tool.LNK", isFolder: false));
        Assert.Equal(DockDrop.Stack, DockActions.Drop(@"C:\x", isFolder: true));
        Assert.Equal(DockDrop.Ignored, DockActions.Drop(@"C:\x\notes.txt", isFolder: false));
        Assert.Equal(DockDrop.Ignored, DockActions.Drop("", isFolder: true));
    }

    // ---- clicks and menus ----

    [Fact]
    public void ClickLaunchesFocusesMinimizesOrPreviews()
    {
        var none = DockModel.Build(DockSettings.Default with { Pins = [_editor] }, [], 0, false)[0];
        Assert.Equal(DockClickKind.Launch, DockActions.Click(none, 0).Kind);
        var one = DockModel.Build(DockSettings.Default with { Pins = [_editor] }, [Window(7, _editor.Target)], 0, false)[0];
        Assert.Equal(new DockClick(DockClickKind.Focus, 7), DockActions.Click(one, 0));
        Assert.Equal(new DockClick(DockClickKind.Minimize, 7), DockActions.Click(one, 7));
        var minimized = DockModel.Build(DockSettings.Default with { Pins = [_editor] }, [Window(7, _editor.Target, minimized: true)], 7, false)[0];
        Assert.Equal(new DockClick(DockClickKind.Focus, 7), DockActions.Click(minimized, 7));
        var two = DockModel.Build(DockSettings.Default with { Pins = [_editor] }, [Window(7, _editor.Target), Window(8, _editor.Target)], 0, false)[0];
        Assert.Equal(DockClickKind.Preview, DockActions.Click(two, 0).Kind);
        Assert.Equal(DockClickKind.None, DockActions.Click(DockItem.Divider, 0).Kind);
    }

    [Fact]
    public void MenusOfferWhatEachSlotCanDo()
    {
        var pinned = DockModel.Build(DockSettings.Default with { Pins = [_editor] }, [Window(7, _editor.Target)], 0, false)[0];
        Assert.Equal(
            [DockMenuCommand.Unpin, DockMenuCommand.NewWindow, DockMenuCommand.RunAsAdministrator, DockMenuCommand.OpenFileLocation, DockMenuCommand.CloseWindow, DockMenuCommand.DockSettings],
            DockActions.Menu(pinned));
        var packaged = DockModel.Build(DockSettings.Default with { Pins = [_store] }, [], 0, false)[0];
        Assert.Equal([DockMenuCommand.Unpin, DockMenuCommand.NewWindow, DockMenuCommand.DockSettings], DockActions.Menu(packaged));
        var running = DockModel.Build(DockSettings.Default, [Window(1, @"C:\t.exe"), Window(2, @"C:\t.exe")], 0, false)[0];
        Assert.Contains(DockMenuCommand.Pin, DockActions.Menu(running));
        Assert.Contains(DockMenuCommand.CloseAllWindows, DockActions.Menu(running));
        var empty = DockModel.Build(DockSettings.Default, [], 0, false)[0];
        Assert.Equal([DockMenuCommand.OpenRecycleBin, DockMenuCommand.DockSettings], DockActions.Menu(empty));
        var full = DockModel.Build(DockSettings.Default, [], 0, true)[0];
        Assert.Contains(DockMenuCommand.EmptyRecycleBin, DockActions.Menu(full));
        var stack = DockModel.Build(DockSettings.Default with { Stacks = [@"C:\D"], ShowRecycleBin = false }, [], 0, false)[0];
        Assert.Equal([DockMenuCommand.OpenFolder, DockMenuCommand.RemoveStack, DockMenuCommand.DockSettings], DockActions.Menu(stack));
        Assert.Empty(DockActions.Menu(DockItem.Divider));
        Assert.All(Enum.GetValues<DockMenuCommand>(), c => Assert.NotEmpty(DockActions.Text(c)));
    }

    [Fact]
    public void StacksListRecentEntriesFirstAndSkipHiddenOnes()
    {
        var t = new DateTimeOffset(2026, 12, 1, 0, 0, 0, TimeSpan.Zero);
        var arranged = DockStacks.Arrange(
        [
            new(@"C:\D\old.txt", "old.txt", false, t),
            new(@"C:\D\.git", ".git", true, t.AddDays(9)),
            new(@"C:\D\desktop.ini", "desktop.ini", false, t.AddDays(9)),
            new(@"C:\D\new", "new", true, t.AddDays(2)),
            new(@"C:\D\mid.pdf", "mid.pdf", false, t.AddDays(1)),
        ], 2);
        Assert.Equal(["new", "mid.pdf"], arranged.Select(e => e.Name));
        Assert.Equal("C:", DockModel.StackName(@"C:\"));
    }

    // ---- magnification ----

    [Fact]
    public void MagnificationPeaksUnderThePointerAndFadesWithDistance()
    {
        var reach = FlashTokens.Dock.MagnificationReach;
        Assert.Equal(1.6, DockMagnifier.Scale(0, 0.6, reach), 6);
        Assert.Equal(1.0, DockMagnifier.Scale(reach, 0.6, reach), 6);
        Assert.Equal(1.0, DockMagnifier.Scale(reach + 3, 0.6, reach), 6);
        Assert.Equal(DockMagnifier.Scale(-1, 0.6, reach), DockMagnifier.Scale(1, 0.6, reach), 9);
        var scales = DockMagnifier.Scales(7, 3.5, 0.6, enabled: true);
        Assert.Equal(1.6, scales[3], 6);
        Assert.True(scales[2] < scales[3] && scales[1] < scales[2] && scales[0] <= scales[1]);
        Assert.Equal(scales[2], scales[4], 9);
        Assert.Equal(1.0, scales[0], 6);
    }

    [Fact]
    public void MagnificationOffOrAwayKeepsEveryIconAtItsSizeAndClampsAtTheEnds()
    {
        Assert.All(DockMagnifier.Scales(5, 2.5, 0.6, enabled: false), s => Assert.Equal(1.0, s));
        Assert.All(DockMagnifier.Scales(5, null, 0.6, enabled: true), s => Assert.Equal(1.0, s));
        Assert.All(DockMagnifier.Scales(5, 2.5, 0, enabled: true), s => Assert.Equal(1.0, s));
        Assert.All(DockMagnifier.Scales(5, double.NaN, 0.6, enabled: true), s => Assert.Equal(1.0, s));
        Assert.Empty(DockMagnifier.Scales(0, 1, 0.6, enabled: true));
        Assert.Equal(DockMagnifier.Scales(5, 0, 0.6, true), DockMagnifier.Scales(5, -40, 0.6, true));
        Assert.Equal(DockMagnifier.Scales(5, 5, 0.6, true), DockMagnifier.Scales(5, 99, 0.6, true));
        Assert.Equal(1.5, DockMagnifier.PointerSlot(110, 50, 40), 6);
        Assert.Equal(0, DockMagnifier.ExtraLength(48, 0, 5));
        Assert.Equal(Math.Ceiling(48 * 0.6 * 2), DockMagnifier.ExtraLength(48, 0.6, 2));
    }

    // ---- placement ----

    [Fact]
    public void BottomDockCentresAboveTheEdgeAndGrowsInwardOnHover()
    {
        var area = new ShellRect(0, 0, 1920, 1040);
        var s = DockSettings.Default with { Magnify = true, Magnification = 0.5 };
        var g = DockLayout.Place(area, 1.0, s, icons: 4, dividers: 1, topInset: 0);
        var pad = (int)FlashTokens.Dock.Padding;
        var length = (4 * 48) + (int)FlashTokens.Dock.DividerThickness + (4 * (int)FlashTokens.Dock.IconSpacing) + (2 * pad);
        Assert.Equal(new ShellRect((1920 - length) / 2, 1040 - (int)FlashTokens.Dock.EdgeMargin - (48 + (2 * pad)), length, 48 + (2 * pad)), g.Shown);
        Assert.Equal(48, g.IconPx);
        Assert.Equal(g.Shown.Bottom, g.Expanded.Bottom);
        Assert.Equal(g.Shown.Height + 24, g.Expanded.Height);
        Assert.True(g.Expanded.Width > g.Shown.Width);
        Assert.Equal(1040, g.Reveal.Bottom);
        Assert.Equal((int)FlashTokens.Dock.RevealStrip, g.Reveal.Height);
        Assert.Equal(g.Shown.X, g.Reveal.X);
    }

    [Fact]
    public void SideDocksRunDownAColumnBelowTheTopBar()
    {
        var area = new ShellRect(1920, 0, 1920, 1080);
        var left = DockLayout.Place(area, 1.0, DockSettings.Default with { Edge = DockEdge.Left, Magnify = false }, 3, 0, topInset: 100);
        Assert.Equal(1920 + (int)FlashTokens.Dock.EdgeMargin, left.Shown.X);
        Assert.True(left.Shown.Height > left.Shown.Width);
        Assert.Equal(100 + ((980 - left.Shown.Height) / 2), left.Shown.Y);
        Assert.Equal(left.Shown, left.Expanded);
        Assert.Equal(1920, left.Reveal.X);
        var right = DockLayout.Place(area, 1.0, DockSettings.Default with { Edge = DockEdge.Right, Magnify = false }, 3, 0, topInset: 100);
        Assert.Equal(3840 - (int)FlashTokens.Dock.EdgeMargin, right.Shown.Right);
        Assert.Equal(3840, right.Reveal.Right);
        Assert.True(right.Shown.Y >= 100);
    }

    [Fact]
    public void PlacementScalesWithTheMonitorDpiAndShrinksToFit()
    {
        var area = new ShellRect(0, 0, 3840, 2100);
        var at100 = DockLayout.Place(new ShellRect(0, 0, 1920, 1050), 1.0, DockSettings.Default, 3, 0, 0);
        var at200 = DockLayout.Place(area, 2.0, DockSettings.Default, 3, 0, 0);
        Assert.Equal(at100.Shown.Width * 2, at200.Shown.Width);
        Assert.Equal(at100.Shown.Height * 2, at200.Shown.Height);
        var tight = DockLayout.Place(new ShellRect(0, 0, 400, 300), 1.0, DockSettings.Default, 12, 0, 0);
        Assert.True(tight.IconPx < 48);
        Assert.True(tight.Shown.Width <= 400 - (2 * (int)FlashTokens.Dock.EdgeMargin));
        Assert.Equal(AppBarEdge.Left, DockLayout.AppBarEdgeOf(DockEdge.Left));
        Assert.Equal(AppBarEdge.Bottom, DockLayout.AppBarEdgeOf(DockEdge.Bottom));
        Assert.True(DockLayout.IsVertical(DockEdge.Right) && !DockLayout.IsVertical(DockEdge.Bottom));
    }

    [Fact]
    public void MonitorsArePickedByMode()
    {
        var monitors = new List<(ShellRect, bool)> { (new ShellRect(-1920, 0, 1920, 1080), false), (new ShellRect(0, 0, 2560, 1440), true) };
        Assert.Equal([1], DockLayout.PickMonitors(DockMonitorMode.Primary, monitors, (-5, 5)));
        Assert.Equal([0, 1], DockLayout.PickMonitors(DockMonitorMode.All, monitors, null));
        Assert.Equal([0], DockLayout.PickMonitors(DockMonitorMode.Cursor, monitors, (-5, 5)));
        Assert.Equal([1], DockLayout.PickMonitors(DockMonitorMode.Cursor, monitors, (9999, 5)));
        Assert.Equal([1], DockLayout.PickMonitors(DockMonitorMode.Cursor, monitors, null));
        Assert.Empty(DockLayout.PickMonitors(DockMonitorMode.All, [], null));
    }

    [Fact]
    public void TheDockReservesAStripOnItsOwnEdge()
    {
        var shell = new FlashTopBarTests.FakeAppBarShell();
        var registry = new AppBarRegistry(shell, new InMemoryAppBarMarkers());
        var monitor = new ShellRect(0, 0, 1920, 1080);
        Assert.Equal(new ShellRect(0, 1000, 1920, 80), registry.Reserve(7, monitor, 80, 1, AppBarEdge.Bottom));
        Assert.Equal(new ShellRect(0, 0, 70, 1080), registry.Reserve(8, monitor, 70, 1, AppBarEdge.Left));
        Assert.Equal(new ShellRect(1850, 0, 70, 1080), registry.Reserve(9, monitor, 70, 1, AppBarEdge.Right));
        Assert.Contains("query 7 Bottom 0,1000,1920,80", shell.Calls);
        registry.Release(7);
        Assert.Equal(2, registry.Count);
        Assert.Equal(new ShellRect(0, 960, 1920, 40), AppBarRegistry.Settle(new ShellRect(0, 900, 1920, 100), 40, AppBarEdge.Bottom));
    }

    // ---- auto-hide and Game Mode ----

    [Theory]
    [InlineData(DockAutoHideMode.AlwaysVisible, false, false, false, DockPresence.Shown)]
    [InlineData(DockAutoHideMode.AlwaysVisible, true, false, false, DockPresence.Shown)]
    [InlineData(DockAutoHideMode.Smart, false, false, false, DockPresence.Shown)]
    [InlineData(DockAutoHideMode.Smart, true, false, false, DockPresence.Hidden)]
    [InlineData(DockAutoHideMode.Smart, true, true, false, DockPresence.Shown)]
    [InlineData(DockAutoHideMode.Smart, true, false, true, DockPresence.Shown)]
    [InlineData(DockAutoHideMode.Always, false, false, false, DockPresence.Hidden)]
    [InlineData(DockAutoHideMode.Always, false, true, false, DockPresence.Shown)]
    public void AutoHideFollowsTheModeThePointerAndOpenMenus(DockAutoHideMode mode, bool overlapped, bool pointer, bool holding, DockPresence expected) =>
        Assert.Equal(expected, DockVisibility.Decide(new DockVisibilityInputs(true, false, mode, overlapped, pointer, holding)));

    [Fact]
    public void GameModeOrTheSwitchTakeTheDockAwayEntirely()
    {
        Assert.Equal(DockPresence.Off, DockVisibility.Decide(new DockVisibilityInputs(true, true, DockAutoHideMode.AlwaysVisible, false, true, true)));
        Assert.Equal(DockPresence.Off, DockVisibility.Decide(new DockVisibilityInputs(false, false, DockAutoHideMode.AlwaysVisible, false, true, false)));
        var on = DockSettings.Default with { Enabled = true, ReserveSpace = true };
        Assert.True(DockVisibility.Reserves(on, gameMode: false));
        Assert.False(DockVisibility.Reserves(on, gameMode: true));
        Assert.False(DockVisibility.Reserves(on with { AutoHide = DockAutoHideMode.Smart }, false));
        Assert.False(DockVisibility.Reserves(on with { ReserveSpace = false }, false));
        Assert.True(DockVisibility.WatchesOverlap(on with { AutoHide = DockAutoHideMode.Smart }, false));
        Assert.False(DockVisibility.WatchesOverlap(on with { AutoHide = DockAutoHideMode.Smart }, true));
        Assert.False(DockVisibility.WatchesOverlap(on, false));
    }

    [Fact]
    public void OverlapIsAWindowReachingIntoTheEdgeBand()
    {
        var area = new ShellRect(0, 0, 1920, 1040);
        var g = DockLayout.Place(area, 1.0, DockSettings.Default, 4, 0, 0);
        var band = DockLayout.EdgeBand(area, DockEdge.Bottom, g.Shown);
        Assert.Equal(1040, band.Bottom);
        Assert.False(DockVisibility.Overlaps([new ShellRect(0, 0, 1920, g.Shown.Y)], band));
        Assert.True(DockVisibility.Overlaps([new ShellRect(0, 0, 1920, 1040)], band));
        Assert.True(DockVisibility.Overlaps([new ShellRect(g.Shown.X + 5, 1030, 20, 20)], band));
        Assert.False(DockVisibility.Overlaps([new ShellRect(0, 1030, g.Shown.X, 10)], band));
        Assert.False(DockVisibility.Overlaps([new ShellRect(0, 0, 0, 0)], band));
        Assert.False(DockVisibility.Overlaps([new ShellRect(0, 0, 1920, 1040)], default));
        var left = DockLayout.EdgeBand(area, DockEdge.Left, new ShellRect(8, 400, 64, 200));
        Assert.Equal(new ShellRect(0, 400, 72, 200), left);
        Assert.Equal(new ShellRect(1800, 400, 120, 200), DockLayout.EdgeBand(area, DockEdge.Right, new ShellRect(1800, 400, 64, 200)));
    }

    // ---- the native taskbar ----

    [Fact]
    public void TheMarkIsWrittenBeforeTheHideAndRemovedAfterTheShow()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel);
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        Assert.True(guard.Hide());
        Assert.True(guard.IsHidden && sentinel.IsSet);
        Assert.Equal(["hide marked=True"], taskbar.Calls);
        guard.Restore();
        Assert.False(guard.IsHidden || sentinel.IsSet);
        Assert.Equal(["hide marked=True", "show marked=True"], taskbar.Calls);
        guard.Restore();
        Assert.Equal(2, taskbar.Calls.Count);
    }

    [Fact]
    public void NoMarkMeansNoHide()
    {
        var sentinel = new InMemoryTaskbarSentinel { FailWrites = true };
        var taskbar = new FakeTaskbar(sentinel);
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        Assert.False(guard.Hide());
        Assert.False(guard.IsHidden);
        Assert.Empty(taskbar.Calls);
    }

    [Fact]
    public void ApplyFollowsTheSwitchAndHidesAgainWhenTheShellBroughtItBack()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel);
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        guard.Apply(true);
        guard.Apply(true);
        Assert.Equal(["hide marked=True", "hide marked=True"], taskbar.Calls);
        guard.Apply(false);
        Assert.False(sentinel.IsSet);
        Assert.Equal("show marked=True", taskbar.Calls[^1]);
    }

    [Fact]
    public void AnUncleanExitIsPutRightAtTheNextStart()
    {
        var path = Path.Combine(_dir, "taskbar-hidden.json");
        var crashed = new NativeTaskbarGuard(new FakeTaskbar(null), new FileTaskbarSentinel(path));
        Assert.True(crashed.Hide());
        Assert.True(File.Exists(path));
        // The process dies here: nothing restores the taskbar.
        var taskbar = new FakeTaskbar(null);
        var next = new NativeTaskbarGuard(taskbar, new FileTaskbarSentinel(path));
        Assert.True(next.RecoverStale());
        Assert.Equal(["show marked=False"], taskbar.Calls);
        Assert.False(File.Exists(path));
        Assert.False(next.RecoverStale());
        Assert.Single(taskbar.Calls);
    }

    [Fact]
    public void RecoveryLeavesATaskbarThisRunHidesAlone()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel);
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        _ = guard.Hide();
        Assert.False(guard.RecoverStale());
        Assert.True(guard.IsHidden);
    }

    [Fact]
    public void TheWayOutShowsTheTaskbarEvenWithoutAMark()
    {
        var path = Path.Combine(_dir, "taskbar-hidden.json");
        var taskbar = new FakeTaskbar(null);
        var guard = new NativeTaskbarGuard(taskbar, new FileTaskbarSentinel(path));
        guard.ForceRestore();
        Assert.Equal(["show marked=False"], taskbar.Calls);
        Assert.False(File.Exists(path));
    }

    [Fact]
    public void TheTaskbarIsNeverWantedHiddenInATestLaunchOrWithTheDockOff()
    {
        var on = DockSettings.Default with { Enabled = true, HideNativeTaskbar = true };
        Assert.True(NativeTaskbarGuard.Wanted(on, testLaunch: false));
        Assert.False(NativeTaskbarGuard.Wanted(on, testLaunch: true));
        Assert.False(NativeTaskbarGuard.Wanted(on with { Enabled = false }, false));
        Assert.False(NativeTaskbarGuard.Wanted(on with { HideNativeTaskbar = false }, false));
    }

    [Fact]
    public void RestoreRunsSafelyFromManyThreads()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel);
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        _ = guard.Hide();
        Parallel.For(0, 16, _ => guard.Restore());
        Assert.Equal(1, taskbar.Calls.Count(c => c.StartsWith("show", StringComparison.Ordinal)));
        Assert.False(guard.IsHidden);
    }

    [Theory]
    [InlineData("--restore-taskbar", true, false)]
    [InlineData("--restore-shell", false, true)]
    [InlineData("--restore-taskbar --restore-shell", true, true)]
    [InlineData("--data-dir C:\\d --restore-taskbar", true, false)]
    [InlineData("", false, false)]
    [InlineData("--restore-taskbarx", false, false)]
    public void TheRestoreSwitchesAreReadInEveryLaunch(string args, bool taskbar, bool shell)
    {
        var switches = LaunchArguments.Parse(args);
        Assert.Equal(taskbar, switches.RestoreTaskbar);
        Assert.Equal(shell, switches.RestoreShell);
        Assert.Equal(taskbar || shell, switches.RestoresTaskbar);
        Assert.False(switches.IsTestLaunch);
    }

    private sealed class FakeTaskbar(InMemoryTaskbarSentinel? sentinel) : INativeTaskbarVisibility
    {
        private readonly object _gate = new();

        public List<string> Calls { get; } = [];

        public int Hide() => Record("hide");

        public int Show() => Record("show");

        private int Record(string verb)
        {
            lock (_gate)
            {
                Calls.Add($"{verb} marked={sentinel?.IsSet == true}");
            }
            return 2;
        }
    }
}
