using Flash.Kit.Apps;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

public sealed class AppsTests
{
    private const string Paint = "Microsoft.Paint_8wekyb3d8bbwe!App";
    private const string CharMap = @"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\charmap.exe";

    [Fact]
    public void AppsFolderEntriesBecomeRecords()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint", modified: 7), Apps.Classic(CharMap, "Character Map", @"C:\Windows\system32\charmap.exe", 9)));

        var records = core.Synced.Single().OrderBy(r => r.Name).ToList();
        Assert.Equal(2, records.Count);
        Assert.Equal(["charmap"], records[0].AltNames);
        Assert.Equal((Paint, "Paint", Paint, Paint, 7L), (records[1].StableId, records[1].Name, records[1].Launch, records[1].IconKey, records[1].ModifiedMs));
        Assert.Empty(records[1].AltNames);
    }

    [Fact]
    public void PackagedIsToldApartByFamilyName()
    {
        var families = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { "Microsoft.Paint_8wekyb3d8bbwe" };
        Assert.Equal(AppKind.Packaged, AppKinds.Classify(Paint, families));
        Assert.Equal(AppKind.Classic, AppKinds.Classify("Some.Tool!Main", families));
        Assert.Equal(AppKind.Classic, AppKinds.Classify(CharMap, families));
        Assert.Equal(AppKind.Classic, AppKinds.Classify("!x", families));
        // Without the family list, an id of the packaged shape is taken as packaged.
        Assert.Equal(AppKind.Packaged, AppKinds.Classify("Some.Tool!Main", null));
        Assert.Equal(AppKind.Classic, AppKinds.Classify(CharMap, null));
    }

    [Fact]
    public void PackagedCandidateFallsBackToClassicOnce()
    {
        var catalog = new AppCatalog(new FakeCore(), Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged("Some.Tool!Main", "Tool")));
        var launcher = new FakeLauncher { PackagedResult = unchecked((int)0x80270254) };
        var opener = new AppOpener(catalog, launcher, () => { });

        // The retry is only queued: the entry stays packaged until the shell says the launch worked.
        Assert.Equal(OpenOutcome.Opened, opener.Open("Some.Tool!Main"));
        Assert.Equal(unchecked((int)0x80270254), opener.LastActivation);
        Assert.Equal(AppKind.Packaged, catalog.Find("Some.Tool!Main")!.Kind);
        opener.ShellDone("Some.Tool!Main", 0);
        Assert.Equal(AppKind.Classic, catalog.Find("Some.Tool!Main")!.Kind);

        // A rescan classifies by the id's shape again; the demotion survives it.
        catalog.Apply(Apps.Scan(Apps.Packaged("Some.Tool!Main", "Tool")));
        Assert.Equal(AppKind.Classic, catalog.Find("Some.Tool!Main")!.Kind);
        Assert.Equal(OpenOutcome.Opened, opener.Open("Some.Tool!Main"));
        Assert.Null(opener.LastActivation);
        Assert.Equal(["activate Some.Tool!Main", "shell Some.Tool!Main", "shell Some.Tool!Main"], launcher.Calls);
    }

    [Fact]
    public void LateShellFailureOfTheRetryKeepsThePackagedEntry()
    {
        var catalog = new AppCatalog(new FakeCore(), Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged("Some.Tool!Main", "Tool")));
        var launcher = new FakeLauncher { PackagedResult = unchecked((int)0x80270254) };
        var rescans = 0;
        var opener = new AppOpener(catalog, launcher, () => rescans++);

        Assert.Equal(OpenOutcome.Opened, opener.Open("Some.Tool!Main"));
        opener.ShellDone("Some.Tool!Main", 2);
        Assert.Equal(AppKind.Packaged, catalog.Find("Some.Tool!Main")!.Kind);
        Assert.Equal(OpenStatus.CouldNotOpen, opener.Status);
        Assert.Equal(1, rescans);

        // Its next open tries the activation again, since nothing showed the shell route works.
        _ = opener.Open("Some.Tool!Main");
        Assert.Equal(["activate Some.Tool!Main", "shell Some.Tool!Main", "activate Some.Tool!Main", "shell Some.Tool!Main"], launcher.Calls);
    }

    [Fact]
    public void EnumerationFailureKeepsTheLastState()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        Assert.Same(CatalogChange.None, catalog.Apply(new AppScan.Failed(unchecked((int)0x80004005))));
        Assert.Equal(CatalogStatus.NotRead, catalog.Status);
        Assert.Empty(core.Calls);

        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        catalog.Apply(new AppScan.Failed(unchecked((int)0x80004005)));
        Assert.Equal(["sync 1"], core.Calls);
        Assert.NotNull(catalog.Find(Paint));
        Assert.Equal(CatalogStatus.Ok, catalog.Status);
    }

    [Fact]
    public void EnumerationTimeoutKeepsTheLastState()
    {
        var source = new FakeSource();
        source.Results.Enqueue(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        var results = new System.Collections.Concurrent.BlockingCollection<TimedScan>();
        using (var worker = new ScanWorker(source, TimeSpan.FromMilliseconds(200), a => a(), ApartmentState.MTA))
        {
            worker.Request(results.Add);
            catalog.Apply(results.Take(TestContext.Current.CancellationToken).Scan);
            source.Hang = true;
            worker.Request(results.Add);
            Assert.True(results.TryTake(out var late, 5000, TestContext.Current.CancellationToken));
            Assert.IsType<AppScan.TimedOut>(late!.Scan);
            catalog.Apply(late.Scan);
            source.Hang = false;
        }
        Assert.Equal(["sync 1"], core.Calls);
        Assert.NotNull(catalog.Find(Paint));
        // The hung scan's own late answer never arrives.
        Assert.False(results.TryTake(out _, 300, TestContext.Current.CancellationToken));
    }

    [Fact]
    public void ARequestQueuedBehindAStuckScanStillTimesOut()
    {
        using var release = new ManualResetEventSlim();
        var source = new FakeSource { Stuck = release };
        var results = new System.Collections.Concurrent.BlockingCollection<TimedScan>();
        using (var worker = new ScanWorker(source, TimeSpan.FromMilliseconds(200), a => a(), ApartmentState.MTA))
        {
            worker.Request(results.Add);
            worker.Request(results.Add);
            Assert.True(results.TryTake(out var first, 5000, TestContext.Current.CancellationToken));
            Assert.IsType<AppScan.TimedOut>(first!.Scan);
            Assert.Null(first.Stamps);
            Assert.True(results.TryTake(out var second, 5000, TestContext.Current.CancellationToken));
            Assert.IsType<AppScan.TimedOut>(second!.Scan);
            release.Set();
        }
        // The queued one timed out before it started, so it never ran and never answers twice.
        Assert.Equal(1, source.Calls);
        Assert.False(results.TryTake(out _, 300, TestContext.Current.CancellationToken));
    }

    [Fact]
    public void ScanCarriesTheStampsReadBeforeIt()
    {
        var source = new FakeSource();
        var results = new System.Collections.Concurrent.BlockingCollection<TimedScan>();
        using (var worker = new ScanWorker(source, TimeSpan.FromSeconds(5), a => a(), ApartmentState.MTA, () => [7, 8]))
        {
            worker.Request(results.Add);
            Assert.True(results.TryTake(out var done, 5000, TestContext.Current.CancellationToken));
            Assert.Equal([7L, 8L], done!.Stamps);
        }
    }

    [Fact]
    public void EmptyEnumerationShowsTheMessage()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan());
        Assert.Equal(["sync 0"], core.Calls);
        Assert.Equal(CatalogStatus.NoApps, catalog.Status);

        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        Assert.Equal(CatalogStatus.Ok, catalog.Status);
        // An empty answer once apps are known is a failure: nothing is removed.
        catalog.Apply(Apps.Scan());
        Assert.Equal(["sync 0", "changed +1 -0"], core.Calls);
        Assert.NotNull(catalog.Find(Paint));
    }

    [Fact]
    public void OwnPackageEventsDoNotRescan()
    {
        var timers = new FakeTimers();
        var scheduler = new RescanScheduler(timers, () => { }, "FlashLauncher.Flash_2t1dnn541ys5t", done => done([]));
        scheduler.OnSignal(new AppSignal.Package("FLASHLAUNCHER.Flash_2t1dnn541ys5t", true));
        timers.FireAll();
        Assert.Equal(0, scheduler.Started);
    }

    [Fact]
    public void ClassicTargetStemIsAnAltName()
    {
        var record = AppRecords.From(Apps.Classic(CharMap, "Character Map", @"C:\Windows\system32\charmap.exe"))!;
        Assert.Equal(["charmap"], record.AltNames);
        // The stem equal to the name (any case) adds nothing; packaged entries get none.
        Assert.Empty(AppRecords.From(Apps.Classic("x", "Notepad", @"C:\Windows\notepad.EXE"))!.AltNames);
        Assert.Empty(AppRecords.From(Apps.Packaged(Paint, "Paint"))!.AltNames);
    }

    [Fact]
    public void OverLongStringsAreDroppedOrSkipped()
    {
        var longName = new string('é', 2049);
        Assert.Null(AppRecords.From(Apps.Classic("a", longName)));
        Assert.Null(AppRecords.From(Apps.Classic(new string('a', 4097), "A")));
        var record = AppRecords.From(Apps.Classic("b", "B", @"C:\x\" + new string('c', 4097) + ".exe"))!;
        Assert.Empty(record.AltNames);

        var core = new FakeCore();
        new AppCatalog(core, Apps.Own).Apply(Apps.Scan(Apps.Classic("a", longName), Apps.Classic("b", "B")));
        Assert.Equal("b", core.Synced.Single().Single().StableId);
    }

    [Fact]
    public void AltNamesAreTrimmedDedupedAndCapped()
    {
        var candidates = Enumerable.Range(0, 40).Select(i => $"  alt{i} ").Concat(["ALT0", "Name", " ", ""]);
        var alts = AppRecords.AltNames("Name", candidates);
        Assert.Equal(32, alts.Count);
        Assert.Equal("alt0", alts[0]);
        Assert.Equal("alt31", alts[^1]);
        Assert.DoesNotContain("Name", alts, StringComparer.OrdinalIgnoreCase);
    }

    [Fact]
    public void OwnAumidIsNeverListed()
    {
        var core = new FakeCore();
        new AppCatalog(core, Apps.Own).Apply(Apps.Scan(Apps.Packaged(Apps.Own.ToUpperInvariant(), "Flash"), Apps.Packaged(Paint, "Paint")));
        Assert.Equal([Paint], core.Synced.Single().Select(r => r.StableId));
    }

    [Theory]
    [InlineData("Product Help", @"C:\p\help.chm", "document")]
    [InlineData("Manual", @"C:\p\manual.PDF", "document")]
    [InlineData("Notes", @"C:\p\notes.txt", "document")]
    [InlineData("Old Help", @"C:\p\x.hlp", "document")]
    [InlineData("Terms", @"C:\p\terms.rtf", "document")]
    [InlineData("Home", @"C:\p\index.htm", "document")]
    [InlineData("Home page", @"C:\p\index.html", "document")]
    [InlineData("Site", @"C:\p\site.url", "document")]
    [InlineData("Remove Tool", @"C:\p\unins000.exe", "uninstaller-target")]
    [InlineData("Uninstall Tool", @"C:\p\remove.exe", "uninstaller-name")]
    [InlineData("Read me", @"C:\p\a.exe", "documentation")]
    [InlineData("README first", @"C:\p\a.exe", "documentation")]
    [InlineData("Help", @"C:\p\a.exe", "documentation")]
    [InlineData("Documentation", @"C:\p\a.exe", "documentation")]
    [InlineData("Website", @"C:\p\a.exe", "documentation")]
    [InlineData("license", @"C:\p\a.exe", "documentation")]
    public void FilterDropsHelpUninstallAndDocumentationEntries(string name, string target, string rule)
    {
        Assert.Equal(rule, AppFilter.DroppedBy(Apps.Classic("id", name, target))?.Name);
        Assert.Null(AppFilter.DroppedBy(Apps.Classic("id", "Tool", @"C:\p\tool.exe")));
    }

    [Fact]
    public void PackagedEntriesAreNeverFilteredByName()
    {
        Assert.Null(AppFilter.DroppedBy(Apps.Packaged("A.B!Help", "Help")));
        Assert.Null(AppFilter.DroppedBy(Apps.Packaged("A.B!Un", "Uninstall Manager")));
    }

    [Fact]
    public void IdsCompareCaseInsensitively()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), Apps.Packaged(Paint.ToUpperInvariant(), "Paint copy")));
        Assert.Equal([Paint], core.Synced.Single().Select(r => r.StableId));
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint.ToUpperInvariant(), "Paint")));
        // The new spelling is sent as a change; the id is never removed.
        Assert.Equal(Paint.ToUpperInvariant(), core.Changes.Single().Added.Single().StableId);
        Assert.Empty(core.Changes.Single().Removed);
        Assert.NotNull(catalog.Find(Paint.ToLowerInvariant()));
    }

    [Fact]
    public void ChangedEntrySendsOneAddNotRemoveAndAdd()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint", "1.0.0.0"), Apps.Classic(CharMap, "Character Map")));
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint", "1.1.0.0", 2), Apps.Classic(CharMap, "Character Map")));
        var change = core.Changes.Single();
        Assert.Equal([Paint], change.Added.Select(r => r.StableId));
        Assert.Empty(change.Removed);

        // The real core takes the same change.
        using var scratch = new Scratch("apps-change");
        using var real = new Flash.Core.Core(new Flash.Core.CoreConfig { DataDir = scratch.Path, OnEvent = _ => { } });
        var realCatalog = new AppCatalog(new CoreClient(real), Apps.Own);
        realCatalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint", "1.0.0.0"), Apps.Classic(CharMap, "Character Map")));
        realCatalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint", "1.1.0.0", 2), Apps.Classic(CharMap, "Character Map")));
        Assert.False(realCatalog.Dirty);
    }

    [Fact]
    public void RemovingTheLastCopySendsOneRemove()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), Apps.Classic(CharMap, "Character Map")));
        catalog.Apply(Apps.Scan(Apps.Classic(CharMap, "Character Map")));
        Assert.Equal(["sync 2", "changed +0 -1"], core.Calls);
        Assert.Equal([Paint], core.Changes.Single().Removed);
    }

    [Fact]
    public void EmptyDiffSendsNothing()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        var change = catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        Assert.Equal(["sync 1"], core.Calls);
        Assert.Empty(change.AddedOrChanged);
        Assert.Empty(change.Removed);
    }

    [Fact]
    public void SyncErrorRecoversWithoutRestart()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        core.FailNext = true;
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), Apps.Classic(CharMap, "Character Map")));
        Assert.True(catalog.Dirty);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), Apps.Classic(CharMap, "Character Map")));
        Assert.Equal(["sync 1", "sync 2"], core.Calls);
        Assert.False(catalog.Dirty);
    }

    [Fact]
    public void PackageEventsRequestOneRescan()
    {
        var timers = new FakeTimers();
        var scheduler = new RescanScheduler(timers, () => { }, "own", done => done([]));
        scheduler.OnSignal(new AppSignal.Package("Microsoft.Paint_8wekyb3d8bbwe", false));
        Assert.Empty(timers.Live);
        scheduler.OnSignal(new AppSignal.Package("Microsoft.Paint_8wekyb3d8bbwe", true));
        scheduler.OnSignal(new AppSignal.Package("Microsoft.Paint_8wekyb3d8bbwe", true));
        timers.FireAll();
        Assert.Equal(1, scheduler.Started);
        Assert.Equal(RescanScheduler.QuietWindow, timers.All[0].Delay);
    }

    [Fact]
    public void DirectoryOverflowRescans()
    {
        var timers = new FakeTimers();
        var scheduler = new RescanScheduler(timers, () => { }, "own", done => done([]));
        scheduler.OnSignal(new AppSignal.Overflow());
        timers.FireAll();
        Assert.Equal(1, scheduler.Started);
    }

    [Fact]
    public void SignalsInsideTheQuietWindowGiveOneRescan()
    {
        var timers = new FakeTimers();
        var scheduler = new RescanScheduler(timers, () => { }, "own", done => done([]));
        for (var i = 0; i < 5; i++)
        {
            scheduler.OnSignal(new AppSignal.Directory());
        }
        Assert.Single(timers.Live);
        timers.FireAll();
        Assert.Equal(1, scheduler.Started);
        // Signals during the rescan schedule exactly one more.
        scheduler.OnSignal(new AppSignal.Directory());
        scheduler.OnSignal(new AppSignal.Directory());
        Assert.Empty(timers.Live);
        scheduler.Finished(null);
        timers.FireAll();
        Assert.Equal(2, scheduler.Started);
        scheduler.Finished(null);
        timers.FireAll();
        Assert.Equal(2, scheduler.Started);
    }

    [Fact]
    public void ResumeRescansOnlyWhenRootStampsDiffer()
    {
        var timers = new FakeTimers();
        long[] stamps = [10, 20];
        var scheduler = new RescanScheduler(timers, () => { }, "own", done => done([.. stamps]));
        scheduler.Baseline([.. stamps]);
        scheduler.OnWake();
        scheduler.OnWake();
        Assert.Single(timers.Live);
        Assert.Equal(RescanScheduler.WakeWait, timers.Live.Single().Delay);
        timers.FireAll();
        Assert.Equal(0, scheduler.Started);

        stamps[1] = 21;
        scheduler.OnWake();
        timers.FireAll();
        Assert.Equal(1, scheduler.Started);
        scheduler.Finished([.. stamps]);
        scheduler.OnWake();
        timers.FireAll();
        Assert.Equal(1, scheduler.Started);
    }

    // The thread clock moves in scheduler ticks, so each sample times a batch of rescans and divides.
    private const int RescansPerSample = 1000;

    // ceil(baseline median x 1.5): the median of three baseline runs on this PC was 187.5 us.
    private const double UnchangedRescanBudgetUs = 282;

    // ceil(baseline median x 1.5): the median of three baseline runs on this PC was 234.4 us.
    private const double PatchOfOneFamilyBudgetUs = 352;

    [Fact]
    public void RescanOfThreeHundredEntriesIsCheap()
    {
        var entries = Enumerable.Range(0, 300).Select(i => i % 2 == 0
            ? Apps.Packaged($"Vendor.App{i}_abc!App", $"Application {i}", "1.2.3.4", i)
            : Apps.Classic($@"{{GUID}}\tool{i}.exe", $"Tool {i}", $@"C:\Program Files\Tool{i}\tool{i}.exe", i)).ToArray();
        var catalog = new AppCatalog(new FakeCore(), Apps.Own);
        catalog.Apply(Apps.Scan(entries));
        var samples = new List<double>();
        for (var s = 0; s < 5; s++)
        {
            var before = ThreadCpu.Now();
            for (var i = 0; i < RescansPerSample; i++)
            {
                catalog.Apply(Apps.Scan(entries));
            }
            samples.Add((ThreadCpu.Now() - before) / 10.0 / RescansPerSample);
        }
        var median = samples.Order().ElementAt(2);
        TestContext.Current.SendDiagnosticMessage($"unchanged rescan of 300: median {median:F1} us");
        Assert.True(median <= UnchangedRescanBudgetUs, $"unchanged rescan of 300 took {median:F1} us > {UnchangedRescanBudgetUs} us");
    }

    [Fact]
    public void CatalogSyncsTheRealCore()
    {
        using var scratch = new Scratch("apps-core");
        using var events = new EventQueue();
        using var core = new Flash.Core.Core(new Flash.Core.CoreConfig { DataDir = scratch.Path, OnEvent = events.Add });
        var catalog = new AppCatalog(new CoreClient(core), Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged("Fixture.Paint_abc!App", "Paint Fixture"), Apps.Classic(CharMap, "Character Map")));
        using var block = events.Block(core.Search("pai"));
        Assert.True(block.Count > 0);
        Assert.Equal("Paint Fixture", block.Record(0).Title);
    }

    [Fact]
    public void LaunchFailureOnAVanishedEntryRemovesIt()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Classic(CharMap, "Character Map"), Apps.Packaged(Paint, "Paint")));
        var rescans = 0;
        var opener = new AppOpener(catalog, new FakeLauncher { ShellResult = 2 }, () => rescans++);
        Assert.Equal(OpenOutcome.Failed, opener.Open(CharMap));
        Assert.Equal(1, rescans);
        Assert.Equal(OpenStatus.CouldNotOpen, opener.Status);

        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        opener.AfterRescan();
        Assert.Equal(OpenStatus.Gone, opener.Status);
        Assert.Equal([CharMap], core.Changes.Single().Removed);
        Assert.Null(catalog.Find(CharMap));
    }

    [Fact]
    public void LateShellFailureIsReportedLikeADirectOne()
    {
        var catalog = new AppCatalog(new FakeCore(), Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Classic(CharMap, "Character Map")));
        var rescans = 0;
        var opener = new AppOpener(catalog, new FakeLauncher(), () => rescans++);
        Assert.Equal(OpenOutcome.Opened, opener.Open(CharMap));
        Assert.Null(opener.Status);
        opener.ShellDone(CharMap, 2);
        Assert.Equal(OpenStatus.CouldNotOpen, opener.Status);
        Assert.Equal(1, rescans);
    }

    [Fact]
    public void LaunchUsesActivationForPackagedAndShellForClassic()
    {
        var catalog = new AppCatalog(new FakeCore(), Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), Apps.Classic(CharMap, "Character Map")));
        var launcher = new FakeLauncher();
        var opener = new AppOpener(catalog, launcher, () => { });
        opener.Open(Paint);
        opener.Open(CharMap);
        Assert.Equal([$"activate {Paint}", $"shell {CharMap}"], launcher.Calls);
        Assert.Null(opener.Status);
    }

    private const string PaintFamily = "Microsoft.Paint_8wekyb3d8bbwe";

    [Fact]
    public void PackagePatchAddsOnlyThatFamily()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), Apps.Classic(CharMap, "Character Map", @"C:\Windows\system32\charmap.exe")));
        var change = catalog.Patch(Apps.Read(Apps.Family("Vendor.New_abc", Apps.Packaged("Vendor.New_abc!App", "New App"))));

        Assert.Equal(["sync 2", "changed +1 -0"], core.Calls);
        Assert.Equal(["Vendor.New_abc!App"], change!.AddedOrChanged.Select(e => e.Id));
        Assert.Equal(["Vendor.New_abc!App"], core.Changes.Single().Added.Select(r => r.StableId));
        // The other entries keep their record, alternative names included.
        Assert.Equal(["charmap"], AppRecords.From(catalog.Find(CharMap)!)!.AltNames);
        Assert.NotNull(catalog.Find(Paint));
    }

    [Fact]
    public void PackagePatchSendsARenameAsOneAdd()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), Apps.Classic(CharMap, "Character Map")));
        catalog.Patch(Apps.Read(Apps.Family(PaintFamily, Apps.Packaged(Paint, "Paint Two", "1.0.0.1", 2))));

        Assert.Equal(["sync 2", "changed +1 -0"], core.Calls);
        Assert.Equal("Paint Two", core.Changes.Single().Added.Single().Name);
        Assert.Empty(core.Changes.Single().Removed);
    }

    [Fact]
    public void PackagePatchWithNoEntriesRemovesTheFamily()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), Apps.Packaged("Vendor.Other_abc!App", "Other"), Apps.Classic(CharMap, "Character Map")));
        var change = catalog.Patch(Apps.Read(Apps.Family(PaintFamily)));

        Assert.Equal(["sync 3", "changed +0 -1"], core.Calls);
        Assert.Equal([Paint], change!.Removed);
        Assert.NotNull(catalog.Find("Vendor.Other_abc!App"));
        Assert.NotNull(catalog.Find(CharMap));
    }

    [Fact]
    public void PackagePatchRemovesAnAppTheFamilyNoLongerLists()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged("Vendor.Two_abc!A", "Two A"), Apps.Packaged("Vendor.Two_abc!B", "Two B"), Apps.Classic(CharMap, "Character Map")));
        catalog.Patch(Apps.Read(Apps.Family("vendor.two_ABC", Apps.Packaged("Vendor.Two_abc!A", "Two A"))));

        Assert.Equal(["sync 3", "changed +0 -1"], core.Calls);
        Assert.Equal(["Vendor.Two_abc!B"], core.Changes.Single().Removed);
    }

    [Fact]
    public void PackagePatchThenTheSameFullScanSendsNothing()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        var classic = Apps.Classic(CharMap, "Character Map", @"C:\Windows\system32\charmap.exe", 9);
        var added = Apps.Packaged("Vendor.New_abc!App", "New App", "2.0.0.0", 5);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), classic));
        catalog.Patch(Apps.Read(Apps.Family("Vendor.New_abc", added)));
        var change = catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), classic, added));

        Assert.Equal(["sync 2", "changed +1 -0"], core.Calls);
        Assert.Empty(change.AddedOrChanged);
        Assert.Empty(change.Removed);
    }

    [Fact]
    public void PackagePatchKeepsADemotedEntryClassic()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged("Some.Tool!Main", "Tool"), Apps.Packaged(Paint, "Paint")));
        catalog.MarkClassic("Some.Tool!Main");
        catalog.Patch(Apps.Read(Apps.Family(PaintFamily, Apps.Packaged(Paint, "Paint", "1.0.0.1", 2))));

        Assert.Equal(AppKind.Classic, catalog.Find("Some.Tool!Main")!.Kind);
        Assert.Equal([Paint], core.Changes.Single().Added.Select(r => r.StableId));
    }

    [Fact]
    public void PackagePatchKeepsADemotedEntryWhoseNameAClassicRuleWouldDrop()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged("Vendor.Docs_abc!App", "Help Viewer"), Apps.Packaged(Paint, "Paint")));
        catalog.MarkClassic("Vendor.Docs_abc!App");
        catalog.Patch(Apps.Read(Apps.Family(PaintFamily)));

        Assert.NotNull(catalog.Find("Vendor.Docs_abc!App"));
        Assert.Equal([Paint], core.Changes.Single().Removed);
    }

    [Fact]
    public void PackagePatchKeepsTheKindTheScanGave()
    {
        // Scanned classic (its family unknown to the package list) and also demoted: handed back as
        // packaged, its record would lose the target's alternative name and be sent as a change.
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Classic("Some.Tool!Main", "Tool", @"C:\t\toolbox.exe"), Apps.Packaged(Paint, "Paint")));
        catalog.MarkClassic("Some.Tool!Main");
        catalog.Patch(Apps.Read(Apps.Family("Vendor.New_abc", Apps.Packaged("Vendor.New_abc!App", "New App"))));

        Assert.Equal(["sync 2", "changed +1 -0"], core.Calls);
        Assert.Equal(["Vendor.New_abc!App"], core.Changes.Single().Added.Select(r => r.StableId));
    }

    [Fact]
    public void PackagePatchWithAnUnreadableFamilyIsRefused()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        var read = Apps.Read(Apps.Family("Vendor.New_abc", Apps.Packaged("Vendor.New_abc!App", "New App")),
            new FamilyRead("Vendor.Odd_abc", [], FamilyProblem.Io, unchecked((int)0x80070005)));

        Assert.Null(catalog.Patch(read));
        Assert.Equal(["sync 1"], core.Calls);
        Assert.Null(catalog.Find("Vendor.New_abc!App"));
    }

    [Fact]
    public void PackagePatchNeverListsTheOwnAumid()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        catalog.Patch(Apps.Read(Apps.Family("FlashLauncher.Flash_2t1dnn541ys5t", Apps.Packaged(Apps.Own, "Flash"))));

        Assert.Equal(["sync 1"], core.Calls);
        Assert.Null(catalog.Find(Apps.Own));
    }

    [Fact]
    public void PackagePatchBeforeTheFirstScanIsRefused()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        Assert.Null(catalog.Patch(Apps.Read(Apps.Family(PaintFamily, Apps.Packaged(Paint, "Paint")))));
        Assert.Empty(core.Calls);
    }

    [Fact]
    public void PackagePatchAfterASyncErrorSendsAFullSync()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        core.FailNext = true;
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint"), Apps.Classic(CharMap, "Character Map")));
        Assert.True(catalog.Dirty);
        catalog.Patch(Apps.Read(Apps.Family("Vendor.New_abc", Apps.Packaged("Vendor.New_abc!App", "New App"))));

        Assert.Equal(["sync 1", "sync 3"], core.Calls);
        Assert.False(catalog.Dirty);
    }

    [Fact]
    public void PackagePatchOfOneFamilyAmongThreeHundredIsCheap()
    {
        var entries = Enumerable.Range(0, 300).Select(i => i % 2 == 0
            ? Apps.Packaged($"Vendor.App{i}_abc!App", $"Application {i}", "1.2.3.4", i)
            : Apps.Classic($@"{{GUID}}\tool{i}.exe", $"Tool {i}", $@"C:\Program Files\Tool{i}\tool{i}.exe", i)).ToArray();
        var catalog = new AppCatalog(new FakeCore(), Apps.Own);
        catalog.Apply(Apps.Scan(entries));
        // Each patch changes the family, as an update does, so every one sends a change.
        var reads = new[] { "1.2.3.5", "1.2.3.4" }
            .Select(v => Apps.Read(Apps.Family("Vendor.App0_abc", Apps.Packaged("Vendor.App0_abc!App", "Application 0", v, 0)))).ToArray();
        var samples = new List<double>();
        for (var s = 0; s < 5; s++)
        {
            var before = ThreadCpu.Now();
            for (var i = 0; i < RescansPerSample; i++)
            {
                _ = catalog.Patch(reads[i % 2]);
            }
            samples.Add((ThreadCpu.Now() - before) / 10.0 / RescansPerSample);
        }
        var median = samples.Order().ElementAt(2);
        TestContext.Current.SendDiagnosticMessage($"patch of one family among 300: median {median:F1} us");
        Assert.True(median <= PatchOfOneFamilyBudgetUs, $"patch of one family among 300 took {median:F1} us > {PatchOfOneFamilyBudgetUs} us");
    }

    [Fact]
    public void PackageEventsStartOnePackageUpdate()
    {
        var timers = new FakeTimers();
        var updates = new List<IReadOnlyCollection<string>>();
        var scheduler = new RescanScheduler(timers, () => { }, "own", done => done([]), updates.Add);
        scheduler.OnSignal(new AppSignal.Package(PaintFamily, false));
        Assert.Empty(timers.Live);
        scheduler.OnSignal(new AppSignal.Package(PaintFamily, true));
        scheduler.OnSignal(new AppSignal.Package(PaintFamily.ToUpperInvariant(), true));
        Assert.Equal(RescanScheduler.QuietWindow, timers.Live.Single().Delay);
        timers.FireAll();

        Assert.Equal(0, scheduler.Started);
        Assert.Equal(1, scheduler.PackageUpdates);
        Assert.Equal([PaintFamily], updates.Single());
    }

    [Fact]
    public void PackageEventsInsideTheQuietWindowShareOneUpdate()
    {
        var timers = new FakeTimers();
        var updates = new List<IReadOnlyCollection<string>>();
        var scheduler = new RescanScheduler(timers, () => { }, "own", done => done([]), updates.Add);
        foreach (var family in new[] { "A.One_x", "B.Two_x", "C.Three_x" })
        {
            scheduler.OnSignal(new AppSignal.Package(family, true));
        }
        Assert.Single(timers.Live);
        timers.FireAll();

        Assert.Equal(0, scheduler.Started);
        Assert.Equal(["A.One_x", "B.Two_x", "C.Three_x"], updates.Single().Order());
    }

    [Fact]
    public void ADirectorySignalWithPackageEventsGivesOneFullRescan()
    {
        var timers = new FakeTimers();
        var updates = new List<IReadOnlyCollection<string>>();
        var scheduler = new RescanScheduler(timers, () => { }, "own", done => done([]), updates.Add);
        scheduler.OnSignal(new AppSignal.Package(PaintFamily, true));
        scheduler.OnSignal(new AppSignal.Directory());
        scheduler.OnSignal(new AppSignal.Package("B.Two_x", true));
        timers.FireAll();

        Assert.Equal(1, scheduler.Started);
        Assert.Empty(updates);
        // The full scan covered those families: none is left over for the next update.
        scheduler.Finished(null);
        scheduler.OnSignal(new AppSignal.Package("C.Three_x", true));
        timers.FireAll();
        Assert.Equal(["C.Three_x"], updates.Single());
    }

    [Fact]
    public void APackageEventWithoutAFamilyRescansFully()
    {
        var timers = new FakeTimers();
        var updates = new List<IReadOnlyCollection<string>>();
        var scheduler = new RescanScheduler(timers, () => { }, "own", done => done([]), updates.Add);
        scheduler.OnSignal(new AppSignal.Package("", true));
        timers.FireAll();

        Assert.Equal(1, scheduler.Started);
        Assert.Empty(updates);
    }

    [Fact]
    public void APackageEventDuringAnUpdateQueuesExactlyOneMore()
    {
        var timers = new FakeTimers();
        var updates = new List<IReadOnlyCollection<string>>();
        var scheduler = new RescanScheduler(timers, () => { }, "own", done => done([]), updates.Add);
        scheduler.OnSignal(new AppSignal.Package("A.One_x", true));
        timers.FireAll();
        scheduler.OnSignal(new AppSignal.Package("B.Two_x", true));
        scheduler.OnSignal(new AppSignal.Package("C.Three_x", true));
        Assert.Empty(timers.Live);
        scheduler.Finished(null);
        timers.FireAll();
        Assert.Equal(2, scheduler.PackageUpdates);
        Assert.Equal(["B.Two_x", "C.Three_x"], updates[1].Order());
        scheduler.Finished(null);
        timers.FireAll();
        Assert.Equal(2, scheduler.PackageUpdates);

        // A launch failure during an update, with a family waiting, makes the next run the full scan.
        scheduler.OnSignal(new AppSignal.Package("D.Four_x", true));
        timers.FireAll();
        scheduler.OnSignal(new AppSignal.Package("E.Five_x", true));
        scheduler.Now();
        scheduler.Finished(null);
        timers.FireAll();
        Assert.Equal(3, scheduler.PackageUpdates);
        Assert.Equal(1, scheduler.Started);
    }

    [Fact]
    public void NowAfterAPackageUpdateStartsTheFullScanAtOnce()
    {
        var timers = new FakeTimers();
        var updates = new List<IReadOnlyCollection<string>>();
        var scheduler = new RescanScheduler(timers, () => { }, "own", done => done([]), updates.Add);
        scheduler.OnSignal(new AppSignal.Package(PaintFamily, true));
        timers.FireAll();
        Assert.Equal(1, scheduler.PackageUpdates);

        scheduler.Finished(null);
        scheduler.Now();
        Assert.Equal(1, scheduler.Started);
        Assert.Empty(timers.Live);
    }

    [Fact]
    public void PackageReadRunsOnTheCatalogWorkerAndTimesOut()
    {
        var source = new FakeSource();
        source.Results.Enqueue(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        var packages = new FakePackageSource();
        packages.Results.Enqueue(Apps.Read(Apps.Family(PaintFamily, Apps.Packaged(Paint, "Paint"))));
        var stampReads = 0;
        var results = new System.Collections.Concurrent.BlockingCollection<TimedScan>();
        using (var worker = new ScanWorker(source, TimeSpan.FromMilliseconds(200), a => a(), ApartmentState.MTA, () =>
        {
            stampReads++;
            return [1];
        }, packages))
        {
            worker.RequestPackages([PaintFamily], results.Add);
            Assert.True(results.TryTake(out var read, 5000, TestContext.Current.CancellationToken));
            Assert.IsType<AppScan.Packages>(read!.Scan);
            Assert.Null(read.Stamps);
            Assert.NotEqual(0, read.StartedAt);
            Assert.Equal("catalog", packages.ThreadName);
            Assert.Equal(0, stampReads);

            packages.Hang = true;
            worker.RequestPackages(null, results.Add);
            Assert.True(results.TryTake(out var late, 5000, TestContext.Current.CancellationToken));
            Assert.IsType<AppScan.TimedOut>(late!.Scan);
            // The hung read ends with its cancel, and the worker takes the next request.
            worker.Request(results.Add);
            Assert.True(results.TryTake(out var scan, 5000, TestContext.Current.CancellationToken));
            Assert.IsType<AppScan.Done>(scan!.Scan);
            Assert.Equal([1L], scan.Stamps);
        }
        Assert.Equal(2, packages.Requests.Count);
        Assert.Equal([PaintFamily], packages.Requests[0]!);
        Assert.Null(packages.Requests[1]);
    }

    private const string Family = "Vendor.App_abc";
    private const string FullName = "Vendor.App_1.0.0.0_x64__abc";

    // A whole manifest around the given Applications content, written to a file of its own, since the
    // reader under test opens files exactly as the app does.
    private static string ManifestFile(string applications, string doctype = "", string afterApplications = "") => WriteManifest(
        $"""
        <?xml version="1.0" encoding="utf-8"?>
        {doctype}<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
                 xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10">
          <Identity Name="Vendor.App" Publisher="CN=Vendor" Version="1.0.0.0" />
          <!-- a comment -->
          <Applications>{applications}</Applications>{afterApplications}
        </Package>
        """);

    // Under the test output, as the other tests' files are; the reading helpers delete it.
    private static string WriteManifest(string text)
    {
        var path = ManifestPath();
        File.WriteAllText(path, text, new System.Text.UTF8Encoding(false));
        return path;
    }

    // A fresh output folder has no test-tmp yet; without it a missing file reads as a missing path.
    private static string ManifestPath()
    {
        var folder = Path.Combine(AppContext.BaseDirectory, "test-tmp");
        Directory.CreateDirectory(folder);
        return Path.Combine(folder, $"manifest-{Guid.NewGuid():N}.xml");
    }

    // The missing-file test never wrote one, and File.Delete throws when the folder is gone.
    private static void Remove(string path)
    {
        if (File.Exists(path))
        {
            File.Delete(path);
        }
    }

    private static IReadOnlyList<(string AppId, string DisplayName)> Listed(string path)
    {
        try
        {
            using var manifest = Flash.App.Platform.XmlLiteManifest.Open(path);
            return PackageManifest.ListedApps(manifest);
        }
        finally
        {
            Remove(path);
        }
    }

    // The family read the app does, with a fake resolver standing in for SHLoadIndirectString.
    private static FamilyRead ReadFamily(string path, Func<string, string?>? resolve = null)
    {
        try
        {
            return PackageManifest.Read(Family, () => Flash.App.Platform.XmlLiteManifest.Open(path), "Vendor.App", FullName, 7, "1.0.0.0", resolve ?? (_ => null));
        }
        finally
        {
            Remove(path);
        }
    }

    [Fact]
    public void ManifestListsEachApplicationOnce()
    {
        var path = ManifestFile("""
            <Application Id="Main" Executable="a.exe">
              <uap:VisualElements DisplayName="Main App" Description="d">
                <uap:SplashScreen Image="s.png" />
              </uap:VisualElements>
              <Extensions><uap:Extension Category="windows.protocol"><uap:Protocol Name="x" /></uap:Extension></Extensions>
            </Application>
            <Application Id="Second" Executable="b.exe">
              <VisualElements DisplayName="ms-resource:AppName" Description="d" />
            </Application>
            """);
        Assert.Equal([("Main", "Main App"), ("Second", "ms-resource:AppName")], Listed(path));
    }

    [Fact]
    public void ManifestListsADuplicateIdOnceWithTheFirstName()
    {
        var path = ManifestFile("""
            <Application Id="Main"><uap:VisualElements DisplayName="Main App" /></Application>
            <Application Id="main"><uap:VisualElements DisplayName="Copy" /></Application>
            <Application Id="Main"><uap:VisualElements DisplayName="Again" /></Application>
            """);
        Assert.Equal([("Main", "Main App")], Listed(path));
    }

    [Fact]
    public void ManifestSkipsAnAppWithoutADisplayName()
    {
        var path = ManifestFile("""
            <Application Id="NoName"><uap:VisualElements Description="d" /></Application>
            <Application Id="Empty"><uap:VisualElements DisplayName="" /></Application>
            <Application Id="NoVisuals" Executable="c.exe" />
            <Application Id="Main"><uap:VisualElements DisplayName="Main App" /></Application>
            """);
        Assert.Equal([("Main", "Main App")], Listed(path));
    }

    [Fact]
    public void ManifestDropsAppListEntryNone()
    {
        var path = ManifestFile("""
            <Application Id="Main"><uap:VisualElements DisplayName="Main App" AppListEntry="default" /></Application>
            <Application Id="Hidden"><uap:VisualElements DisplayName="Hidden App" AppListEntry="None" /></Application>
            <Application Id="Lower"><uap:VisualElements DisplayName="Lower App" AppListEntry="none" /></Application>
            """);
        Assert.Equal([("Main", "Main App")], Listed(path));
    }

    [Fact]
    public void ManifestTakesVisualElementsOnlyDirectlyUnderItsApplication()
    {
        var path = ManifestFile("""
            <Application Id="Main"><Extensions><Extension><uap:VisualElements DisplayName="Nested" /></Extension></Extensions></Application>
            """, afterApplications: """<Extensions><Extension><uap:VisualElements DisplayName="Stray" /></Extension></Extensions>""");
        Assert.Empty(Listed(path));
    }

    [Fact]
    public void ManifestFamilyGivesIdsUnderTheFamilyWithTheirResolvedNames()
    {
        var path = ManifestFile("""
            <Application Id="Main"><uap:VisualElements DisplayName="Main App" /></Application>
            <Application Id="Second"><uap:VisualElements DisplayName="ms-resource:AppName" /></Application>
            """);
        var read = ReadFamily(path, source => source == $"@{{{FullName}? ms-resource://Vendor.App/resources/AppName}}" ? "Second App" : null);

        Assert.Equal(FamilyProblem.None, read.Problem);
        Assert.Equal(Family, read.FamilyName);
        Assert.Equal(
            [new AppEntry($"{Family}!Main", "Main App", AppKind.Packaged, null, 7, "1.0.0.0"), new AppEntry($"{Family}!Second", "Second App", AppKind.Packaged, null, 7, "1.0.0.0")],
            read.Entries);
    }

    [Theory]
    [InlineData("ms-resource:AppName", "ms-resource://Vendor.App/AppName")]
    [InlineData("ms-resource:/Res/AppName", "ms-resource://Vendor.App/Res/AppName")]
    [InlineData("ms-resource://Other.Pkg/AppName", "ms-resource://Other.Pkg/AppName")]
    [InlineData("ms-resource:Resources/AppName", "ms-resource://Vendor.App/Resources/AppName")]
    public void ManifestFamilyResolvesEachResourceFormThroughItsCandidates(string displayName, string resolvable)
    {
        var path = ManifestFile($"""<Application Id="Main"><uap:VisualElements DisplayName="{displayName}" /></Application>""");
        var tried = new List<string>();
        var read = ReadFamily(path, source =>
        {
            tried.Add(source);
            return source == $"@{{{FullName}? {resolvable}}}" ? "Resolved" : null;
        });

        Assert.Equal(FamilyProblem.None, read.Problem);
        Assert.Equal("Resolved", read.Entries.Single().Name);
        // Tried in the launchers' order, stopping at the first that resolves.
        Assert.Equal($"@{{{FullName}? {resolvable}}}", tried[^1]);
        Assert.Equal(PackageManifest.NameSources(displayName, "Vendor.App", FullName).Take(tried.Count), tried);
    }

    [Fact]
    public void ManifestFamilyWithAnUnresolvedNameHasANameProblem()
    {
        var path = ManifestFile("""
            <Application Id="Main"><uap:VisualElements DisplayName="Main App" /></Application>
            <Application Id="Second"><uap:VisualElements DisplayName="ms-resource:Missing" /></Application>
            """);
        var read = ReadFamily(path, _ => "");

        Assert.Equal(FamilyProblem.Name, read.Problem);
        Assert.Empty(read.Entries);
    }

    [Fact]
    public void ManifestWithADtdMakesTheFamilyUnreadable()
    {
        var path = ManifestFile("""<Application Id="Main"><uap:VisualElements DisplayName="&x;" /></Application>""",
            """<!DOCTYPE Package [<!ENTITY x "Expanded">]>""");
        var read = ReadFamily(path, _ => "never");

        Assert.Equal(FamilyProblem.Io, read.Problem);
        // WC_E_DTDPROHIBITED: refused as a DTD, not failed later on the entity.
        Assert.Equal(unchecked((int)0xC00CEE4F), read.HResult);
        Assert.Empty(read.Entries);
    }

    [Theory]
    [InlineData("""<Application Id="Main"><uap:VisualElements DisplayName="Main App" /></Applications>""")]
    [InlineData("""<Application Id="Main"><uap:VisualElements DisplayName="Main App" /></Application><Application Id="Broken" """)]
    [InlineData("""<Application Id="Main" Id="Twice"><uap:VisualElements DisplayName="Main App" /></Application>""")]
    [InlineData("""<Application Id="Main"><bad:VisualElements DisplayName="Main App" /></Application>""")]
    public void MalformedManifestMakesTheFamilyUnreadable(string applications)
    {
        // A good app before the break still gives no entries: the document fails as a whole.
        var read = ReadFamily(ManifestFile(applications));

        Assert.Equal(FamilyProblem.Io, read.Problem);
        Assert.Equal(0xC00CE000u, (uint)read.HResult & 0xFFFFF000u);
        Assert.Empty(read.Entries);
    }

    [Fact]
    public void TruncatedOrEmptyManifestMakesTheFamilyUnreadable()
    {
        var truncated = ReadFamily(WriteManifest("""<?xml version="1.0"?><Package><Applications><Application Id="Main">"""));
        var empty = ReadFamily(WriteManifest(""));

        Assert.Equal(FamilyProblem.Io, truncated.Problem);
        Assert.Equal(FamilyProblem.Io, empty.Problem);
        Assert.True(truncated.HResult < 0 && empty.HResult < 0);
    }

    [Fact]
    public void MissingManifestMakesTheFamilyUnreadable()
    {
        var read = ReadFamily(ManifestPath());

        Assert.Equal(FamilyProblem.Io, read.Problem);
        // HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND).
        Assert.Equal(unchecked((int)0x80070002), read.HResult);
    }

    [Fact]
    public void UnreadableManifestFamilyRefusesThePatchSoTheFullScanRuns()
    {
        var core = new FakeCore();
        var catalog = new AppCatalog(core, Apps.Own);
        catalog.Apply(Apps.Scan(Apps.Packaged(Paint, "Paint")));
        var broken = ReadFamily(ManifestFile("""<Application Id="Main"><uap:VisualElements DisplayName="New App" /></Applicatio>"""), _ => "x");

        Assert.Null(catalog.Patch(Apps.Read(broken)));
        Assert.Equal(["sync 1"], core.Calls);
    }

    [Theory]
    [InlineData("Paint", "Paint")]
    [InlineData("ms-resource:AppName", "@{Vendor.App_1.0.0.0_x64__abc? ms-resource://Vendor.App/resources/AppName}|@{Vendor.App_1.0.0.0_x64__abc? ms-resource://Vendor.App/AppName}|@{Vendor.App_1.0.0.0_x64__abc? ms-resource:///resources/AppName}|@{Vendor.App_1.0.0.0_x64__abc? ms-resource:///AppName}")]
    [InlineData("ms-resource:/Res/AppName", "@{Vendor.App_1.0.0.0_x64__abc? ms-resource://Vendor.App/Res/AppName}|@{Vendor.App_1.0.0.0_x64__abc? ms-resource:///Res/AppName}")]
    [InlineData("ms-resource://Other.Pkg/AppName", "@{Vendor.App_1.0.0.0_x64__abc? ms-resource://Other.Pkg/AppName}")]
    [InlineData("ms-resource:Resources/AppName", "@{Vendor.App_1.0.0.0_x64__abc? ms-resource://Vendor.App/Resources/AppName}|@{Vendor.App_1.0.0.0_x64__abc? ms-resource:///Resources/AppName}")]
    [InlineData("MS-RESOURCE:AppName", "@{Vendor.App_1.0.0.0_x64__abc? ms-resource://Vendor.App/resources/AppName}|@{Vendor.App_1.0.0.0_x64__abc? ms-resource://Vendor.App/AppName}|@{Vendor.App_1.0.0.0_x64__abc? ms-resource:///resources/AppName}|@{Vendor.App_1.0.0.0_x64__abc? ms-resource:///AppName}")]
    public void ResourceNameSourcesFollowTheLaunchersRules(string displayName, string expected)
    {
        Assert.Equal(expected.Split('|'), PackageManifest.NameSources(displayName, "Vendor.App", "Vendor.App_1.0.0.0_x64__abc"));
    }
}
