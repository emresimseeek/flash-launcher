using System.Collections.Concurrent;
using System.Diagnostics;
using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Files;
using Flash.Kit.Settings;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless end-to-end File Search tests over the real production stack:
/// <see cref="Core.Core"/>, <see cref="FileIndexController"/>, <see cref="FolderWatchPath"/>,
/// <see cref="FolderWatchers"/>, <see cref="VolumeInfo"/>, and <see cref="LongNames"/> on real disk.
/// </summary>
[Collection(nameof(ScratchHome))]
public sealed class HeadlessFileSearchTests
{
    private sealed class Harness : IDisposable
    {
        private readonly BlockingCollection<FlashEvent> _events = [];
        private readonly string? _prevHome;
        private readonly WorkLoop _loop;
        private readonly FolderWatchPath _watchPath;
        private readonly FileIndexController _controller;
        private readonly Core.Core _core;
        private readonly CoreClient _client;

        public Harness(string dataDir, string homeDir, IReadOnlyList<string> roots, int? startBuffer = null, bool writeConfig = true)
        {
            _prevHome = Environment.GetEnvironmentVariable("USERPROFILE");
            Directory.CreateDirectory(homeDir);
            Directory.CreateDirectory(dataDir);
            Environment.SetEnvironmentVariable("USERPROFILE", homeDir);
            if (writeConfig)
            {
                var items = roots.Select(Toml.Quote);
                File.WriteAllText(Path.Combine(dataDir, "config.toml"), $"[files]\nroots = [{string.Join(", ", items)}]\n");
            }

            _core = new Core.Core(new Core.CoreConfig
            {
                DataDir = dataDir,
                OnEvent = ev =>
                {
                    if (ev is IndexProgressEvent p)
                    {
                        _controller?.OnProgress(p.Status);
                    }
                    else if (ev is SettingsChangedEvent s)
                    {
                        _controller?.OnSettingsChanged(s.Section);
                    }
                    _events.Add(ev);
                },
            });
            _client = new CoreClient(_core);
            _loop = new WorkLoop("headless-files-test", _ => { });
            var status = new FilesStatus();
            FileIndexController? ctrl = null;
            _watchPath = new FolderWatchPath(
                _loop,
                new FolderWatchers(),
                new VolumeInfo(),
                new LongNames(),
                [dataDir],
                batch => ctrl?.Deliver(batch) ?? 0,
                _ => { },
                counts => status.OnWatch(counts.Watching, counts.Unwatched, counts.Unreachable),
                work => work());
            if (startBuffer is { } buf)
            {
                _watchPath.StartBuffer = buf;
            }
            ctrl = new FileIndexController(_client, _watchPath, _watchPath.Funnel, status, () => homeDir, _ => { });
            _controller = ctrl;
            _controller.Start();
            _core.Flush(TimeSpan.FromSeconds(30));
            WaitWatching();
        }

        public Core.Core Core => _core;

        public CoreClient Client => _client;

        public FileIndexController Controller => _controller;

        public FolderWatchPath WatchPath => _watchPath;

        public void WaitWatching()
        {
            var sw = Stopwatch.StartNew();
            while (sw.Elapsed < TimeSpan.FromSeconds(10) && _watchPath.Running == 0)
            {
                Thread.Sleep(25);
            }
        }

        public List<string> SearchTitles(string query)
        {
            var q = _core.Search(query, SearchScope.Files);
            var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(5);
            while (DateTime.UtcNow < deadline && _events.TryTake(out var ev, TimeSpan.FromMilliseconds(200)))
            {
                if (ev is ResultsEvent r)
                {
                    using var block = r.Block;
                    if (block.QueryNo == q)
                    {
                        return [.. Enumerable.Range(0, block.Count).Select(i => block.Record(i).Title)];
                    }
                }
            }
            return [];
        }

