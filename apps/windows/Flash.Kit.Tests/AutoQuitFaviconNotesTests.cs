using Flash.Core;
using Flash.Kit.Apps;
using Flash.Kit.Icons;
using Flash.Kit.Notes;
using FlashCore = Flash.Core.Core;

namespace Flash.Kit.Tests;

/// <summary>v0.1.4 parity: Auto-Quit's planner and monitor, Quicklink favicons, and the Notes window's daily
/// note, moved-down checked tasks and screen-sharing switch.</summary>
public sealed class AutoQuitFaviconNotesTests
{
    private const long Minute = 60_000;

    private sealed class FakeApps : IRunningAppsSource
    {
        public List<IdleAppCandidate> Apps { get; } = [];

        public string? Front { get; set; }

        public List<string> Closed { get; } = [];

        public bool Accepts { get; set; } = true;

        public IReadOnlyList<IdleAppCandidate> RunningApps() => Apps.ToList();

        public string? FrontmostAppId() => Front;

        public bool RequestClose(IdleAppCandidate app)
        {
            Closed.Add(app.AppId);
            return Accepts;
        }
    }

    private static AutoQuitSettings On(int minutes = 30, string[]? excluded = null, Dictionary<string, int>? timeouts = null) => new()
    {
        IsEnabled = true,
        IdleMinutes = minutes,
        ExcludedApps = new HashSet<string>(excluded ?? [], StringComparer.OrdinalIgnoreCase),
        AppTimeouts = new Dictionary<string, int>(timeouts ?? [], StringComparer.OrdinalIgnoreCase),
    };

    [Fact]
    public void PlannerProtectsFlashFrontShellExcludedAndWindowless()
    {
        var apps = new List<IdleAppCandidate>
        {
            new("notepad.exe", 10),
            new("code.exe", 11),
            new("flash.exe", 12),
            new("explorer.exe", 13),
            new("spotify.exe", 14),
            new("tray.exe", 15, IsRegular: false),
            new("mine.exe", 99),
        };
        var seen = apps.ToDictionary(a => a.AppId, _ => 0L, StringComparer.OrdinalIgnoreCase);
        var quit = IdleAppPlanner.AppsToQuit(apps, seen, 31 * Minute, On(excluded: ["SPOTIFY.EXE"]), "Flash.exe", 99, frontmost: "code.exe");
        Assert.Equal(["notepad.exe"], quit.Select(a => a.AppId));
        Assert.Empty(IdleAppPlanner.AppsToQuit(apps, seen, 31 * Minute, new AutoQuitSettings(), null, 0, null));
    }

    [Fact]
    public void PlannerUsesPerAppTimeoutsAndSkipsUnseenApps()
    {
        var apps = new List<IdleAppCandidate> { new("a.exe", 1), new("b.exe", 2), new("c.exe", 3) };
        var seen = new Dictionary<string, long>(StringComparer.OrdinalIgnoreCase) { ["a.exe"] = 0, ["b.exe"] = 0 };
        var settings = On(minutes: 30, timeouts: new() { ["a.exe"] = 5 });
        Assert.Equal(["a.exe"], IdleAppPlanner.AppsToQuit(apps, seen, 6 * Minute, settings, null, 0, null).Select(a => a.AppId));
        Assert.Equal(["a.exe", "b.exe"], IdleAppPlanner.AppsToQuit(apps, seen, 30 * Minute, settings, null, 0, null).Select(a => a.AppId));
    }

    [Fact]
    public void SettingsFromFragmentsDropBadTimeouts()
    {
        var s = AutoQuitSettings.FromFragments("true", "45", "[\"Notepad.exe\"]", "{ \"a.exe\" = \"10\", \"b.exe\" = \"zero\", \"c.exe\" = \"-1\" }");
        Assert.True(s.IsEnabled);
        Assert.Equal(45, s.IdleMinutes);
        Assert.Contains("notepad.exe", s.ExcludedApps);
        Assert.Equal(10 * Minute, s.TimeoutMs("A.EXE"));
        Assert.Equal(45 * Minute, s.TimeoutMs("b.exe"));
        var defaults = AutoQuitSettings.FromFragments(null, null, null, null);
        Assert.False(defaults.IsEnabled);
        Assert.Equal(AutoQuitSettings.DefaultIdleMinutes, defaults.IdleMinutes);
    }

