using Flash.Core;
using Flash.Kit.Apps;
using Flash.Kit.Windowing;
using Placement = Flash.Core.WindowPlacement;

namespace Flash.Kit.Tests;

/// <summary>Saved layout restore with launching: missing apps start, their windows are awaited against one bounded
/// deadline without blocking, then placed; failures are skipped and the status line keeps its wording.</summary>
public sealed class WindowLayoutLaunchTests
{
    private static readonly WindowScreen _screen = new(new WindowRect(0, 0, 1920, 1080), new WindowRect(0, 0, 1920, 1040), 1.0);

    private sealed class FakeDriver(IEnumerable<LayoutWindow> windows) : ILayoutWindowDriver
    {
        public List<LayoutWindow> Open { get; } = windows.ToList();

        // Windows that appear once the list has been read that many more times.
        public List<(int AfterListings, LayoutWindow Window)> Pending { get; } = [];

        public int Listings { get; private set; }

        public List<nint> Moved { get; } = [];

        public IReadOnlyList<WindowScreen> Screens() => [_screen];

        public IReadOnlyList<LayoutWindow> Windows()
        {
            Listings++;
            foreach (var due in Pending.Where(p => p.AfterListings < Listings).ToList())
            {
                Open.Add(due.Window);
                _ = Pending.Remove(due);
            }
            return Open.ToList();
        }

        public WindowRect? Move(nint handle, WindowRect frame)
        {
            Moved.Add(handle);
            return frame;
        }

        public bool Minimize(nint handle) => true;
    }

    private sealed class FakeLauncher(FakeDriver driver) : ILayoutAppLauncher
    {
        public List<string> Launched { get; } = [];
        public HashSet<string> Refuse { get; } = new(StringComparer.OrdinalIgnoreCase);
        public HashSet<string> Throw { get; } = new(StringComparer.OrdinalIgnoreCase);

        // The window an app opens, and how many listings later it shows.
        public Dictionary<string, (int AfterListings, nint Handle)> Opens { get; } = new(StringComparer.OrdinalIgnoreCase);

        public Task<bool> LaunchAsync(string appId, CancellationToken cancel)
        {
            Launched.Add(appId);
            if (Throw.Contains(appId))
            {
                throw new InvalidOperationException("launch failed");
            }
            if (Refuse.Contains(appId))
            {
                return Task.FromResult(false);
            }
            if (Opens.TryGetValue(appId, out var open))
            {
                driver.Pending.Add((driver.Listings + open.AfterListings, new LayoutWindow(open.Handle, appId, new WindowRect(100, 100, 400, 300))));
            }
            return Task.FromResult(true);
        }
    }

    private sealed class FakeDelay
    {
        public List<TimeSpan> Waits { get; } = [];

        public Task Wait(TimeSpan span, CancellationToken cancel)
        {
            cancel.ThrowIfCancellationRequested();
            Waits.Add(span);
            return Task.CompletedTask;
        }
    }

    private static readonly LayoutLaunchOptions _options = new(TimeSpan.FromSeconds(2), TimeSpan.FromMilliseconds(250), TimeSpan.FromMilliseconds(400));

    private static WindowLayout Layout(params string[] apps) =>
        new(3, "windows:layout:3", "Saved Layout", WindowLayoutOthers.Leave, apps.Select(a => new WindowLayoutEntry(a, 0)).ToList());

    private static Placement Place(WindowRequest r) =>
        new(0, new WindowRect(r.Entry * 100, 0, 800, 600), WindowPlacementFlags.None);

    private static Task<LayoutRestoreResult> Run(WindowLayout layout, FakeDriver driver, FakeLauncher launcher, FakeDelay delay, string? own = null) =>
        WindowLayoutLaunch.ApplyAsync(layout, driver, Place, own, launcher, _options, delay.Wait, TestContext.Current.CancellationToken);

    [Fact]
    public async Task AMissingAppIsLaunchedAwaitedAndPlaced()
    {
        var driver = new FakeDriver([new(1, "code.exe", new WindowRect(5, 5, 400, 300))]);
        var launcher = new FakeLauncher(driver);
        launcher.Opens["msedge.exe"] = (3, 9);
        var delay = new FakeDelay();

        var result = await Run(Layout("code.exe", "msedge.exe"), driver, launcher, delay);

        Assert.Equal(["msedge.exe"], launcher.Launched);
        Assert.Equal(2, result.Placed);
        Assert.Equal(1, result.Launched);
        Assert.Equal(0, result.TimedOut);
        Assert.Contains((nint)9, driver.Moved);
        Assert.Equal("Placed 2 of 2 windows", result.Message);
        // Three quarter-second waits for the window, then one settle.
        Assert.Equal([.. Enumerable.Repeat(TimeSpan.FromMilliseconds(250), 3), TimeSpan.FromMilliseconds(400)], delay.Waits);
    }

