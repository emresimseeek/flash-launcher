using Flash.Core;
using Flash.Kit.Windowing;
using Placement = Flash.Core.WindowPlacement;

namespace Flash.Kit.Tests;

/// <summary>Saved layout restore: entry-to-window matching, monitor-aware frames from the real core, read-back,
/// the minimize-others option and the status line.</summary>
public sealed class WindowLayoutRestoreTests
{
    private static readonly WindowScreen _left = new(new WindowRect(0, 0, 1920, 1080), new WindowRect(0, 0, 1920, 1040), 1.0);
    private static readonly WindowScreen _right = new(new WindowRect(1920, 0, 2560, 1440), new WindowRect(1920, 0, 2560, 1400), 1.5);

    private sealed class FakeDriver(IReadOnlyList<WindowScreen> screens, IEnumerable<LayoutWindow> windows) : ILayoutWindowDriver
    {
        public Dictionary<nint, WindowRect> Frames { get; } = windows.ToDictionary(w => w.Handle, w => w.Frame);
        public List<LayoutWindow> Open { get; } = windows.ToList();
        public HashSet<nint> Refuse { get; } = [];
        public Dictionary<nint, WindowRect> Snap { get; } = [];
        public List<nint> Minimized { get; } = [];
        public List<nint> Moved { get; } = [];

        public IReadOnlyList<WindowScreen> Screens() => screens;

        public IReadOnlyList<LayoutWindow> Windows() => Open;

        public WindowRect? Move(nint handle, WindowRect frame)
        {
            Moved.Add(handle);
            if (Refuse.Contains(handle))
            {
                return null;
            }
            Frames[handle] = Snap.TryGetValue(handle, out var snapped) ? snapped : frame;
            return Frames[handle];
        }

        public bool Minimize(nint handle)
        {
            Minimized.Add(handle);
            return true;
        }
    }

    private static WindowLayout Layout(WindowLayoutOthers others, params (string App, uint Display)[] entries) =>
        new(7, "windows:layout:7", "Saved Layout 1", others, entries.Select(e => new WindowLayoutEntry(e.App, e.Display)).ToList());

    // Places entry i at a fixed spot on the display slot it names, like the core would.
    private static Placement FakePlace(WindowRequest r, WindowLayout layout)
    {
        var entry = layout.Entries[(int)r.Entry];
        var screen = r.Screens[(int)Math.Min(entry.Display, (uint)r.Screens.Count - 1)].Visible;
        var frame = new WindowRect(screen.X + (r.Entry * 10), screen.Y, screen.Width / 2, screen.Height);
        var flags = frame == r.Window ? WindowPlacementFlags.Unchanged : WindowPlacementFlags.None;
        return new Placement(entry.Display, frame, flags);
    }

    [Fact]
    public void EachEntryTakesItsAppsNthWindowInZOrder()
    {
        var driver = new FakeDriver([_left, _right], [
            new(1, "code.exe", new WindowRect(5, 5, 400, 300)),
            new(2, "msedge.exe", new WindowRect(50, 50, 400, 300)),
            new(3, "code.exe", new WindowRect(60, 60, 400, 300)),
        ]);
        var layout = Layout(WindowLayoutOthers.Leave, ("CODE.EXE", 0), ("code.exe", 1), ("msedge.exe", 1));
        var result = WindowLayoutRestore.Apply(layout, driver, r => FakePlace(r, layout), ownAppId: null);

        Assert.Equal(new LayoutRestoreResult(3, 3), result);
        Assert.Equal([1, 3, 2], driver.Moved);
        Assert.Equal(new WindowRect(0, 0, 960, 1040), driver.Frames[1]);
        Assert.Equal(new WindowRect(1930, 0, 1280, 1400), driver.Frames[3]);
        Assert.Equal("Placed 3 of 3 windows", result.Message);
    }

    [Fact]
    public void MissingAppsAndExtraEntriesAreSkippedAndNothingIsLaunched()
    {
        var driver = new FakeDriver([_left], [new(1, "code.exe", new WindowRect(5, 5, 400, 300))]);
        var layout = Layout(WindowLayoutOthers.Leave, ("code.exe", 0), ("code.exe", 0), ("spotify.exe", 0));
        var result = WindowLayoutRestore.Apply(layout, driver, r => FakePlace(r, layout), null);

        Assert.Equal(1, result.Placed);
        Assert.Equal(3, result.Total);
        Assert.Equal([1], driver.Moved);
        Assert.Equal("Placed 1 of 3 windows", result.Message);
    }

