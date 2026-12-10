using Flash.Core;
using Flash.Kit.Files;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>Follows changes on demand: records the order of its calls and, unless told to wait, reports
/// started at once.</summary>
internal sealed class FakeWatch(List<string> order) : IWatchSource
{
    public string Name => "watch";

    public bool StartAtOnce { get; set; } = true;

    public Action? Pending { get; private set; }

    public RootSet? Roots { get; private set; }

    public SkipRules? Rules { get; private set; }

    public int Starts { get; private set; }

    public void Start(RootSet roots, SkipRules rules, Action started)
    {
        order.Add("watch start");
        Starts++;
        Roots = roots;
        Rules = rules;
        Pending = started;
        if (StartAtOnce)
        {
            started();
        }
    }

    public void Stop() => order.Add("watch stop");

    public List<IndexStatus> Statuses { get; } = [];

    public int Resumes { get; private set; }

    public void OnIndexStatus(IndexStatus status) => Statuses.Add(status);

    public void OnResume() => Resumes++;

    public void OnSessionChanged(SessionChange change) => order.Add($"session {change}");
}

internal sealed class FakeFunnel(List<string> order) : IChangeFunnel
{
    public int Cut { get; set; }

    public TimeSpan? Limit { get; private set; }

    public int DrainAndStop(TimeSpan limit)
    {
        order.Add("funnel drain");
        Limit = limit;
        return Cut;
    }
}

public sealed class FilesTests
{
    private static IndexStatus Status(IndexState state, ulong entries = 0, bool stale = false, bool discarded = false, bool truncated = false, ulong scanned = 0) =>
        new(state, 0, entries, scanned, 0, stale, discarded, truncated);

    private sealed class Rig
    {
        public List<string> Order { get; } = [];
        public List<string> Timing { get; } = [];
        public SettingsCore Core { get; } = new();
        public FakeWatch Watch { get; }
        public FakeFunnel Funnel { get; }
        public FilesStatus Status { get; } = new();
        public FileIndexController Controller { get; }

        public Rig(IndexStatus? at = null)
        {
            Core.Order = Order;
            Core.Status = at ?? Status(IndexState.Ready, 10);
            Watch = new FakeWatch(Order);
            Funnel = new FakeFunnel(Order);
            Controller = new FileIndexController(Core, Watch, Funnel, Status, () => @"C:\Users\me", Timing.Add);
        }

        public IEnumerable<string> ScanReasons => Timing.Where(t => t.StartsWith("files scan ", StringComparison.Ordinal))
            .Select(t => t.Split(' ')[2]);
    }

    [Fact]
    public void WatchersStartBeforeTheScan()
    {
        var rig = new Rig();
        rig.Watch.StartAtOnce = false;
        rig.Controller.Start();
        Assert.Equal(["watch start"], rig.Order);
        Assert.Equal(0, rig.Core.Scans);
        rig.Watch.Pending!();
        Assert.Equal(["watch start", "scan"], rig.Order);
    }

    // The core's load progress can reach the app before the watches report started: it must not scan
    // then, and the started callback scans once.
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ProgressBeforeTheWatchesStartScansNothing(bool settingsChange)
    {
        var rig = new Rig(Status(IndexState.Empty));
        if (settingsChange)
        {
            rig.Controller.Start();
            rig.Order.Clear();
            rig.Watch.StartAtOnce = false;
            rig.Controller.OnSettingsChanged("files");
        }
        else
        {
            rig.Watch.StartAtOnce = false;
            rig.Controller.Start();
        }
        var scansBefore = rig.Core.Scans;
        rig.Controller.OnProgress(Status(IndexState.Empty));
        rig.Controller.OnProgress(Status(IndexState.Ready, 10, stale: true));
        Assert.Equal(scansBefore, rig.Core.Scans);
        rig.Watch.Pending!();
        Assert.Equal(scansBefore + 1, rig.Core.Scans);
        Assert.Equal(["watch start", "scan"], rig.Order);
    }

    [Fact]
    public void EveryStartWithoutACursorScans()
    {
        var rig = new Rig(Status(IndexState.Ready, 500));
        rig.Controller.Start();
        Assert.Equal(1, rig.Core.Scans);
        Assert.Equal(["reason=start"], rig.ScanReasons);
    }

    [Theory]
    [InlineData(IndexState.Empty, false, "reason=empty")]
    [InlineData(IndexState.Ready, true, "reason=stale")]
    public void EmptyOrStaleAtLoadScans(IndexState state, bool stale, string reason)
    {
        var rig = new Rig(Status(IndexState.Loading));
        rig.Controller.Start();
        Assert.Equal(0, rig.Core.Scans);
        // The first progress after the load decides.
        rig.Controller.OnProgress(Status(state, stale: stale));
        Assert.Equal(1, rig.Core.Scans);
        Assert.Equal([reason], rig.ScanReasons);
    }