    [Fact]
    public void MonitorTicksOnlyWhileOnAndClosesGentlyOncePerTimeout()
    {
        var now = 0L;
        var apps = new FakeApps();
        apps.Apps.Add(new("notepad.exe", 10));
        apps.Accepts = false;
        var timers = new FakeTimers();
        var monitor = new IdleAppMonitor(apps, timers, () => now, "flash.exe", 1);
        Assert.False(monitor.IsTicking);
        Assert.Empty(timers.All);

        monitor.Apply(On(minutes: 1));
        Assert.True(monitor.IsTicking);
        Assert.Equal(IdleAppMonitor.Tick, Assert.Single(timers.Live).Delay);

        now = Minute;
        timers.FireAll();
        Assert.Equal(["notepad.exe"], apps.Closed);
        Assert.Equal(0, monitor.QuitCount);
        Assert.True(monitor.IsTicking);

        // A refused close (a save prompt) restarts the clock: no request on the very next tick.
        now = Minute + Minute / 2;
        timers.FireAll();
        Assert.Single(apps.Closed);
        now = 2 * Minute;
        timers.FireAll();
        Assert.Equal(2, apps.Closed.Count);

        monitor.Apply(new AutoQuitSettings());
        Assert.False(monitor.IsTicking);
        Assert.Empty(timers.Live);
        Assert.Empty(monitor.LastActive);
    }

    [Fact]
    public void MonitorActivationAndResumeRestartClocks()
    {
        var now = 0L;
        var apps = new FakeApps();
        apps.Apps.Add(new("notepad.exe", 10));
        var monitor = new IdleAppMonitor(apps, new FakeTimers(), () => now, null, 1);
        monitor.Activated("notepad.exe");
        Assert.Empty(monitor.LastActive);
        monitor.Apply(On(minutes: 1));
        now = 50_000;
        monitor.Activated("notepad.exe");
        now = 90_000;
        monitor.Check();
        Assert.Empty(apps.Closed);
        now = 10 * Minute;
        monitor.Resumed();
        monitor.Check();
        Assert.Empty(apps.Closed);
        now = 11 * Minute;
        monitor.Check();
        Assert.Equal(["notepad.exe"], apps.Closed);
        Assert.Equal(1, monitor.QuitCount);
    }

    [Fact]
    public void MonitorForgetsAppsThatQuitAndNeverClosesTheFrontApp()
    {
        var now = 0L;
        var apps = new FakeApps { Front = "code.exe" };
        apps.Apps.Add(new("code.exe", 10));
        apps.Apps.Add(new("gone.exe", 11));
        var monitor = new IdleAppMonitor(apps, new FakeTimers(), () => now, null, 1);
        monitor.Apply(On(minutes: 1));
        apps.Apps.RemoveAt(1);
        now = 2 * Minute;
        monitor.Check();
        Assert.Empty(apps.Closed);
        Assert.Equal(["code.exe"], monitor.LastActive.Keys);
    }

    [Fact]
    public void MonitorRestartsClocksAfterALongGapInsteadOfClosingEverything()
    {
        var now = 0L;
        var apps = new FakeApps();
        apps.Apps.Add(new("notepad.exe", 10));
        apps.Apps.Add(new("paint.exe", 11));
        var monitor = new IdleAppMonitor(apps, new FakeTimers(), () => now, null, 1);
        monitor.Apply(On(minutes: 1));
        // The machine slept for an hour and nobody called Resumed: the first pass after it closes nothing.
        now = 60 * Minute;
        monitor.Check();
        Assert.Empty(apps.Closed);
        Assert.All(monitor.LastActive.Values, v => Assert.Equal(now, v));
        now += Minute;
        monitor.Check();
        Assert.Equal(["notepad.exe", "paint.exe"], apps.Closed);
    }

    [Theory]
    [InlineData("", null)]
    [InlineData("  rust lang \r\nsecond line", "rust lang")]
    [InlineData("a\tb", "ab")]
    public void QuicklinkPrefillKeepsTheFirstCleanLine(string selection, string? expected) =>
        Assert.Equal(expected, QuicklinkPrefill.Clean(selection));

    [Fact]
    public void QuicklinkPrefillCutsToTheCoresLimitOnAWholeCharacter()
    {
        var text = QuicklinkPrefill.Clean(new string('é', 600));
        Assert.Equal(QuicklinkPrefill.MaxBytes / 2, text!.Length);
        Assert.True(System.Text.Encoding.UTF8.GetByteCount(text) <= QuicklinkPrefill.MaxBytes);
    }

    [Theory]
    [InlineData("https://github.com/search?q={query}", "github.com")]
    [InlineData("http://user:pw@Docs.Example.org:8080/x", "docs.example.org")]
    [InlineData("https://192.168.1.10/{query}", null)]
    [InlineData("https://10.0.0.1", null)]
    [InlineData("https://localhost:3000", null)]
    [InlineData("https://printer.local/", null)]
    [InlineData("https://nas.lan/", null)]
    [InlineData("https://[::1]/", null)]
    [InlineData("https://intranet/", null)]
    [InlineData("file:///C:/x", null)]
    [InlineData("https://{query}.example.com", null)]
    public void FaviconHostAllowsOnlyPublicNames(string template, string? host) =>
        Assert.Equal(host, FaviconHost.FromTemplate(template));