    [Fact]
    public void FlashsOwnWindowsAreNeverMovedOrMinimized()
    {
        var driver = new FakeDriver([_left], [
            new(9, "flashlauncher.flash_abc!flash", new WindowRect(5, 5, 400, 300)),
            new(1, "code.exe", new WindowRect(5, 5, 400, 300)),
        ]);
        var layout = Layout(WindowLayoutOthers.Minimize, ("FlashLauncher.Flash_abc!Flash", 0), ("code.exe", 0));
        var result = WindowLayoutRestore.Apply(layout, driver, r => FakePlace(r, layout), "FlashLauncher.Flash_abc!Flash");

        Assert.Equal(1, result.Placed);
        Assert.DoesNotContain((nint)9, driver.Moved);
        Assert.DoesNotContain((nint)9, driver.Minimized);
    }

    [Fact]
    public void AWindowThatRefusesOrLandsElsewhereIsNotCounted()
    {
        var driver = new FakeDriver([_left], [
            new(1, "a.exe", new WindowRect(5, 5, 400, 300)),
            new(2, "b.exe", new WindowRect(5, 5, 400, 300)),
            new(3, "c.exe", new WindowRect(5, 5, 400, 300)),
        ]);
        driver.Refuse.Add(1);
        // A minimum size the app enforces: the window stays wider than the target.
        driver.Snap[2] = new WindowRect(10, 0, 1200, 1040);
        // Rounding within the tolerance still counts.
        driver.Snap[3] = new WindowRect(21, 1, 960, 1039);
        var layout = Layout(WindowLayoutOthers.Leave, ("a.exe", 0), ("b.exe", 0), ("c.exe", 0));
        var result = WindowLayoutRestore.Apply(layout, driver, r => FakePlace(r, layout), null);

        Assert.Equal(1, result.Placed);
        Assert.Equal("Placed 1 of 3 windows", result.Message);
    }

    [Fact]
    public void AnEntryTheCoreRefusesIsSkippedAndTheRestGoOn()
    {
        var driver = new FakeDriver([_left], [
            new(1, "a.exe", new WindowRect(5, 5, 400, 300)),
            new(2, "b.exe", new WindowRect(5, 5, 400, 300)),
        ]);
        var layout = Layout(WindowLayoutOthers.Leave, ("a.exe", 0), ("b.exe", 0));
        var result = WindowLayoutRestore.Apply(layout, driver, r => r.Entry == 0
            ? throw new FlashException(FlashErrorKind.NotFound, "window layout entry", "")
            : FakePlace(r, layout), null);

        Assert.Equal(new LayoutRestoreResult(1, 2), result);
        Assert.Equal([2], driver.Moved);
    }

    [Fact]
    public void AnUnchangedWindowCountsWithoutAMoveButAMinimizedOneIsRestored()
    {
        var layout = Layout(WindowLayoutOthers.Leave, ("a.exe", 0), ("b.exe", 0));
        var driver = new FakeDriver([_left], [
            new(1, "a.exe", new WindowRect(0, 0, 960, 1040)),
            new(2, "b.exe", new WindowRect(10, 0, 960, 1040), IsMinimized: true),
        ]);
        var result = WindowLayoutRestore.Apply(layout, driver, r => FakePlace(r, layout), null);

        Assert.Equal(2, result.Placed);
        Assert.Equal([2], driver.Moved);
    }

    [Fact]
    public void MinimizeOthersTouchesOnlyUnplacedWindowsOnUsedScreens()
    {
        var driver = new FakeDriver([_left, _right], [
            new(1, "a.exe", new WindowRect(5, 5, 400, 300)),
            new(2, "notes.exe", new WindowRect(100, 100, 400, 300)),
            new(3, "mail.exe", new WindowRect(2000, 100, 400, 300)),
            new(4, "old.exe", new WindowRect(200, 200, 400, 300), IsMinimized: true),
        ]);
        var layout = Layout(WindowLayoutOthers.Minimize, ("a.exe", 0));
        var result = WindowLayoutRestore.Apply(layout, driver, r => FakePlace(r, layout), null);

        Assert.Equal(new LayoutRestoreResult(1, 1, 1), result);
        Assert.Equal([2], driver.Minimized);
    }

    [Fact]
    public void LeaveOthersAndNothingPlacedMinimizeNothing()
    {
        var driver = new FakeDriver([_left], [new(2, "notes.exe", new WindowRect(100, 100, 400, 300))]);
        var minimizeButNonePlaced = Layout(WindowLayoutOthers.Minimize, ("gone.exe", 0));
        Assert.Equal(0, WindowLayoutRestore.Apply(minimizeButNonePlaced, driver, r => FakePlace(r, minimizeButNonePlaced), null).Minimized);
        var leave = Layout(WindowLayoutOthers.Leave, ("notes.exe", 0));
        Assert.Equal(0, WindowLayoutRestore.Apply(leave, driver, r => FakePlace(r, leave), null).Minimized);
        Assert.Empty(driver.Minimized);
    }