    [Fact]
    public void DiscardedIndexScans()
    {
        var rig = new Rig(Status(IndexState.Loading));
        rig.Controller.Start();
        rig.Controller.OnProgress(Status(IndexState.Empty, discarded: true));
        Assert.Equal(["reason=empty"], rig.ScanReasons);
    }

    [Fact]
    public void SettingsChangeRebuildsThePlanThenScans()
    {
        var rig = new Rig();
        rig.Controller.Start();
        rig.Controller.OnProgress(Status(IndexState.Ready, 10));
        rig.Order.Clear();
        rig.Core.Values["files.roots"] = "[\"~\", \"D:/Work/\"]";
        rig.Core.Values["files.skip"] = "[\"build\"]";
        rig.Controller.OnSettingsChanged("clipboard");
        Assert.Empty(rig.Order);
        rig.Controller.OnSettingsChanged("files");
        Assert.Equal(["watch start", "scan"], rig.Order);
        Assert.Equal([@"C:\Users\me", @"D:\Work"], rig.Watch.Roots!.Roots);
        Assert.Equal(["build"], rig.Watch.Rules!.Names);
        Assert.Equal("reason=settings", rig.ScanReasons.Last());
    }

    [Fact]
    public void ScanErrorDoesNotRescanInALoop()
    {
        var rig = new Rig(Status(IndexState.Empty));
        rig.Controller.Start();
        Assert.Equal(1, rig.Core.Scans);
        // A failed scan posts its closing progress first, then the error.
        rig.Controller.OnProgress(Status(IndexState.Scanning));
        rig.Controller.OnProgress(Status(IndexState.Empty));
        Assert.True(rig.Controller.OnError(new FlashException(FlashErrorKind.Io, "i/o error while scanning folders", "Access is denied. (os error 5)")));
        rig.Controller.OnProgress(Status(IndexState.Empty));
        rig.Controller.OnProgress(Status(IndexState.Empty, stale: true));
        Assert.Equal(1, rig.Core.Scans);
        Assert.Equal("Flash could not finish scanning your folders (error 5)", rig.Status.IndexLine);
        // The next real trigger scans again.
        rig.Controller.Rebuild();
        Assert.Equal(2, rig.Core.Scans);
        Assert.Equal("reason=user", rig.ScanReasons.Last());
    }

    [Fact]
    public void TruncatedShowsTheLineOnce()
    {
        var rig = new Rig();
        rig.Controller.Start();
        rig.Controller.OnProgress(Status(IndexState.Scanning, scanned: 9));
        rig.Controller.OnProgress(Status(IndexState.Ready, 16_000_000, truncated: true));
        rig.Controller.OnProgress(Status(IndexState.Ready, 16_000_000, truncated: true));
        Assert.Equal(1, rig.Core.Scans);
        Assert.Equal("Showing the first 16 million files", rig.Status.IndexLine);
    }

    [Fact]
    public void RefusedBatchSendsOneRescanAll()
    {
        var rig = new Rig();
        rig.Core.BatchFailures.Enqueue(new FlashException(FlashErrorKind.InvalidArgument, "invalid argument: a path", ""));
        var batch = new[] { new FileChange(FileChangeKind.Created, false, @"C:\Users\me\a", "") };
        Assert.Equal(0, rig.Controller.Deliver(batch));
        Assert.Equal(2, rig.Core.Batches.Count);
        Assert.Equal([new FileChange(FileChangeKind.RescanAll, false, "", "")], rig.Core.Batches[1]);
        Assert.True(rig.Controller.Feeding);
    }

    [Fact]
    public void CancelledStopsTheFunnel()
    {
        var rig = new Rig();
        rig.Core.BatchFailures.Enqueue(new FlashException(FlashErrorKind.Cancelled, "the core is shutting down", ""));
        var batch = new[] { new FileChange(FileChangeKind.Removed, false, @"C:\Users\me\a", "") };
        _ = rig.Controller.Deliver(batch);
        Assert.False(rig.Controller.Feeding);
        _ = rig.Controller.Deliver(batch);
        Assert.Single(rig.Core.Batches);
    }

