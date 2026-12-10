using Flash.Core;
using Flash.Kit.Files;

namespace Flash.Kit.Tests;

public sealed class WatchPathTests
{
    private const string R = WatchRig.Root;

    private static FileChange Created(string path) => new(FileChangeKind.Created, false, path, "");

    private static FileChange Removed(string path, bool dir = false) => new(FileChangeKind.Removed, dir, path, "");

    private static FileChange RescanDir(string path) => new(FileChangeKind.RescanDirectory, true, path, "");

    private static readonly FileChange _all = new(FileChangeKind.RescanAll, false, "", "");

    private static WatchSpec Spec(string? child = "a", string root = R) =>
        new(root, child, child is null ? root : FilePaths.Join(root, child), child is not null);

    private static List<Mapped> Map(Action<ChangeMapper, List<Mapped>> act, SkipRules? rules = null, ILongNames? names = null, IReadOnlyList<string>? own = null)
    {
        var mapper = new ChangeMapper(rules ?? new SkipRules(["node_modules", "bin"], true), own ?? [], names ?? new FakeLongNames());
        var into = new List<Mapped>();
        act(mapper, into);
        return into;
    }

    // Plan

    [Fact]
    public void WatchPlanWatchesEveryEnteredChildAndNoSkippedOne()
    {
        var rig = new WatchRig();
        rig.Start();
        Assert.True(rig.Started);
        Assert.False(rig.RootWatch.Recursive);
        Assert.True(rig.Child("a").Recursive);
        Assert.True(rig.Watchers.Watching(@"C:\r\b"));
        Assert.True(rig.Watchers.Watching(@"C:\r\cloud"));
        foreach (var skipped in new[] { "node_modules", "AppData", ".git", "Mac.app", "link", "virt", "file.txt" })
        {
            Assert.False(rig.Watchers.Watching(FilePaths.Join(R, skipped)), skipped);
        }
        Assert.Equal(4, rig.Watchers.All.Count);
    }

    [Fact]
    public void WatchPlanFollowsTheCoreRules()
    {
        // The plan reads the rules the core reports: a dot-folder is watched once hidden folders are
        // not skipped, and a name dropped from the skip list is watched at once.
        var rig = new WatchRig(new SkipRules(["AppData"], false));
        rig.Start();
        Assert.True(rig.Watchers.Watching(@"C:\r\.git"));
        Assert.True(rig.Watchers.Watching(@"C:\r\node_modules"));
        Assert.False(rig.Watchers.Watching(@"C:\r\AppData"));
        Assert.False(rig.Watchers.Watching(@"C:\r\Mac.app"));
    }

    [Fact]
    public void VirtualFolderGetsNoHandle()
    {
        var rig = new WatchRig();
        rig.Names.Long[@"C:\r\virt"] = @"C:\r\virt";
        rig.Start();
        Assert.False(rig.Watchers.Watching(@"C:\r\virt"));
        Assert.DoesNotContain(rig.Names.Asked, a => a.Contains("virt", StringComparison.Ordinal));
        Assert.Equal(1, rig.Counts.Unwatched);
    }

    [Fact]
    public void CloudFolderIsWatchedAndJunctionIsNot()
    {
        var rig = new WatchRig();
        rig.Folders.Listings[R].Add(new FolderEntry("od", FolderEntry.DirectoryBit | 0x400000, 0));
        rig.Start();
        Assert.True(rig.Watchers.Watching(@"C:\r\cloud"));
        Assert.True(rig.Watchers.Watching(@"C:\r\od"));
        Assert.False(rig.Watchers.Watching(@"C:\r\link"));
    }

    [Fact]
    public void RootWithTooManyChildrenGetsOneRecursiveWatch()
    {
        var roots = new RootSet([R], 0, 0);
        var many = Enumerable.Range(0, WatchPlan.Ceiling + 1).Select(i => FakeFolders.Dir($"c{i}")).ToList();
        var plan = WatchPlan.Build(roots, new SkipRules([], true), _ => many, r => r);
        Assert.Single(plan.Watches);
        Assert.True(plan.Watches[0].Recursive);
        Assert.True(plan.Watches[0].IsRoot);
    }

    [Fact]
    public void CeilingIsSharedAcrossRoots()
    {
        var roots = new RootSet([@"C:\one", @"C:\two"], 0, 0);
        var plan = WatchPlan.Build(roots, new SkipRules([], true), r => [.. Enumerable.Range(0, 3).Select(i => FakeFolders.Dir($"c{i}"))], r => r, ceiling: 4);
        Assert.Equal(4, plan.Watches.Count(w => w.Root == @"C:\one"));
        var two = plan.Watches.Where(w => w.Root == @"C:\two").ToList();
        Assert.Single(two);
        Assert.True(two[0].Recursive);
    }