    [Fact]
    public void NoScreensOrNoEntriesPlaceNothing()
    {
        var layout = Layout(WindowLayoutOthers.Leave, ("a.exe", 0));
        var noScreens = new FakeDriver([], [new(1, "a.exe", new WindowRect(5, 5, 400, 300))]);
        Assert.Equal(new LayoutRestoreResult(0, 1), WindowLayoutRestore.Apply(layout, noScreens, r => FakePlace(r, layout), null));
        Assert.Empty(noScreens.Moved);
        var empty = Layout(WindowLayoutOthers.Leave);
        Assert.Equal("Placed 0 of 0 windows", WindowLayoutRestore.Apply(empty, noScreens, r => FakePlace(r, empty), null).Message);
    }

    [Theory]
    [InlineData("7", 7L)]
    [InlineData("0", null)]
    [InlineData("-3", null)]
    [InlineData("seven", null)]
    [InlineData("", null)]
    public void TheActionArgumentIsAPositiveLayoutId(string argument, long? expected) =>
        Assert.Equal(expected, WindowLayoutRestore.ParseId(argument));

    [Fact]
    public void TheMessageIsWordedAsOnTheMac()
    {
        Assert.Equal("Placed 1 of 1 window", WindowLayoutRestore.PlacedMessage(1, 1));
        Assert.Equal("Placed 2 of 5 windows", WindowLayoutRestore.PlacedMessage(2, 5));
    }

    [Fact]
    public void ScreenIndexPicksTheLargestOverlap()
    {
        Assert.Equal(0u, WindowLayoutRestore.ScreenIndex(new WindowRect(1800, 0, 200, 100), [_left, _right]));
        Assert.Equal(1u, WindowLayoutRestore.ScreenIndex(new WindowRect(1900, 0, 400, 100), [_left, _right]));
        Assert.Equal(0u, WindowLayoutRestore.ScreenIndex(new WindowRect(-5000, 0, 10, 10), [_left, _right]));
    }

    [Fact]
    public void ARealCoreLayoutRestoresAcrossTwoDisplaysWithTheirOwnScale()
    {
        using var scratch = new Scratch("layout-restore");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { }, Features = CoreFeatures.Windows | CoreFeatures.WindowLayouts });
        // Saved: an editor on the left half of display 0, a browser on the right half of display 1.
        var savedLeft = new WindowRect(0, 0, 960, 1040);
        var savedRight = new WindowRect(1920 + 1280, 0, 1280, 1400);
        var saved = core.SaveWindowLayout(new WindowLayoutDraft("Coding", [_left, _right],
            [new WindowLayoutDraftWindow("code.exe", savedLeft), new WindowLayoutDraftWindow("msedge.exe", savedRight)]));
        Assert.Equal(0u, saved.Dropped);
        var layout = Assert.Single(core.WindowLayouts());

        // Later both windows sit elsewhere on display 0; the browser is minimized.
        var driver = new FakeDriver([_left, _right], [
            new(10, "msedge.exe", new WindowRect(300, 300, 800, 600), IsMinimized: true),
            new(11, "code.exe", new WindowRect(100, 100, 800, 600)),
        ]);
        var result = WindowLayoutRestore.Apply(layout, driver, core.WindowPlace, null);

        Assert.Equal(new LayoutRestoreResult(2, 2), result);
        Assert.Equal(savedLeft, driver.Frames[11]);
        Assert.Equal(savedRight, driver.Frames[10]);

        // Restoring again leaves them be: the core answers Unchanged and nothing moves.
        driver.Moved.Clear();
        driver.Open[0] = driver.Open[0] with { Frame = driver.Frames[10], IsMinimized = false };
        driver.Open[1] = driver.Open[1] with { Frame = driver.Frames[11] };
        Assert.Equal(2, WindowLayoutRestore.Apply(layout, driver, core.WindowPlace, null).Placed);
        Assert.Empty(driver.Moved);
    }

    [Fact]
    public void ARealCoreRefusesAnUnknownLayoutWithoutStoppingTheRestore()
    {
        using var scratch = new Scratch("layout-restore-gone");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { }, Features = CoreFeatures.Windows | CoreFeatures.WindowLayouts });
        var ghost = Layout(WindowLayoutOthers.Leave, ("code.exe", 0));
        var driver = new FakeDriver([_left], [new(1, "code.exe", new WindowRect(5, 5, 400, 300))]);

        Assert.Equal(new LayoutRestoreResult(0, 1), WindowLayoutRestore.Apply(ghost, driver, core.WindowPlace, null));
        Assert.Empty(driver.Moved);
    }
}