    [Fact]
    public void StopDisposesTheWatchesThenDrainsTheFunnelBounded()
    {
        var rig = new Rig();
        rig.Funnel.Cut = 3;
        rig.Controller.Start();
        rig.Order.Clear();
        rig.Controller.Stop();
        Assert.Equal(["watch stop", "funnel drain"], rig.Order);
        Assert.Equal(TimeSpan.FromSeconds(1), rig.Funnel.Limit);
        Assert.False(rig.Controller.Feeding);
        // Nothing reaches the core once stopped.
        _ = rig.Controller.Deliver([new FileChange(FileChangeKind.RescanAll, false, "", "")]);
        rig.Controller.OnSettingsChanged("files");
        Assert.Empty(rig.Core.Batches);
        Assert.Equal(["watch stop", "funnel drain"], rig.Order);
    }

    [Fact]
    public void ScanTimingLineCarriesTheReasonAndNoPath()
    {
        var rig = new Rig();
        rig.Controller.Start();
        rig.Controller.OnProgress(Status(IndexState.Ready, 42));
        Assert.Contains(rig.Timing, t => t.StartsWith("files scan reason=start t=", StringComparison.Ordinal));
        Assert.Contains(rig.Timing, t => t.StartsWith("files status state=3 entries=42 scanned=0 skipped=0 flags=0 t=", StringComparison.Ordinal));
        Assert.DoesNotContain(rig.Timing, t => t.Contains("Users", StringComparison.Ordinal));
    }