    [Fact]
    public void FaviconFileNameIsTheHostsSha256()
    {
        var name = FaviconHost.FileName("github.com");
        Assert.Equal(64 + 4, name.Length);
        Assert.EndsWith(".png", name, StringComparison.Ordinal);
        Assert.DoesNotContain("github", name, StringComparison.Ordinal);
        Assert.Equal(Convert.ToHexStringLower(System.Security.Cryptography.SHA256.HashData("github.com"u8.ToArray())) + ".png", name);
    }

    [Fact]
    public void FaviconProvidersParseAndBuildRequests()
    {
        Assert.Equal(FaviconProvider.Off, FaviconProviders.Parse(null));
        Assert.Equal(FaviconProvider.Google, FaviconProviders.Parse("google"));
        Assert.Null(FaviconProviders.RequestUri(FaviconProvider.Off, "a.com"));
        Assert.Equal("https://icons.duckduckgo.com/ip3/a.com.ico", FaviconProviders.RequestUri(FaviconProvider.DuckDuckGo, "a.com")!.ToString());
        Assert.Contains("domain=a.com", FaviconProviders.RequestUri(FaviconProvider.Google, "a.com")!.ToString(), StringComparison.Ordinal);
    }

    private sealed class CountingFetcher : IFaviconFetcher
    {
        public List<Uri> Asked { get; } = [];

        public byte[]? Answer { get; set; } = [1, 2, 3];

        public Task<byte[]?> FetchAsync(Uri uri)
        {
            lock (Asked)
            {
                Asked.Add(uri);
            }
            return Task.FromResult(Answer);
        }
    }

    private sealed class EchoPng : IFaviconTranscoder
    {
        public Task<byte[]?> ToPngAsync(byte[] data) => Task.FromResult<byte[]?>(data);
    }

    [Fact]
    public async Task FaviconCacheFetchesNothingWhileOff()
    {
        using var dir = new Scratch("favicons-off");
        var fetcher = new CountingFetcher();
        var cache = new FaviconCache(dir.Path, fetcher, new EchoPng(), a => a());
        Assert.Null(cache.PngFor("https://github.com"));
        await cache.SettleAsync();
        Assert.Empty(fetcher.Asked);
        Assert.Equal(0, cache.LoadCount);
        Assert.Empty(Directory.GetFiles(dir.Path));
    }

    [Fact]
    public async Task FaviconCacheLoadsOnceStoresHashedFileAndServesFromMemory()
    {
        using var dir = new Scratch("favicons-on");
        var fetcher = new CountingFetcher();
        var cache = new FaviconCache(dir.Path, fetcher, new EchoPng(), a => a()) { Provider = FaviconProvider.DuckDuckGo };
        var ready = 0;
        cache.ImageReady += () => ready++;
        Assert.Null(cache.PngFor("https://github.com/{query}"));
        Assert.Null(cache.PngFor("https://github.com/other"));
        Assert.Null(cache.PngFor("https://192.168.0.1/"));
        await cache.SettleAsync();
        Assert.Single(fetcher.Asked);
        Assert.Equal(1, ready);
        Assert.Equal([1, 2, 3], cache.PngFor("https://github.com"));
        Assert.True(File.Exists(Path.Combine(dir.Path, FaviconHost.FileName("github.com"))));

        var second = new FaviconCache(dir.Path, fetcher, new EchoPng(), a => a()) { Provider = FaviconProvider.Google };
        _ = second.PngFor("https://github.com");
        await second.SettleAsync();
        Assert.Single(fetcher.Asked);
        Assert.Equal([1, 2, 3], second.PngFor("https://github.com"));
    }

    [Fact]
    public async Task FaviconCacheRemembersFailuresUntilTheProviderChanges()
    {
        using var dir = new Scratch("favicons-fail");
        var fetcher = new CountingFetcher { Answer = null };
        var cache = new FaviconCache(dir.Path, fetcher, new EchoPng(), a => a()) { Provider = FaviconProvider.Google };
        _ = cache.PngFor("https://example.com");
        await cache.SettleAsync();
        _ = cache.PngFor("https://example.com");
        await cache.SettleAsync();
        Assert.Single(fetcher.Asked);
        cache.Provider = FaviconProvider.DuckDuckGo;
        _ = cache.PngFor("https://example.com");
        await cache.SettleAsync();
        Assert.Equal(2, fetcher.Asked.Count);
    }

    private sealed class MemorySettings : INotesSettings
    {
        public Dictionary<string, string> Values { get; } = new(StringComparer.Ordinal);

        public bool Refuse { get; set; }

        public string? Read(string key) => Values.GetValueOrDefault(key);