    [Fact]
    public void NewTopLevelFolderIsWatchedBeforeItsCreatedIsSent()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Folders.Listings[R].Add(FakeFolders.Dir("new"));
        rig.Log.Clear();
        rig.RootWatch.Events.Created("new");
        rig.Window();
        Assert.Equal([@"start C:\r\new r", "send 1"], rig.Log);
        Assert.Equal([Created(@"C:\r\new")], rig.Sent);
        Assert.Contains(rig.Timing, t => t.StartsWith("files watch started=5 ", StringComparison.Ordinal));
    }

    [Fact]
    public void RemovedChildDisposesItsWatchFirst()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Log.Clear();
        rig.RootWatch.Events.Deleted("a");
        rig.Window();
        Assert.Equal([@"dispose C:\r\a", "send 1"], rig.Log);
        Assert.Equal([Removed(@"C:\r\a")], rig.Sent);
    }

    [Fact]
    public void RenamedChildWatchIsDisposedFirst()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Folders.Listings[R].Add(FakeFolders.Dir("a2"));
        rig.Log.Clear();
        rig.RootWatch.Events.Renamed("a", "a2");
        rig.Window();
        Assert.Equal([@"dispose C:\r\a", @"start C:\r\a2 r", "send 1"], rig.Log);
        Assert.Equal([new FileChange(FileChangeKind.Renamed, false, @"C:\r\a2", @"C:\r\a")], rig.Sent);
    }

    [Fact]
    public void OverflowedChildGetsTheLargerBuffer()
    {
        var rig = new WatchRig();
        rig.Start();
        Assert.Equal(WatchPlan.StartBuffer, rig.Child("a").BufferBytes);
        rig.Child("a").Events.Overflow();
        rig.Loop.Run();
        Assert.Equal(WatchPlan.MaxBuffer, rig.Child("a").BufferBytes);
        Assert.Equal(WatchPlan.StartBuffer, rig.Child("b").BufferBytes);
    }

    [Fact]
    public void RaiseSetsTheSizeBeforeTheRescan()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Log.Clear();
        rig.Child("a").Events.Overflow();
        rig.Window();
        // Nothing was queued when the size was set: the rescan comes after the restart it covers.
        Assert.Equal([$@"buffer C:\r\a {WatchPlan.MaxBuffer} waiting=0", "send 1"], rig.Log);
        Assert.Equal([RescanDir(@"C:\r\a")], rig.Sent);
    }

    [Fact]
    public void ZeroBytesAtTheCeilingIsCountedNotRaised()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Child("a").Events.Overflow();
        rig.Window();
        rig.Status(IndexState.Scanning);
        rig.Status(IndexState.Ready);
        rig.Log.Clear();
        rig.Child("a").Events.Overflow();
        rig.Window();
        Assert.DoesNotContain(rig.Log, l => l.StartsWith("buffer", StringComparison.Ordinal));
        Assert.Contains(rig.Timing, t => t.Contains(" overflow=2 ", StringComparison.Ordinal));
        Assert.Equal(2, rig.Sent.Count(c => c == RescanDir(@"C:\r\a")));
    }

    [Fact]
    public void NetworkRootBufferNeverExceedsTheLimit()
    {
        var rig = new WatchRig();
        rig.Folders.Volumes[R] = VolumeKind.Network;
        rig.Path.StartBuffer = 1 << 20;
        rig.Start();
        rig.Child("a").Events.Overflow();
        rig.Loop.Run();
        Assert.All(rig.Watchers.All, w => Assert.True(w.BufferBytes <= WatchPlan.MaxBuffer));
        Assert.Equal(WatchPlan.MaxBuffer, RescanPolicy.RaisedBuffer(WatchPlan.MaxBuffer));
    }

    // Mapping

    [Theory]
    [InlineData("created")]
    [InlineData("deleted")]
    [InlineData("renamed")]
    [InlineData("old-half")]
    [InlineData("new-half")]
    [InlineData("own-folder")]
    [InlineData("skipped-ancestor")]
    [InlineData("skip-name-last")]
    [InlineData("short")]
    [InlineData("over-long")]
    public void EveryOsSignalMapsToItsKind(string signal)
    {
        var names = new FakeLongNames();
        names.Long[@"C:\r\a\PROGRA~1.TXT"] = @"C:\r\a\Program file.txt";
        var deep = string.Join('\\', Enumerable.Repeat(new string('d', 200), 21));
        var spec = signal == "own-folder" ? Spec(null, @"C:\flash") : Spec();
        var into = Map((m, into) =>
        {
            switch (signal)
            {
                case "created": m.Created(spec, "x", into); break;
                case "deleted": m.Deleted(spec, "x", into); break;
                case "renamed": m.Renamed(spec, "x", "y", into); break;
                case "old-half": m.Renamed(spec, "x", null, into); break;
                case "new-half": m.Renamed(spec, null, "y", into); break;
                case "own-folder": m.Created(spec, @"data\files.idx", into); break;
                case "skipped-ancestor": m.Created(spec, @"node_modules\x", into); break;
                case "skip-name-last": m.Created(spec, "bin", into); break;
                case "short": m.Created(spec, "PROGRA~1.TXT", into); break;
                case "over-long": m.Created(spec, deep + @"\x", into); break;
                default: break;
            }
        }, names: names, own: [@"C:\flash\data"]);
        FileChange[] expected = signal switch
        {
            "created" => [Created(@"C:\r\a\x")],
            "deleted" => [Removed(@"C:\r\a\x")],
            "renamed" => [new FileChange(FileChangeKind.Renamed, false, @"C:\r\a\y", @"C:\r\a\x")],
            "old-half" => [Removed(@"C:\r\a\x")],
            "new-half" => [Created(@"C:\r\a\y")],
            "own-folder" or "skipped-ancestor" => [],
            "skip-name-last" => [Created(@"C:\r\a\bin")],
            "short" => [Created(@"C:\r\a\Program file.txt")],
            _ => [RescanDir(FilePaths.Join(@"C:\r\a", DeepestUnder(deep)))],
        };
        Assert.Equal(expected, into.Select(m => m.Change));
        Assert.All(into, m => Assert.True(FilePaths.Utf8Bytes(m.Change.Path) <= FilePaths.MaxRecordBytes));
    }

    private static string DeepestUnder(string deep)
    {
        var at = FilePaths.Join(@"C:\r\a", deep);
        while (FilePaths.Utf8Bytes(at) > FilePaths.MaxRecordBytes)
        {
            at = FilePaths.Parent(at)!;
        }
        return at[(@"C:\r\a".Length + 1)..];
    }

    [Fact]
    public void SkippedComponentsAreDroppedBeforeTheCore()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Child("a").Events.Created(@"node_modules\pkg\index.js");
        rig.Child("a").Events.Created(@".cache\x");
        rig.Child("a").Events.Created(@"Doc.pages\inner");
        rig.Child("a").Events.Created("kept");
        rig.Window();
        Assert.Equal([Created(@"C:\r\a\kept")], rig.Sent);
        Assert.Contains(rig.Timing, t => t.StartsWith("files batch ", StringComparison.Ordinal) && t.EndsWith(" dropped=3", StringComparison.Ordinal));
    }

    [Fact]
    public void DotFilesAndFilesWithASkipNameAreSent()
    {
        var into = Map((m, into) =>
        {
            m.Created(Spec(), ".env", into);
            m.Created(Spec(), ".gitignore", into);
            m.Created(Spec(), "bin", into);
        });
        Assert.Equal([Created(@"C:\r\a\.env"), Created(@"C:\r\a\.gitignore"), Created(@"C:\r\a\bin")], into.Select(m => m.Change));
    }

    [Fact]
    public void PathsUseTheCoreRootSpelling()
    {
        var drive = new WatchSpec(@"C:\", "Users", @"\\?\C:\Users", true);
        var spelled = new WatchSpec(@"c:\Data", null, @"C:\DATA", false);
        var into = Map((m, into) =>
        {
            m.Created(drive, "x", into);
            m.Created(spelled, "y", into);
        });
        Assert.Equal([Created(@"C:\Users\x"), Created(@"c:\Data\y")], into.Select(m => m.Change));
    }

    [Fact]
    public void OwnDataFolderEventsAreDropped()
    {
        var into = Map((m, into) =>
        {
            m.Created(Spec("Flash", @"C:\Users\u\AppData\Local\Packages"), @"LocalState\index\files.idx", into);
            m.Created(Spec("Flash", @"C:\Users\u\AppData\Local\Packages"), @"other.txt", into);
        }, rules: new SkipRules([], true), own: [@"C:\Users\u\AppData\Local\Packages\Flash\LocalState"]);
        Assert.Equal([Created(@"C:\Users\u\AppData\Local\Packages\Flash\other.txt")], into.Select(m => m.Change));
    }

    [Fact]
    public void UnpairedHalvesBecomeRemoveAndCreate()
    {
        var into = Map((m, into) =>
        {
            m.Renamed(Spec(), "gone", null, into);
            m.Renamed(Spec(), null, "came", into);
        });
        Assert.Equal([Removed(@"C:\r\a\gone"), Created(@"C:\r\a\came")], into.Select(m => m.Change));
    }

    [Fact]
    public void LoneHalfNeverUsesTheWatchedFolderPath()
    {
        var into = Map((m, into) =>
        {
            m.Renamed(Spec(), "x", null, into);
            m.Renamed(Spec(), null, "y", into);
            m.Renamed(Spec(), null, null, into);
        });
        Assert.DoesNotContain(into, m => m.Change.Path == @"C:\r\a" || m.Change.Path.EndsWith('\\'));
        Assert.Equal(2, into.Count);
    }

    [Fact]
    public void MoveBetweenChildrenIsRemoveAndCreate()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Child("a").Events.Renamed("doc.txt", null);
        rig.Child("b").Events.Renamed(null, "doc.txt");
        rig.Window();
        Assert.Equal([Removed(@"C:\r\a\doc.txt"), Created(@"C:\r\b\doc.txt")], rig.Sent);
    }

    [Fact]
    public void ShortLookingNameIsExpanded()
    {
        var names = new FakeLongNames();
        names.Long[@"C:\r\a\LONGNA~1"] = @"C:\r\a\Long name folder";
        var into = Map((m, into) => m.Created(Spec(), "LONGNA~1", into), names: names);
        Assert.Equal([Created(@"C:\r\a\Long name folder")], into.Select(m => m.Change));
    }

    [Fact]
    public void GoneShortNameRescansTheParent()
    {
        var into = Map((m, into) => m.Deleted(Spec(), @"sub\LONGNA~1.TXT", into));
        Assert.Equal([new Mapped(RescanDir(@"C:\r\a\sub"), true)], into);
    }

    [Fact]
    public void GoneShortNamesInOneParentCostOneRescan()
    {
        var rig = new WatchRig();
        rig.Start();
        foreach (var n in new[] { "AAAAAA~1.TXT", "BBBBBB~1.TXT", "CCCCCC~1.TXT" })
        {
            rig.Child("a").Events.Deleted(@"sub\" + n);
        }
        rig.Window();
        Assert.Equal([RescanDir(@"C:\r\a\sub")], rig.Sent);
        Assert.Contains(rig.Timing, t => t.Contains(" short_rescan=1 ", StringComparison.Ordinal));
    }

    [Theory]
    [InlineData("PROGRA~1", true)]
    [InlineData("DOCUME~1.TXT", true)]
    [InlineData("REPORT~1.HTML", false)]
    [InlineData("my~1 long folder name", false)]
    [InlineData("tilde~x", false)]
    public void LongExtensionIsNeverTreatedAsShort(string name, bool looksShort) =>
        Assert.Equal(looksShort, ChangeMapper.LooksShort(name));

    [Fact]
    public void OverLongEventRescansItsDeepestNameableAncestor()
    {
        var deep = string.Join('\\', Enumerable.Repeat(new string('é', 100), 25));
        var into = Map((m, into) =>
        {
            m.Created(Spec(), deep + @"\leaf", into);
            m.Deleted(Spec(null, new string('r', 4200)), "x", into);
        });
        Assert.Single(into);
        Assert.Equal(FileChangeKind.RescanDirectory, into[0].Change.Kind);
        Assert.True(FilePaths.Utf8Bytes(into[0].Change.Path) <= FilePaths.MaxRecordBytes);
        Assert.StartsWith(@"C:\r\a\", into[0].Change.Path, StringComparison.Ordinal);
        Assert.True(FilePaths.Utf8Bytes(into[0].Change.Path + @"\" + new string('é', 100)) > FilePaths.MaxRecordBytes);
    }

    [Fact]
    public void LongPathCallsUseTheVerbatimPrefix()
    {
        var local = @"C:\" + new string('x', 300);
        var share = @"\\server\share\" + new string('y', 300);
        Assert.Equal(@"\\?\" + local, FilePaths.ForWin32(local));
        Assert.Equal(@"\\?\UNC\server\share\" + new string('y', 300), FilePaths.ForWin32(share));
        Assert.Equal(@"C:\short", FilePaths.ForWin32(@"C:\short"));
        Assert.Equal(@"\\?\C:\keep", FilePaths.ForWin32(@"\\?\C:\keep"));
    }

    [Fact]
    public void AddedPrefixNeverReachesARecord()
    {
        var local = @"C:\" + new string('x', 300);
        Assert.Equal(local, FilePaths.WithoutAddedPrefix(local, @"\\?\" + local));
        Assert.Equal(@"\\server\share\z", FilePaths.WithoutAddedPrefix(@"\\server\share\z", @"\\?\UNC\server\share\z"));
        Assert.Equal(@"\\?\C:\keep", FilePaths.WithoutAddedPrefix(@"\\?\C:\keep", @"\\?\C:\keep"));
        var names = new FakeLongNames();
        names.Long[local + @"\a\LONGNA~1"] = @"\\?\" + local + @"\a\Long";
        var into = Map((m, into) => m.Created(new WatchSpec(local, "a", local + @"\a", true), "LONGNA~1", into), names: names);
        Assert.DoesNotContain(into, m => m.Change.Path.StartsWith(@"\\?\", StringComparison.Ordinal));
    }

    [Fact]
    public void WatchPathNeverOpensAFile()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Child("a").Events.Created("x.txt");
        rig.Child("a").Events.Deleted("y.txt");
        rig.RootWatch.Events.Created("top.txt");
        rig.Window();
        Assert.All(rig.Folders.Calls, c => Assert.Contains(c, new[] { "list", "entry", "volume", "reach" }));
        Assert.DoesNotContain("reach", rig.Folders.Calls);
    }

    // Funnel

    [Fact]
    public void OneCallPerWindow()
    {
        var rig = new WatchRig();
        rig.Start();
        for (var i = 0; i < 500; i++)
        {
            rig.Child(i % 2 == 0 ? "a" : "b").Events.Created($"f{i}");
        }
        rig.Loop.Advance(TimeSpan.FromMilliseconds(100));
        Assert.Empty(rig.Batches);
        rig.Window();
        Assert.Single(rig.Batches);
        Assert.Equal(500, rig.Batches[0].Length);
        Assert.Equal("f0", rig.Batches[0][0].Path[(@"C:\r\a\".Length)..]);
    }

    [Fact]
    public void LargeWindowForOneChildBecomesItsRescan()
    {
        var rig = new WatchRig();
        rig.Start();
        for (var i = 0; i <= ChangeWindow.CollapseAt; i++)
        {
            rig.Child("a").Events.Created($"f{i}");
        }
        rig.Child("b").Events.Created("kept");
        rig.Window();
        Assert.Equal([RescanDir(@"C:\r\a"), Created(@"C:\r\b\kept")], rig.Sent);
        Assert.Contains(rig.Timing, t => t.Contains(" collapsed=1 ", StringComparison.Ordinal));
    }

    [Fact]
    public void RescanAllReplacesTheWindow()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Child("a").Events.Created("x");
        rig.RootWatch.Events.Overflow();
        rig.Child("b").Events.Created("y");
        rig.Window();
        Assert.Equal([_all], rig.Sent);
    }

    [Fact]
    public void FunnelIsTheOnlyCaller()
    {
        var window = new ChangeWindow();
        for (var i = 0; i < ChangeWindow.MaxRecords + 5; i++)
        {
            window.Add(Created($@"C:\r\f{i}"), null);
        }
        var (batches, counts) = window.Take();
        Assert.Equal(2, batches.Count);
        Assert.Equal(ChangeWindow.MaxRecords, batches[0].Length);
        Assert.Equal(ChangeWindow.MaxRecords + 5, counts.Records);
        // The watch path hands the core nothing but through its funnel, on the loop, in OS order.
        var rig = new WatchRig();
        rig.Start();
        rig.Child("a").Events.Created("1");
        rig.Child("b").Events.Created("2");
        rig.Loop.Run();
        Assert.Empty(rig.Batches);
        rig.Window();
        Assert.Equal([Created(@"C:\r\a\1"), Created(@"C:\r\b\2")], rig.Sent);
    }

    // Overflow, errors, recreate

    [Fact]
    public void LostEventsOnOneRootAskForAFullScan()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.RootWatch.Events.Overflow();
        rig.Window();
        Assert.Equal([_all], rig.Sent);
        Assert.Equal(_all, RescanPolicy.LostEvents(Spec(null)));
    }

    [Fact]
    public void OverflowsDuringAScanAskForOneRescan()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.RootWatch.Events.Overflow();
        rig.Window();
        rig.RootWatch.Events.Overflow();
        rig.Window();
        rig.Status(IndexState.Scanning);
        for (var i = 0; i < 5; i++)
        {
            rig.RootWatch.Events.Overflow();
            rig.Window();
        }
        Assert.Single(rig.Sent);
        rig.Status(IndexState.Ready);
        rig.Window();
        Assert.Equal([_all, _all], rig.Sent);
    }

    [Fact]
    public void OverflowStormCostsOneRescanPerChild()
    {
        var rig = new WatchRig();
        rig.Start();
        for (var i = 0; i < 20; i++)
        {
            rig.Child("a").Events.Overflow();
            rig.Loop.Advance(TimeSpan.FromMilliseconds(200));
        }
        rig.Loop.Advance(TimeSpan.FromSeconds(2));
        Assert.Equal(2, rig.Sent.Count(c => c == RescanDir(@"C:\r\a")));
        Assert.Contains(rig.Timing, t => t.Contains(" overflow=20 ", StringComparison.Ordinal));
    }

    [Fact]
    public void StoppedWatcherIsRecreatedWithBackoff()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Watchers.Refuse[@"C:\r\a"] = 5;
        rig.Child("a").Events.Failed(64);
        rig.Loop.Run();
        var times = new List<int>();
        for (var s = 1; s <= 20; s++)
        {
            var before = rig.Log.Count(l => l == @"refused C:\r\a");
            rig.Loop.Advance(TimeSpan.FromSeconds(1));
            if (rig.Log.Count(l => l == @"refused C:\r\a") > before)
            {
                times.Add(s);
            }
            if (s == 7)
            {
                rig.Watchers.Refuse.Remove(@"C:\r\a");
            }
        }
        Assert.Equal([1, 3, 7], times);
        Assert.True(rig.Watchers.Watching(@"C:\r\a"));
        rig.Window();
        Assert.Equal([RescanDir(@"C:\r\a")], rig.Sent);
        Assert.Contains(rig.Timing, t => t.Contains(" stopped=1 recreated=1 ", StringComparison.Ordinal));
        Assert.Equal([1, 2, 4, 8, 16, 32, 60, 60], Enumerable.Range(1, RescanPolicy.MaxTries).Select(i => (int)RescanPolicy.Delay(i).TotalSeconds));
    }

    [Fact]
    public void GoneFolderStopsTheRetries()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Watchers.Refuse[@"C:\r\a"] = 5;
        rig.Child("a").Events.Failed(5);
        rig.Loop.Run();
        rig.Folders.Reaches[@"C:\r\a"] = Reach.Gone;
        rig.Loop.Advance(TimeSpan.FromMinutes(5));
        Assert.Equal(0, rig.Log.Count(l => l == @"refused C:\r\a"));
        Assert.Equal([Removed(@"C:\r\a", dir: true)], rig.Sent);
        Assert.Equal(0, rig.Loop.Pending);
    }

    [Fact]
    public void DeniedFolderStopsAfterTheCap()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Watchers.Refuse[@"C:\r\a"] = 5;
        rig.Child("a").Events.Failed(5);
        rig.Loop.Advance(TimeSpan.FromMinutes(10));
        Assert.Equal(RescanPolicy.MaxTries, rig.Log.Count(l => l == @"refused C:\r\a"));
        Assert.Equal(0, rig.Loop.Pending);
        Assert.Equal(1, rig.Counts.Unwatched - 1);
    }

    [Fact]
    public void UnwatchableFolderIsReportedAndScannedOnly()
    {
        var rig = new WatchRig();
        rig.Watchers.Refuse[@"C:\r\b"] = 1;
        rig.Start();
        Assert.False(rig.Watchers.Watching(@"C:\r\b"));
        Assert.Equal(2, rig.Counts.Unwatched);
        Assert.True(rig.Counts.Watching);
        rig.Window();
        Assert.Empty(rig.Sent);
        Assert.Contains(rig.Timing, t => t.Contains(" failed=1 ", StringComparison.Ordinal));
    }

    [Fact]
    public void UnreachableRootSendsNothing()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Folders.Reaches[R] = Reach.Unreachable;
        rig.Folders.Reaches[@"C:\r\a"] = Reach.Unreachable;
        rig.RootWatch.Events.Failed(21);
        rig.Child("a").Events.Failed(21);
        rig.Loop.Advance(TimeSpan.FromMinutes(5));
        Assert.Empty(rig.Sent);
        Assert.False(rig.Watchers.Watching(@"C:\r\b"));
        Assert.Equal(1, rig.Counts.Unreachable);
        Assert.Contains(rig.Timing, t => t.EndsWith(" unreachable=1", StringComparison.Ordinal));
    }

    [Fact]
    public void GoneRootIsEmptied()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Folders.Reaches[R] = Reach.Gone;
        rig.RootWatch.Events.Failed(5);
        rig.Window();
        Assert.Equal([RescanDir(R)], rig.Sent);
        Assert.False(rig.Watchers.Watching(@"C:\r\a"));
    }

    [Fact]
    public void DeviceArrivalReArmsTheRoot()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Folders.Reaches[R] = Reach.Unreachable;
        rig.RootWatch.Events.Failed(21);
        rig.Loop.Run();
        rig.Path.OnVolumeArrival();
        rig.Loop.Run();
        Assert.False(rig.Watchers.Watching(R));
        rig.Folders.Reaches.Remove(R);
        rig.Log.Clear();
        rig.Path.OnVolumeArrival();
        rig.Window();
        Assert.True(rig.Watchers.Watching(R));
        Assert.True(rig.Watchers.Watching(@"C:\r\a"));
        Assert.Equal("send 1", rig.Log[^1]);
        Assert.Equal([_all], rig.Sent);
    }

    [Fact]
    public void QueryRemoveDisposesEveryWatchOnTheVolume()
    {
        var rig = new WatchRig();
        rig.Folders.Volumes[R] = VolumeKind.Removable;
        rig.Start();
        var events = rig.Devices.Registered[R];
        var asked = Task.Run(events.QueryRemove, TestContext.Current.CancellationToken);
        while (!asked.IsCompleted)
        {
            rig.Loop.Run();
        }
        Assert.DoesNotContain(rig.Watchers.All, w => !w.Disposed);
        Assert.True(rig.Devices.Registered.ContainsKey(R));
    }

    [Fact]
    public void QueryRemoveFailedRewatches()
    {
        var rig = new WatchRig();
        rig.Folders.Volumes[R] = VolumeKind.Removable;
        rig.Start();
        var events = rig.Devices.Registered[R];
        var asked = Task.Run(events.QueryRemove, TestContext.Current.CancellationToken);
        while (!asked.IsCompleted)
        {
            rig.Loop.Run();
        }
        events.QueryRemoveFailed();
        rig.Window();
        Assert.True(rig.Watchers.Watching(R));
        Assert.True(rig.Watchers.Watching(@"C:\r\a"));
        Assert.Contains(RescanDir(@"C:\r\a"), rig.Sent);
        Assert.Contains(RescanDir(@"C:\r\cloud"), rig.Sent);
        Assert.DoesNotContain(_all, rig.Sent);
        events.RemoveComplete();
        rig.Loop.Run();
        Assert.Equal(1, rig.Counts.Unreachable);
        Assert.Empty(rig.Devices.Registered);
    }

    // Wake

    [Fact]
    public void EveryResumeSendsOneRescanAll()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Child("a").Events.Failed(64);
        rig.Loop.Run();
        for (var i = 0; i < 3; i++)
        {
            rig.Path.OnResume();
            rig.Window();
            Assert.Equal(i + 1, rig.Sent.Count(c => c == _all));
            rig.Status(IndexState.Scanning);
            rig.Status(IndexState.Ready);
        }
        // The watch recreated by the resume itself gets no rescan of its own: the full scan covers it.
        Assert.DoesNotContain(RescanDir(@"C:\r\a"), rig.Sent);
        Assert.True(rig.Watchers.Watching(@"C:\r\a"));
    }

    [Fact]
    public void ResumeRecreatesStoppedWatchers()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Watchers.Refuse[@"C:\r\b"] = 5;
        rig.Child("a").Events.Failed(64);
        rig.Child("b").Events.Failed(64);
        rig.Loop.Run();
        rig.Path.OnResume();
        rig.Window();
        Assert.True(rig.Watchers.Watching(@"C:\r\a"));
        Assert.Equal([_all], rig.Sent);
        // One that comes back only on a later try, after that scan, keeps its own rescan.
        rig.Watchers.Refuse.Remove(@"C:\r\b");
        rig.Loop.Advance(TimeSpan.FromSeconds(2));
        rig.Window();
        Assert.True(rig.Watchers.Watching(@"C:\r\b"));
        Assert.Contains(RescanDir(@"C:\r\b"), rig.Sent);
    }

    [Fact]
    public void ResumeKeepsOneRetryChain()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Watchers.Refuse[@"C:\r\a"] = 5;
        rig.Child("a").Events.Failed(5);
        rig.Loop.Run();
        rig.Loop.Advance(TimeSpan.FromSeconds(2));
        int Tries() => rig.Log.Count(l => l == @"refused C:\r\a");
        var before = Tries();
        rig.Path.OnResume();
        rig.Loop.Run();
        // The resume's own try at once, then one chain: its next try after 1 s and the one after that at 3 s.
        Assert.Equal(before + 1, Tries());
        rig.Loop.Advance(TimeSpan.FromSeconds(1.5));
        Assert.Equal(before + 2, Tries());
        rig.Loop.Advance(TimeSpan.FromSeconds(1));
        Assert.Equal(before + 2, Tries());
        rig.Loop.Advance(TimeSpan.FromMinutes(10));
        Assert.Equal(before + 1 + RescanPolicy.MaxTries, Tries());
        Assert.Equal(0, rig.Loop.Pending);
    }

    [Fact]
    public void ResumeRewatchesARootThatCameBack()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Folders.Reaches[R] = Reach.Gone;
        rig.RootWatch.Events.Failed(5);
        rig.Window();
        Assert.False(rig.Watchers.Watching(R));
        rig.Folders.Reaches.Remove(R);
        rig.Path.OnResume();
        rig.Window();
        Assert.True(rig.Watchers.Watching(R));
        Assert.True(rig.Watchers.Watching(@"C:\r\a"));
        Assert.Equal(_all, rig.Sent.Last());
    }

    [Fact]
    public void ResumeWaitsForRemovableRootsBeforeItsScan()
    {
        var rig = new WatchRig();
        rig.Folders.Volumes[R] = VolumeKind.Removable;
        rig.Start();
        rig.Folders.Reaches[R] = Reach.Unreachable;
        rig.Path.OnResume();
        rig.Loop.Advance(TimeSpan.FromSeconds(10));
        Assert.Empty(rig.Sent);
        rig.Folders.Reaches.Remove(R);
        rig.Loop.Advance(TimeSpan.FromSeconds(1.5));
        rig.Window();
        Assert.Equal([_all], rig.Sent);
        // A root that never answers holds the scan back 30 s at most.
        var late = new WatchRig();
        late.Folders.Volumes[R] = VolumeKind.Removable;
        late.Start();
        late.Folders.Reaches[R] = Reach.Unreachable;
        late.Path.OnResume();
        late.Loop.Advance(TimeSpan.FromSeconds(29));
        Assert.Empty(late.Sent);
        late.Loop.Advance(TimeSpan.FromSeconds(2));
        late.Window();
        Assert.Equal([_all], late.Sent);
    }

    [Fact]
    public void UnlockAloneDoesNothing()
    {
        var rig = new WatchRig();
        rig.Start();
        rig.Log.Clear();
        rig.Path.OnSessionChanged(SessionChange.Unlock);
        rig.Path.OnSessionChanged(SessionChange.Lock);
        rig.Loop.Advance(TimeSpan.FromMinutes(1));
        Assert.Empty(rig.Log);
        Assert.Empty(rig.Sent);
    }

    [Fact]
    public void ConsoleConnectDoesWhatUnlockDoes()
    {
        foreach (var change in new[] { SessionChange.ConsoleConnect, SessionChange.RemoteConnect })
        {
            var rig = new WatchRig();
            rig.Start();
            rig.Log.Clear();
            rig.Path.OnSessionChanged(change);
            rig.Loop.Advance(TimeSpan.FromMinutes(1));
            Assert.Equal(WakePolicy.Acts(SessionChange.Unlock), WakePolicy.Acts(change));
            Assert.Empty(rig.Log);
        }
    }

    [Fact]
    public void AppWatcherIsRecreatedAfterAnError()
    {
        // The Start-menu watcher uses the same retry as the file watches.
        var loop = new ManualLoop();
        var tries = 0;
        var back = 0;
        var retry = new WatchRetry(loop.After, () => ++tries >= 3, () => back++);
        retry.Failed();
        loop.Advance(TimeSpan.FromSeconds(7));
        Assert.Equal(3, tries);
        Assert.Equal(1, back);
        Assert.False(retry.Waiting);
        var never = new WatchRetry(loop.After, () => false, () => back++);
        never.Failed();
        loop.Advance(TimeSpan.FromMinutes(10));
        Assert.True(never.GaveUp);
        Assert.Equal(RescanPolicy.MaxTries, never.Tries);
    }

    // Lifecycle

    [Fact]
    public void StopDropsEventsAlreadyInFlight()
    {
        var rig = new WatchRig();
        rig.Start();
        var child = rig.Child("a");
        child.Events.Created("before");
        var stopping = Task.Run(rig.Path.Stop, TestContext.Current.CancellationToken);
        while (!stopping.IsCompleted)
        {
            rig.Loop.Run();
        }
        child.Events.Created("after");
        rig.Window();
        Assert.All(rig.Watchers.All, w => Assert.True(w.Disposed));
        Assert.DoesNotContain(rig.Sent, c => c.Path.EndsWith("after", StringComparison.Ordinal));
    }

    [Fact]
    public void NoPathEverReachesALogLine()
    {
        const string Marker = "flfxSECRETx";
        var lines = new List<string>();
        Flash.Kit.Support.AppLog.Spy = line =>
        {
            lock (lines)
            {
                lines.Add(line);
            }
        };
        try
        {
            var root = $@"C:\{Marker}";
            var rig = new WatchRig();
            rig.Folders.Listings[root] = [FakeFolders.Dir(Marker + "a"), FakeFolders.Dir(Marker + "b")];
            rig.Watchers.Refuse[$@"{root}\{Marker}b"] = 5;
            rig.Start(root);
            var child = rig.Watchers.On($@"{root}\{Marker}a");
            child.Events.Created(Marker + "file");
            child.Events.Renamed(Marker + "x", null);
            child.Events.Deleted(@$"{Marker}~1.TXT");
            child.Events.Overflow();
            child.Events.Failed(5);
            rig.Watchers.On(root).Events.Created(Marker + "new");
            rig.Loop.Advance(TimeSpan.FromMinutes(10));
            rig.Path.OnResume();
            rig.Loop.Advance(TimeSpan.FromMinutes(1));
            var core = new SettingsCore();
            var status = new FilesStatus();
            var controller = new FileIndexController(core, new FakeWatch([]), null, status, () => root, rig.Timing.Add);
            controller.Start();
            _ = controller.OnError(new FlashException(FlashErrorKind.Io, "scanning folders", $@"{root} (os error 5)"));
            Assert.NotEmpty(rig.Timing);
            Assert.All(rig.Timing, t => Assert.DoesNotContain(Marker, t, StringComparison.OrdinalIgnoreCase));
            lock (lines)
            {
                Assert.Contains(lines, l => l.StartsWith("files ", StringComparison.Ordinal));
                Assert.All(lines, l => Assert.DoesNotContain(Marker, l, StringComparison.OrdinalIgnoreCase));
            }
        }
        finally
        {
            Flash.Kit.Support.AppLog.Spy = null;
        }
    }

    [Fact]
    public void WatchersStopBeforeTheCoreIsFreed()
    {
        var quit = new LifecycleTests.RecordingQuit();
        _ = Flash.Kit.App.Shutdown.Run(quit);
        Assert.Equal("StopFiles", quit.Calls[0]);
        Assert.True(quit.Calls.IndexOf("StopFiles") < quit.Calls.IndexOf("DisposeCore"));
        // Inside the files step: every watch is disposed before the funnel's last batch goes out.
        var rig = new WatchRig();
        rig.Start();
        rig.Child("a").Events.Created("last");
        var core = new SettingsCore();
        var controller = new FileIndexController(core, rig.Path, rig.Path.Funnel, new FilesStatus(), () => null, _ => { });
        var stopping = Task.Run(controller.Stop, TestContext.Current.CancellationToken);
        while (!stopping.IsCompleted)
        {
            rig.Loop.Run();
        }
        var disposed = rig.Log.FindLastIndex(l => l.StartsWith("dispose", StringComparison.Ordinal));
        var sent = rig.Log.IndexOf("send 1");
        Assert.True(disposed >= 0 && sent > disposed, string.Join(" | ", rig.Log));
        Assert.All(rig.Watchers.All, w => Assert.True(w.Disposed));
    }

    [Fact]
    public void QuitDrainsTheFunnelBounded()
    {
        // A loop that never gets to the drain: the quit waits the limit and reports what it cut.
        var stuck = new ManualLoop();
        var funnel = new ChangeFunnel(stuck, _ => 0, _ => { });
        stuck.Post(() => funnel.Add(Created(@"C:\r\x"), null));
        stuck.Run();
        var watch = System.Diagnostics.Stopwatch.StartNew();
        var cut = funnel.DrainAndStop(TimeSpan.FromMilliseconds(100));
        Assert.True(watch.ElapsedMilliseconds < 1000);
        Assert.Equal(1, cut);
        // A running loop sends what waits at once, without its window.
        using var loop = new WorkLoop("test", _ => { });
        var sent = new List<FileChange>();
        var live = new ChangeFunnel(loop, b =>
        {
            lock (sent)
            {
                sent.AddRange(b);
            }
            return 0;
        }, _ => { });
        loop.Post(() => live.Add(Created(@"C:\r\y"), null));
        Assert.Equal(0, live.DrainAndStop(FileIndexController.DrainLimit));
        lock (sent)
        {
            Assert.Equal([Created(@"C:\r\y")], sent);
        }
    }

    [Fact]
    public void ReadyLineCarriesTheFileFields()
    {
        var roots = new RootSet([@"C:\scratch\run\flfx-small"], 0, 0);
        Assert.Equal("files=on files_roots=1 files_scratch=1 files_source=watch", FilesReady.Fields(true, roots, @"C:\scratch\run", "watch"));
        Assert.Equal("files=off files_roots=1 files_scratch=0 files_source=none", FilesReady.Fields(false, new RootSet([@"C:\Users\me"], 0, 0), @"C:\scratch\run", "none"));
        Assert.Equal("files=off files_roots=unknown files_scratch=0 files_source=none", FilesReady.Fields(false, null, @"C:\scratch\run", "none"));
    }
}