    [Fact]
    public async Task EachMissingAppStartsOnceAndRunningAppsAreNotStartedAgain()
    {
        var driver = new FakeDriver([new(1, "code.exe", new WindowRect(5, 5, 400, 300))]);
        var launcher = new FakeLauncher(driver);
        launcher.Opens["notepad.exe"] = (0, 7);
        launcher.Opens["Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"] = (1, 8);

        var result = await Run(Layout("code.exe", "code.exe", "notepad.exe", "NOTEPAD.EXE", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            driver, launcher, new FakeDelay());

        Assert.Equal(["notepad.exe", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"], launcher.Launched);
        Assert.Equal(2, result.Launched);
        // The second code.exe and second notepad entries have no window of their own to take.
        Assert.Equal(3, result.Placed);
        Assert.Equal("Placed 3 of 5 windows", result.Message);
    }

    [Fact]
    public async Task AnAppThatFailsToStartIsSkippedAndCounted()
    {
        var driver = new FakeDriver([new(1, "code.exe", new WindowRect(5, 5, 400, 300))]);
        var launcher = new FakeLauncher(driver);
        launcher.Refuse.Add("gone.exe");
        launcher.Throw.Add("broken.exe");
        var delay = new FakeDelay();

        var result = await Run(Layout("code.exe", "gone.exe", "broken.exe"), driver, launcher, delay);

        Assert.Equal(1, result.Placed);
        Assert.Equal(0, result.Launched);
        Assert.Equal(2, result.NotStarted);
        Assert.Empty(delay.Waits);
        Assert.Equal("Placed 1 of 3 windows", result.Message);
    }

    [Fact]
    public async Task AWindowThatNeverAppearsStopsTheWaitAtTheSharedDeadline()
    {
        var driver = new FakeDriver([]);
        var launcher = new FakeLauncher(driver);
        launcher.Opens["fast.exe"] = (1, 4);
        var delay = new FakeDelay();

        var result = await Run(Layout("slow.exe", "fast.exe"), driver, launcher, delay);

        Assert.Equal(2, result.Launched);
        Assert.Equal(1, result.TimedOut);
        Assert.Equal(1, result.Placed);
        // 2 s in quarter-second steps, and no settle after a timeout.
        Assert.Equal(8, delay.Waits.Count);
        Assert.All(delay.Waits, w => Assert.Equal(TimeSpan.FromMilliseconds(250), w));
    }

    [Fact]
    public async Task NothingMissingMeansNoLaunchAndNoWait()
    {
        var driver = new FakeDriver([new(1, "code.exe", new WindowRect(5, 5, 400, 300))]);
        var launcher = new FakeLauncher(driver);
        var delay = new FakeDelay();

        var result = await Run(Layout("code.exe"), driver, launcher, delay);

        Assert.Empty(launcher.Launched);
        Assert.Empty(delay.Waits);
        Assert.Equal(new LayoutRestoreResult(1, 1), result);
    }

    [Fact]
    public async Task FlashItselfIsNeverLaunched()
    {
        var driver = new FakeDriver([]);
        var launcher = new FakeLauncher(driver);

        var result = await Run(Layout("Flash_abc!Flash"), driver, launcher, new FakeDelay(), own: "flash_ABC!flash");

        Assert.Empty(launcher.Launched);
        Assert.Equal(0, result.Placed);
    }

    [Fact]
    public async Task CancellingTheWaitPlacesNothing()
    {
        var driver = new FakeDriver([new(1, "code.exe", new WindowRect(5, 5, 400, 300))]);
        var launcher = new FakeLauncher(driver);
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(TestContext.Current.CancellationToken);
        var delay = new FakeDelay();
        Task Cancelling(TimeSpan span, CancellationToken token)
        {
            cancel.Cancel();
            return delay.Wait(span, token);
        }

        await Assert.ThrowsAnyAsync<OperationCanceledException>(() =>
            WindowLayoutLaunch.ApplyAsync(Layout("code.exe", "slow.exe"), driver, Place, null, launcher, _options, Cancelling, cancel.Token));
        Assert.Empty(driver.Moved);
    }

    [Fact]
    public void MissingAppsAreDistinctInLayoutOrder()
    {
        var windows = new List<LayoutWindow> { new(1, "CODE.exe", new WindowRect(0, 0, 10, 10)) };
        Assert.Equal(["b.exe", "a.exe"], WindowLayoutLaunch.MissingApps(Layout("code.exe", "b.exe", "a.exe", "B.EXE", ""), windows, null));
    }

    [Fact]
    public void LaunchIdsResolveThroughTheCatalog()
    {
        var catalog = new List<AppEntry>
        {
            new("Microsoft.VisualStudioCode", "Visual Studio Code", AppKind.Classic, @"C:\Apps\Code\Code.exe", 0, "1"),
            new(@"{6D809377-6AF0-444B-8957-A3773F02200E}\Notepad++\notepad++.exe", "Notepad++", AppKind.Classic, @"C:\Program Files\Notepad++\notepad++.exe", 0, "1"),
            new("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", AppKind.Packaged, null, 0, "1"),
        };

        Assert.Equal("Microsoft.VisualStudioCode", WindowLayoutLaunch.ResolveLaunchId("code.exe", catalog));
        Assert.Equal(@"{6D809377-6AF0-444B-8957-A3773F02200E}\Notepad++\notepad++.exe", WindowLayoutLaunch.ResolveLaunchId("notepad++.exe", catalog));
        Assert.Equal("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", WindowLayoutLaunch.ResolveLaunchId("microsoft.windowscalculator_8wekyb3d8bbwe!app", catalog));
        Assert.Equal("Contoso.App_123!Main", WindowLayoutLaunch.ResolveLaunchId("Contoso.App_123!Main", catalog));
        Assert.Null(WindowLayoutLaunch.ResolveLaunchId("unknown.exe", catalog));
        Assert.Null(WindowLayoutLaunch.ResolveLaunchId(" ", catalog));
    }
}