        public void Write(string key, string fragment)
        {
            if (Refuse)
            {
                throw new FlashException(FlashErrorKind.InvalidArgument, "no", "");
            }
            Values[key] = fragment;
        }
    }

    private static FlashTaskItem Item(string id, bool done) =>
        new(id, id, "", FlashTaskPriorityLevel.None, "", done, 0, 0, 0);

    [Fact]
    public void CheckedTasksMoveDownOnlyWhenOn()
    {
        var tasks = new List<FlashTaskItem> { Item("a", true), Item("b", false), Item("c", true), Item("d", false) };
        Assert.Equal(["b", "d"], NotesWindowModel.OrderedForAll(tasks, moveCheckedDown: false).Select(t => t.Id));
        Assert.Equal(["b", "d", "a", "c"], NotesWindowModel.OrderedForAll(tasks, moveCheckedDown: true).Select(t => t.Id));
    }

    [Fact]
    public void NotesSwitchesPersistAndRaiseTheAffinityChange()
    {
        using var dir = new Scratch("notes-m1-switches");
        using var core = new FlashCore(new CoreConfig { DataDir = dir.Path, OnEvent = _ => { }, Features2 = CoreFeatures2.Notes });
        var settings = new MemorySettings();
        var model = new NotesWindowModel(new NotesWindowDeps(new CoreNotes(core), new FakeTimers(), () => DateTime.Now, (_, _) => System.Threading.Tasks.Task.FromResult(true), settings));
        var affinity = new List<bool>();
        model.HideWhenSharingChanged += affinity.Add;
        settings.Values[NotesWindowModel.HideWhenSharingKey] = "true";
        model.ReloadSettings();
        Assert.True(model.HideWhenSharing);
        model.SetHideWhenSharing(false);
        Assert.Equal("false", settings.Values[NotesWindowModel.HideWhenSharingKey]);
        Assert.Equal([true, false], affinity);

        model.SetMoveCheckedTasksDown(true);
        Assert.True(model.MoveCheckedTasksDown);
        settings.Refuse = true;
        model.SetMoveCheckedTasksDown(false);
        Assert.True(model.MoveCheckedTasksDown);
        Assert.Equal("Could not save the setting.", model.StatusMessage);
    }

    [Fact]
    public void AllFilterKeepsCompletedTasksAtTheBottomWhenOn()
    {
        using var dir = new Scratch("notes-m1-all");
        using var core = new FlashCore(new CoreConfig { DataDir = dir.Path, OnEvent = _ => { }, Features2 = CoreFeatures2.Notes });
        var notes = new CoreNotes(core);
        var done = notes.TasksSave(new TaskDraft("", "Done", "", FlashTaskPriorityLevel.None, "", true));
        _ = notes.TasksSave(new TaskDraft("", "Open", "", FlashTaskPriorityLevel.None, "", false));
        var settings = new MemorySettings();
        var model = new NotesWindowModel(new NotesWindowDeps(notes, new FakeTimers(), () => DateTime.Now, (_, _) => System.Threading.Tasks.Task.FromResult(true), settings));
        model.Reload();
        model.SetFilter(TaskFilter.All);
        Assert.Equal(["Open"], model.FilteredTasks.Select(t => t.Title));
        model.SetMoveCheckedTasksDown(true);
        Assert.Equal(["Open", "Done"], model.FilteredTasks.Select(t => t.Title));
        Assert.Equal(done, model.FilteredTasks[^1].Id);
        Assert.Equal(1, model.TaskCount(TaskFilter.All));
    }

    [Fact]
    public void DailyNoteIsCreatedOnceAndReopened()
    {
        using var dir = new Scratch("notes-m1-daily");
        using var core = new FlashCore(new CoreConfig { DataDir = dir.Path, OnEvent = _ => { }, Features2 = CoreFeatures2.Notes });
        var notes = new CoreNotes(core);
        var day = new DateTime(2026, 12, 12, 9, 0, 0, DateTimeKind.Local);
        var model = new NotesWindowModel(new NotesWindowDeps(notes, new FakeTimers(), () => day, (_, _) => System.Threading.Tasks.Task.FromResult(true)));
        model.Reload();
        model.OpenOrCreateDailyNote();
        var id = Assert.IsType<string>(model.SelectedNoteId);
        Assert.Equal("2026-12-12", model.DraftTitle);
        Assert.Equal(NotesTab.Notes, model.ActiveTab);
        model.ShowTab(NotesTab.Tasks);
        model.OpenOrCreateDailyNote();
        Assert.Equal(id, model.SelectedNoteId);
        Assert.Equal(NotesTab.Notes, model.ActiveTab);
        Assert.Single(notes.NotesList(), n => n.Title == "2026-12-12");
        model.FlushAutosave();
    }
}