        public bool WaitUntilSearch(string query, string expectedTitle, bool present, TimeSpan timeout)
        {
            var sw = Stopwatch.StartNew();
            while (sw.Elapsed < timeout)
            {
                var titles = SearchTitles(query);
                var found = titles.Any(t => string.Equals(t, expectedTitle, StringComparison.OrdinalIgnoreCase));
                if (found == present)
                {
                    return true;
                }
                Thread.Sleep(40);
            }
            return false;
        }

        public void Dispose()
        {
            _watchPath.Stop();
            _ = _loop.Stop(TimeSpan.FromSeconds(3));
            _loop.Dispose();
            _core.Dispose();
            while (_events.TryTake(out var ev))
            {
                (ev as ResultsEvent)?.Block.Dispose();
            }
            _events.Dispose();
            Environment.SetEnvironmentVariable("USERPROFILE", _prevHome);
        }
    }

    private static void Touch(string path)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllBytes(path, []);
    }

    private static void MakeJunction(string link, string target)
    {
        using var proc = Process.Start(new ProcessStartInfo("cmd.exe", $"/c mklink /J \"{link}\" \"{target}\"")
        {
            CreateNoWindow = true,
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        })!;
        proc.WaitForExit(10_000);
        Assert.True(Directory.Exists(link));
    }

    private static void DropJunctions(string root)
    {
        if (!Directory.Exists(root))
        {
            return;
        }
        foreach (var dir in Directory.EnumerateDirectories(root).Where(d => new DirectoryInfo(d).LinkTarget is not null))
        {
            Directory.Delete(dir);
        }
    }

    [Fact]
    public void FirstScanCreateRenameRemoveAndFolderMovedInAreIndexed()
    {
        using var scratch = new Scratch("hfs-crud");
        var home = Path.Combine(scratch.Path, "home");
        var root = Path.Combine(scratch.Path, "root");
        var outside = Path.Combine(scratch.Path, "outside");
        Touch(Path.Combine(root, "child", "flhseed01.txt"));

        using var h = new Harness(Path.Combine(scratch.Path, "data"), home, [root]);
        Assert.True(h.WaitUntilSearch("flhseed01.txt", "flhseed01.txt", present: true, TimeSpan.FromSeconds(5)));

        // Create
        var created = Path.Combine(root, "child", "flhcreated01.txt");
        File.WriteAllBytes(created, []);
        Assert.True(h.WaitUntilSearch("flhcreated01.txt", "flhcreated01.txt", present: true, TimeSpan.FromSeconds(5)));

        // Rename
        var renamed = Path.Combine(root, "child", "flhrenamed01.txt");
        File.Move(created, renamed);
        Assert.True(h.WaitUntilSearch("flhrenamed01.txt", "flhrenamed01.txt", present: true, TimeSpan.FromSeconds(5)));
        Assert.True(h.WaitUntilSearch("flhcreated01.txt", "flhcreated01.txt", present: false, TimeSpan.FromSeconds(5)));

        // Remove
        File.Delete(renamed);
        Assert.True(h.WaitUntilSearch("flhrenamed01.txt", "flhrenamed01.txt", present: false, TimeSpan.FromSeconds(5)));

        // Folder moved in whole (50 files across 5 subfolders)
        for (var d = 0; d < 5; d++)
        {
            var sub = Path.Combine(outside, $"flhmoved_sub{d}");
            Directory.CreateDirectory(sub);
            for (var f = 0; f < 10; f++)
            {
                File.WriteAllBytes(Path.Combine(sub, $"flhmoved_sub{d}_item{f:D2}.txt"), []);
            }
        }
        Directory.Move(outside, Path.Combine(root, "child", "flhmoved_whole"));
        Assert.True(h.WaitUntilSearch("flhmoved_sub4_item09.txt", "flhmoved_sub4_item09.txt", present: true, TimeSpan.FromSeconds(5)));
    }

    [Fact]
    public void NewTopLevelFolderAndDeletedRecreatedChildAreWatched()
    {
        using var scratch = new Scratch("hfs-top");
        var home = Path.Combine(scratch.Path, "home");
        var root = Path.Combine(scratch.Path, "root");
        var child = Path.Combine(root, "recreate_me");
        Touch(Path.Combine(child, "flhinit02.txt"));

        using var h = new Harness(Path.Combine(scratch.Path, "data"), home, [root]);
        Assert.True(h.WaitUntilSearch("flhinit02.txt", "flhinit02.txt", present: true, TimeSpan.FromSeconds(5)));

        // New top-level folder
        var top = Path.Combine(root, "flhtop02");
        Directory.CreateDirectory(top);
        Thread.Sleep(400);
        File.WriteAllBytes(Path.Combine(top, "flhtopfile02.txt"), []);
        Assert.True(h.WaitUntilSearch("flhtopfile02.txt", "flhtopfile02.txt", present: true, TimeSpan.FromSeconds(5)));

        // Delete and recreate child folder
        Directory.Delete(child, recursive: true);
        Assert.True(h.WaitUntilSearch("flhinit02.txt", "flhinit02.txt", present: false, TimeSpan.FromSeconds(5)));
        Directory.CreateDirectory(child);
        Thread.Sleep(400);
        File.WriteAllBytes(Path.Combine(child, "flhreborn02.txt"), []);
        Assert.True(h.WaitUntilSearch("flhreborn02.txt", "flhreborn02.txt", present: true, TimeSpan.FromSeconds(5)));
    }

    [Fact]
    public void JunctionAndSkippedFoldersStayOutAndSkipListApplies()
    {
        using var scratch = new Scratch("hfs-skip");
        var home = Path.Combine(scratch.Path, "home");
        var root = Path.Combine(scratch.Path, "root");
        var outside = Path.Combine(scratch.Path, "outside_target");
        Touch(Path.Combine(outside, "flhjunctionsecret.txt"));
        Touch(Path.Combine(root, "node_modules", "flhnmsecret.txt"));
        Touch(Path.Combine(root, "normal", "flhnormal03.txt"));
        Touch(Path.Combine(root, "dropme", "flhdropme03.txt"));
        MakeJunction(Path.Combine(root, "jlink"), outside);

        try
        {
            using var h = new Harness(Path.Combine(scratch.Path, "data"), home, [root]);
            Assert.True(h.WaitUntilSearch("flhnormal03.txt", "flhnormal03.txt", present: true, TimeSpan.FromSeconds(5)));
            Assert.True(h.WaitUntilSearch("flhdropme03.txt", "flhdropme03.txt", present: true, TimeSpan.FromSeconds(5)));
            Assert.Empty(h.SearchTitles("flhjunctionsecret.txt"));
            Assert.Empty(h.SearchTitles("flhnmsecret.txt"));

            // Apply custom skip rule via settings
            h.Client.SetSetting("files.skip", "[\"dropme\"]");
            h.Controller.OnSettingsChanged("files");
            h.Core.Flush(TimeSpan.FromSeconds(15));
            Assert.True(h.WaitUntilSearch("flhdropme03.txt", "flhdropme03.txt", present: false, TimeSpan.FromSeconds(5)));
            Assert.True(h.WaitUntilSearch("flhnormal03.txt", "flhnormal03.txt", present: true, TimeSpan.FromSeconds(5)));
        }
        finally
        {
            DropJunctions(root);
        }
    }

    [Fact]
    public void LongPathsFollowCreateRenameAndRemove()
    {
        using var scratch = new Scratch("hfs-long");
        var home = Path.Combine(scratch.Path, "home");
        var root = Path.Combine(scratch.Path, "root");
        var deep = Path.Combine(root, "deep");
        while (deep.Length < FilePaths.VerbatimFrom + 40)
        {
            deep = Path.Combine(deep, new string('d', 28));
        }
        Directory.CreateDirectory(deep);
        Touch(Path.Combine(root, "deep", "flhlongseed.txt"));

        using var h = new Harness(Path.Combine(scratch.Path, "data"), home, [root]);
        Assert.True(h.WaitUntilSearch("flhlongseed.txt", "flhlongseed.txt", present: true, TimeSpan.FromSeconds(5)));

        var a = Path.Combine(deep, "flhlong04a.txt");
        var b = Path.Combine(deep, "flhlong04b.txt");
        File.WriteAllBytes(a, []);
        Assert.True(h.WaitUntilSearch("flhlong04a.txt", "flhlong04a.txt", present: true, TimeSpan.FromSeconds(5)));

        File.Move(a, b);
        Assert.True(h.WaitUntilSearch("flhlong04b.txt", "flhlong04b.txt", present: true, TimeSpan.FromSeconds(5)));
        Assert.True(h.WaitUntilSearch("flhlong04a.txt", "flhlong04a.txt", present: false, TimeSpan.FromSeconds(5)));

        File.Delete(b);
        Assert.True(h.WaitUntilSearch("flhlong04b.txt", "flhlong04b.txt", present: false, TimeSpan.FromSeconds(5)));
    }

    [Fact]
    public void RestartFindsChangesMadeWhileClosedAndRootsChangeRescans()
    {
        using var scratch = new Scratch("hfs-restart");
        var home = Path.Combine(scratch.Path, "home");
        var data = Path.Combine(scratch.Path, "data");
        var root1 = Path.Combine(scratch.Path, "root1");
        var root2 = Path.Combine(scratch.Path, "root2");
        var removedWhileClosed = Path.Combine(root1, "child", "flhgonewhileclosed.txt");
        Touch(removedWhileClosed);
        Touch(Path.Combine(root2, "flhroot2file.txt"));

        using (var first = new Harness(data, home, [root1]))
        {
            Assert.True(first.WaitUntilSearch("flhgonewhileclosed.txt", "flhgonewhileclosed.txt", present: true, TimeSpan.FromSeconds(5)));
        }

        // Modify disk while closed
        File.Delete(removedWhileClosed);
        Touch(Path.Combine(root1, "child", "flhaddedwhileclosed.txt"));

        using var second = new Harness(data, home, [root1], writeConfig: false);
        Assert.True(second.WaitUntilSearch("flhaddedwhileclosed.txt", "flhaddedwhileclosed.txt", present: true, TimeSpan.FromSeconds(5)));
        Assert.True(second.WaitUntilSearch("flhgonewhileclosed.txt", "flhgonewhileclosed.txt", present: false, TimeSpan.FromSeconds(5)));

        // Change roots via settings
        second.Client.SetSetting("files.roots", $"[{Toml.Quote(root1)}, {Toml.Quote(root2)}]");
        second.Controller.OnSettingsChanged("files");
        second.Core.Flush(TimeSpan.FromSeconds(15));
        Assert.True(second.WaitUntilSearch("flhroot2file.txt", "flhroot2file.txt", present: true, TimeSpan.FromSeconds(5)));
    }

    [Fact]
    public void OverflowRescansTheChildAndIndexesBurstFiles()
    {
        using var scratch = new Scratch("hfs-overflow");
        var home = Path.Combine(scratch.Path, "home");
        var root = Path.Combine(scratch.Path, "root");
        var child = Path.Combine(root, "burst");
        Touch(Path.Combine(child, "flhburstseed.txt"));

        using var h = new Harness(Path.Combine(scratch.Path, "data"), home, [root], startBuffer: 4096);
        Assert.True(h.WaitUntilSearch("flhburstseed.txt", "flhburstseed.txt", present: true, TimeSpan.FromSeconds(5)));

        for (var i = 0; i < 250; i++)
        {
            File.WriteAllBytes(Path.Combine(child, $"flhburst_{i:D3}.txt"), []);
        }
        Assert.True(h.WaitUntilSearch("flhburst_249.txt", "flhburst_249.txt", present: true, TimeSpan.FromSeconds(10)));
    }
}