    [Fact]
    public void JoiningUnderADriveRootNeverDoublesTheSeparator()
    {
        Assert.Equal(@"C:\name", FilePaths.Join(@"C:\", "name"));
        Assert.Equal(@"C:\name\sub", FilePaths.Join(@"C:\", @"name\sub"));
        Assert.Equal(@"C:\Users\me\name", FilePaths.Join(@"C:\Users\me", "name"));
        Assert.Equal(@"\\server\share\x", FilePaths.Join(@"\\server\share", "x"));
        Assert.Equal(@"C:\Users\me", FilePaths.Join(@"C:\Users\me", ""));
        // The drive root keeps its own separator when it is a root itself.
        Assert.Equal([@"C:\"], EffectiveRoots.Resolve([@"C:\", "C:/", @"C:\\"], null).Roots);
    }

    [Theory]
    [InlineData(new[] { "~" }, new[] { @"C:\Users\me" })]
    [InlineData(new[] { "~/Docs", @"~\Pics\" }, new[] { @"C:\Users\me\Docs", @"C:\Users\me\Pics" })]
    [InlineData(new[] { "D:/Work/", @"d:\work", @"D:\Work\sub" }, new[] { @"D:\Work" })]
    [InlineData(new[] { @"D:\Work\sub", @"D:\Work" }, new[] { @"D:\Work" })]
    [InlineData(new[] { @"D:\Workbench", @"D:\Work" }, new[] { @"D:\Workbench", @"D:\Work" })]
    [InlineData(new[] { "//server/share/x", @"\\?\C:\Deep" }, new[] { @"\\server\share\x", @"\\?\C:\Deep" })]
    [InlineData(new[] { "~//abs" }, new[] { @"C:\abs" })]
    public void EffectiveRootsFollowTheCoreSteps(string[] configured, string[] expected) =>
        Assert.Equal(expected, EffectiveRoots.Resolve(configured, @"C:\Users\me").Roots);

    [Fact]
    public void HomeRootsWithoutAHomeAreDropped()
    {
        var set = EffectiveRoots.Resolve(["~", "~/x", @"D:\y"], null);
        Assert.Equal([@"D:\y"], set.Roots);
        Assert.Equal(2, set.Homeless);
        Assert.Equal(@"C:\p", EffectiveRoots.Home(_ => "", () => @"C:\p"));
        Assert.Equal(@"C:\env", EffectiveRoots.Home(_ => @"C:\env", () => @"C:\p"));
    }

    [Theory]
    [InlineData("İx", "i\u0307x")]
    [InlineData("xΣ", "xς")]
    [InlineData("xΣy", "xσy")]
    [InlineData("ÇAĞ", "çağ")]
    public void FolderKeysLowercaseAsTheCoreDoes(string input, string key) =>
        Assert.Equal(key, EffectiveRoots.FolderKey(input));

    [Theory]
    [InlineData("node_modules", false)]
    [InlineData("NODE_Modules", false)]
    [InlineData("appdata", false)]
    [InlineData(".hidden", false)]
    [InlineData("Bın", true)]
    [InlineData("x.app", false)]
    [InlineData("Y.PAGES", false)]
    [InlineData(".app", false)]
    [InlineData("z.application", true)]
    [InlineData("Documents", true)]
    public void SkipRulesFollowTheWalk(string name, bool enters)
    {
        var rules = SkipRules.FromSettings("[\"node_modules\", \"AppData\", \"bin\"]", "true");
        Assert.Equal(enters, rules.Enters(name));
    }

    [Fact]
    public void ReadyFieldsSayWhetherEveryRootIsInTheScratchFolder()
    {
        var inside = EffectiveRoots.Resolve([@"C:\t\run1\fixture"], null);
        Assert.Equal("files=on files_roots=1 files_scratch=1 files_source=watch", FilesReady.Fields(true, inside, @"C:\t\run1", "watch"));
        var home = EffectiveRoots.Resolve(["~"], @"C:\Users\me");
        Assert.Equal("files=off files_roots=1 files_scratch=0 files_source=none", FilesReady.Fields(false, home, @"C:\t\run1", "none"));
        Assert.False(FilesReady.InScratch(EffectiveRoots.Resolve([@"C:\t\run1"], null), @"C:\t\run1"));
        Assert.False(FilesReady.InScratch(EffectiveRoots.Resolve([@"C:\t\run10\x"], null), @"C:\t\run1"));
        Assert.False(FilesReady.InScratch(inside, null));
    }

    [Fact]
    public void RootsReadBackInEitherStringFormAndAnUnreadableListFailsTheScratchCheck()
    {
        Assert.Equal([@"C:\Users\me\x", "~", @"D:\it's"], Toml.StringArray(@"['C:\Users\me\x', ""~"", ""D:\\it's""]"));
        Assert.Equal([@"C:\a"], Toml.StringArray("['''C:\\a''']"));
        Assert.Null(Toml.StringArray("['C:\\a]"));
        Assert.Equal("files=off files_roots=unknown files_scratch=0 files_source=none", FilesReady.Fields(false, null, @"C:\t\run1", "none"));
    }

    [Fact]
    public void FileSwitchesCountOnlyWithTheTimingFile()
    {
        var without = LaunchArguments.Parse("--files off --index-helper off --probe-files-buffer 16384");
        Assert.False(without.FilesOff);
        Assert.False(without.IndexHelperOff);
        Assert.Equal(0, without.ProbeFilesBuffer);
        var with = LaunchArguments.Parse("--timing-file t --files off --index-helper off --probe-files-buffer 16384");
        Assert.True(with.FilesOff);
        Assert.True(with.IndexHelperOff);
        Assert.Equal(16384, with.ProbeFilesBuffer);
        Assert.False(LaunchArguments.Parse("--timing-file t --files on").FilesOff);
    }

    [Fact]
    public void IndexErrorsBecomeTheirLinesAndOthersDoNot()
    {
        var status = new FilesStatus();
        Assert.True(status.OnError(new FlashException(FlashErrorKind.Io, "i/o error while opening the file index", "The system cannot find the path specified. (os error 3)")));
        Assert.Equal("File search is off: Flash could not open your file list (error 3)", status.IndexLine);
        Assert.False(status.OnError(new FlashException(FlashErrorKind.Io, "i/o error while reading clips", "")));
        status.OnProgress(Status(IndexState.Scanning, scanned: 1200));
        Assert.StartsWith("Scanning folders… ", status.IndexLine, StringComparison.Ordinal);
        status.OnProgress(Status(IndexState.Ready, 5, stale: true));
        Assert.Equal("Refreshing your files", status.IndexLine);
        Assert.Null(status.WatchLine);
        status.OnWatch(true, 0);
        Assert.Equal(FilesStatus.Following, status.WatchLine);
        status.OnWatch(true, 2);
        Assert.Equal("Flash checks 2 folders for changes only when it starts or wakes", status.WatchLine);
        Assert.Equal("Fast file search helper: not installed", status.HelperLine);
    }

    // ---- the Files page ----

    private static SettingsServices FileServices(SettingsCore core, FilesStatus? status = null, Func<string, bool>? exists = null) => new()
    {
        Files = status ?? new FilesStatus(),
        Home = () => @"C:\Users\me",
        HomeName = "me",
        FolderExists = exists ?? (_ => true),
    };

    [Fact]
    public void FilesPageReadsAndWritesEveryControl()
    {
        var core = new SettingsCore();
        core.Values["files.roots"] = "[\"~\", \"~/Docs\", \"D:\\\\Gone\"]";
        var model = new FilesPageModel(core, FileServices(core, exists: p => p != @"D:\Gone"));
        model.Reload();
        Assert.Equal([new FileRootRow("~", "me", null), new FileRootRow("~/Docs", @"me\Docs", null), new FileRootRow(@"D:\Gone", @"D:\Gone", "Not found")], model.Roots);
        Assert.Contains("node_modules", model.SkipNames);
        Assert.True(model.SkipHidden);
        Assert.Equal("Fast file search helper: not installed", model.HelperLine);

        Assert.True(model.AddRoot(@"E:\Projects"));
        Assert.Equal("set files.roots=[\"~\", \"~/Docs\", \"D:\\\\Gone\", \"E:\\\\Projects\"]", core.Writes[^1]);
        Assert.True(model.RemoveRoot(2));
        Assert.Equal("set files.roots=[\"~\", \"~/Docs\", \"E:\\\\Projects\"]", core.Writes[^1]);
        var writes = core.Writes.Count;
        Assert.True(model.AddRoot(@"e:\projects"));
        Assert.Equal(writes, core.Writes.Count);

        Assert.True(model.AddSkip(" build "));
        Assert.EndsWith(", \"build\"]", core.Writes[^1], StringComparison.Ordinal);
        Assert.True(model.RemoveSkip(model.SkipNames.Count - 1));
        Assert.DoesNotContain("build", core.Values["files.skip"], StringComparison.Ordinal);
        Assert.True(model.SetSkipHidden(false));
        Assert.Equal("set files.skip_hidden=false", core.Writes[^1]);
        Assert.False(model.SkipHidden);

        core.Fail = new FlashException(FlashErrorKind.InvalidArgument, "invalid argument: a folder is neither ~ nor an absolute path", "");
        Assert.False(model.AddRoot("relative"));
        Assert.Equal("invalid argument: a folder is neither ~ nor an absolute path", model.ErrorOf("roots"));
    }

    [Fact]
    public void FilesPageReloadsOnItsSection()
    {
        var core = new SettingsCore();
        var registry = new SettingsPageRegistry();
        registry.Register(new("files", "Files", "Folder", c => new FilesPageModel(c, FileServices(core)), ["files"], (_, _) => new object()));
        var settings = new SettingsModel(registry, core, new MemoryStore());
        var page = (FilesPageModel)settings.Select("files");
        page.Reload();
        Assert.Single(page.Roots);
        core.Values["files.roots"] = "[\"~\", \"D:\\\\More\"]";
        settings.OnSettingsChanged("clipboard");
        Assert.Single(page.Roots);
        settings.OnSettingsChanged("files");
        Assert.Equal(2, page.Roots.Count);
    }

    [Fact]
    public void FilesPageRedrawsOnProgressUntilDropped()
    {
        var core = new SettingsCore();
        var status = new FilesStatus();
        var model = new FilesPageModel(core, FileServices(core, status));
        var redraws = 0;
        model.Changed += () => redraws++;
        status.OnProgress(Status(IndexState.Ready, 12));
        Assert.Equal(1, redraws);
        Assert.EndsWith(" files ready to search", model.IndexLine, StringComparison.Ordinal);
        model.Dispose();
        status.OnProgress(Status(IndexState.Ready, 13));
        Assert.Equal(1, redraws);
    }

    [Fact]
    public void RebuildCallsScanOnly()
    {
        var core = new SettingsCore();
        var model = new FilesPageModel(core, FileServices(core));
        model.Reload();
        Assert.True(model.Rebuild());
        Assert.Equal(["scan"], core.Writes);
        Assert.Equal(1, core.Scans);
        Assert.Empty(core.Batches);
    }

    // A file or folder row's icon key is its absolute path: it never resolves to an image of its own
    // (a lookup on the path could read a cloud file), so the row draws its kind's symbol.
    [Theory]
    [InlineData(@"C:\Users\someone\flfx\report.txt")]
    [InlineData(@"C:\Users\someone\flfx\tool.exe")]
    [InlineData(@"\\server\share\flfx\notes")]
    public void FileRowsDrawTheKindGlyphOnly(string path)
    {
        Assert.Equal("Document", Flash.Kit.Icons.RowGlyphs.For(Flash.Kit.Actions.RecordKinds.File, path));
        Assert.Equal("Folder", Flash.Kit.Icons.RowGlyphs.For(Flash.Kit.Actions.RecordKinds.Folder, path));
        Assert.False(Flash.Kit.Clipboard.ClipboardScope.IsThumbnailKey(path));
        var app = new Flash.Kit.Apps.AppEntry("Tool", "Tool", Flash.Kit.Apps.AppKind.Classic, path, 0, Flash.Kit.Apps.AppEntry.UnknownIconVersion);
        Assert.Null(Flash.Kit.Clipboard.ClipboardScope.AppIdForExe(path, [app]));
    }
}
