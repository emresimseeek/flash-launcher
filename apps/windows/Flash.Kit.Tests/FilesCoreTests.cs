using System.Collections.Concurrent;
using Flash.Core;
using Flash.Kit.Files;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>The real core's home is read from USERPROFILE when it starts, so these tests point it at a
/// scratch folder and run alone: no other test may create a core meanwhile, and no core ever walks the
/// real home folder.</summary>
[CollectionDefinition(nameof(ScratchHome), DisableParallelization = true)]
public sealed class ScratchHome;

[Collection(nameof(ScratchHome))]
public sealed class FilesCoreTests
{
    private sealed class Events : IDisposable
    {
        public BlockingCollection<FlashEvent> Queue { get; } = [];

        public ConcurrentQueue<IndexStatus> Progress { get; } = new();

        public void Add(FlashEvent e)
        {
            if (e is IndexProgressEvent p)
            {
                Progress.Enqueue(p.Status);
            }
            Queue.Add(e);
        }

        public List<string> Titles(Core.Core core, string query)
        {
            var no = core.Search(query, SearchScope.Files);
            var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(5);
            while (DateTime.UtcNow < deadline && Queue.TryTake(out var e, TimeSpan.FromSeconds(5)))
            {
                if (e is ResultsEvent r)
                {
                    using var block = r.Block;
                    if (block.QueryNo == no)
                    {
                        return [.. Enumerable.Range(0, block.Count).Select(i => block.Record(i).Title)];
                    }
                }
            }
            throw new TimeoutException("no block within 5 s");
        }

        public void Dispose()
        {
            while (Queue.TryTake(out var e))
            {
                (e as ResultsEvent)?.Block.Dispose();
            }
            Queue.Dispose();
        }
    }

    private static void Touch(string path)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllBytes(path, []);
    }

    private static long CountBelow(string root) =>
        Directory.EnumerateFileSystemEntries(root, "*", new EnumerationOptions { RecurseSubdirectories = true, AttributesToSkip = 0 }).LongCount();

    private static string Quote(string s) => Settings.Toml.Quote(s);

    // The core's home is the scratch home for the whole test; the value before is restored after.
    private static T WithScratchHome<T>(string home, Func<T> run)
    {
        var before = Environment.GetEnvironmentVariable("USERPROFILE");
        Directory.CreateDirectory(home);
        Environment.SetEnvironmentVariable("USERPROFILE", home);
        try
        {
            var resolved = EffectiveRoots.Home(Environment.GetEnvironmentVariable, () => null);
            Assert.Equal(home, resolved);
            return run();
        }
        finally
        {
            Environment.SetEnvironmentVariable("USERPROFILE", before);
        }
    }

    private static Core.Core Started(string data, IReadOnlyList<string> roots, Events events, bool literal = false)
    {
        Directory.CreateDirectory(data);
        // Written before the core starts, so it never holds its default roots. A hand edit may use
        // literal strings, which take backslashes as they are.
        var items = roots.Select(r => literal ? $"'{r}'" : Quote(r));
        File.WriteAllText(Path.Combine(data, "config.toml"), $"[files]\nroots = [{string.Join(", ", items)}]\n");
        return new Core.Core(new Core.CoreConfig { DataDir = data, OnEvent = events.Add });
    }

    private static IndexStatus ScanAndWait(Core.Core core)
    {
        core.ScanFiles();
        core.Flush(TimeSpan.FromSeconds(60));
        return core.GetIndexStatus();
    }

    public static TheoryData<string, string[]> RootTables => new()
    {
        { "home", ["~"] },
        { "home-children", ["~/one", @"~\two\"] },
        { "slashes", ["{s}/a/b"] },
        { "duplicate-in-other-case", [@"{s}\Case", @"{s}\CASE", "{s}/case/"] },
        { "nested", [@"{s}\outer\inner", @"{s}\outer"] },
        { "dotted-i", [@"{s}\İx", "{s}\\i̇x"] },
        { "sigma", [@"{s}\xΣ", @"{s}\xσ"] },
        { "final-sigma", [@"{s}\yΣ", @"{s}\yς"] },
        { "literal-strings", [@"{s}\a\b", @"~\one"] },
    };

    // Until the core reports its own effective roots, the app's copy of the algorithm is checked against
    // the real core: the scan's count must equal what the app's roots hold on disk, and a change spelled
    // under each of the app's roots must land.
    [Theory]
    [MemberData(nameof(RootTables))]
    public void EffectiveRootsResolveLikeTheCore(string name, string[] table)
    {
        using var scratch = new Scratch("roots-" + name);
        var home = Path.Combine(scratch.Path, "home");
        var s = Path.Combine(scratch.Path, "s");
        foreach (var dir in new[] { @"home\one", @"home\two", @"s\a\b", @"s\Case", @"s\outer\inner", @"s\İx", "s\\i̇x", @"s\xΣ", @"s\yΣ" })
        {
            Touch(Path.Combine(scratch.Path, dir, "flfxseed.txt"));
        }
        Touch(Path.Combine(home, "flfxhomefile.txt"));
        var roots = table.Select(r => r.Replace("{s}", s, StringComparison.Ordinal)).ToList();
        WithScratchHome(home, () =>
        {
            using var events = new Events();
            using var core = Started(Path.Combine(scratch.Path, "data"), roots, events, literal: name.StartsWith("literal", StringComparison.Ordinal));
            // The app reads the roots back through the core, in whatever form the core writes them.
            var read = Settings.Toml.StringArray(new CoreClient(core).GetSetting("files.roots"));
            Assert.Equal(roots, read);
            var mine = EffectiveRoots.Resolve(read!, EffectiveRoots.Home(Environment.GetEnvironmentVariable, () => null)).Roots;
            var status = ScanAndWait(core);
            Assert.Equal(mine.Sum(CountBelow), (long)status.Entries);
            var entries = status.Entries;
            for (var i = 0; i < mine.Count; i++)
            {
                var path = FilePaths.Join(mine[i], $"flfxadded{i}.txt");
                Touch(path);
                _ = core.FilesChanged([new FileChange(FileChangeKind.Created, false, path, "")], 0);
                core.Flush(TimeSpan.FromSeconds(60));
                Assert.Equal(++entries, core.GetIndexStatus().Entries);
            }
            return 0;
        });
    }

    [Fact]
    public void DoubledSeparatorIsRefusedAndTheJoinIsNot()
    {
        using var scratch = new Scratch("join");
        var root = Path.Combine(scratch.Path, "root");
        Touch(Path.Combine(root, "flfxseed.txt"));
        WithScratchHome(Path.Combine(scratch.Path, "home"), () =>
        {
            using var events = new Events();
            using var core = Started(Path.Combine(scratch.Path, "data"), [root], events);
            _ = ScanAndWait(core);
            Touch(Path.Combine(root, "flfxjoined.txt"));
            var error = Assert.Throws<FlashException>(() => core.FilesChanged([new FileChange(FileChangeKind.Created, false, root + @"\\flfxjoined.txt", "")], 0));
            Assert.Equal(FlashErrorKind.InvalidArgument, error.Kind);
            _ = core.FilesChanged([new FileChange(FileChangeKind.Created, false, FilePaths.Join(root + @"\", "flfxjoined.txt"), "")], 0);
            core.Flush(TimeSpan.FromSeconds(60));
            Assert.Equal(2ul, core.GetIndexStatus().Entries);
            return 0;
        });
    }

    // The rules the app reads from the core's settings enter exactly the folders the core's walk enters.
    [Fact]
    public void SkipRulesEnterWhatTheCoreWalkEnters()
    {
        using var scratch = new Scratch("skip");
        var root = Path.Combine(scratch.Path, "root");
        string[] children = ["Node_Modules", "AppData", "TARGET", ".hidden", "x.app", "y.Pages", "z.application", "Bın", "plain", "LIBRARY"];
        for (var i = 0; i < children.Length; i++)
        {
            Touch(Path.Combine(root, children[i], $"flfxinside{i:D2}q.txt"));
        }
        WithScratchHome(Path.Combine(scratch.Path, "home"), () =>
        {
            using var events = new Events();
            using var core = Started(Path.Combine(scratch.Path, "data"), [root], events);
            _ = ScanAndWait(core);
            var client = new CoreClient(core);
            var rules = SkipRules.FromSettings(client.GetSetting("files.skip"), client.GetSetting("files.skip_hidden"));
            for (var i = 0; i < children.Length; i++)
            {
                var name = $"flfxinside{i:D2}q.txt";
                var found = events.Titles(core, name).Contains(name);
                Assert.True(found == rules.Enters(children[i]), $"child {i}: core found={found}, rules enter={rules.Enters(children[i])}");
            }
            return 0;
        });
    }

    // The wrapper copies the borrowed status: a status taken from an event keeps its values after the
    // core has moved on.
    [Fact]
    public void ProgressPayloadIsCopied()
    {
        using var scratch = new Scratch("progress");
        var root = Path.Combine(scratch.Path, "root");
        for (var i = 0; i < 20; i++)
        {
            Touch(Path.Combine(root, $"d{i % 4}", $"flfxp{i}.txt"));
        }
        WithScratchHome(Path.Combine(scratch.Path, "home"), () =>
        {
            using var events = new Events();
            using var core = Started(Path.Combine(scratch.Path, "data"), [root], events);
            var status = ScanAndWait(core);
            var ready = events.Progress.Last(p => p.State == IndexState.Ready);
            Assert.Equal(status.Entries, ready.Entries);
            Assert.Equal(24ul, ready.Entries);
            var added = Path.Combine(root, "flfxlater.txt");
            Touch(added);
            _ = core.FilesChanged([new FileChange(FileChangeKind.Created, false, added, "")], 0);
            core.Flush(TimeSpan.FromSeconds(60));
            Assert.Equal(25ul, core.GetIndexStatus().Entries);
            Assert.Equal(24ul, ready.Entries);
            Assert.All(events.Progress, p => Assert.True(p.State is IndexState.Loading or IndexState.Empty or IndexState.Scanning or IndexState.Ready));
            return 0;
        });
    }

    // Generated events of every shape, mapped by the real mapper, never make a batch the core refuses.
    [Fact]
    public void EveryRecordTheMapperMakesIsValid()
    {
        using var scratch = new Scratch("mapper");
        var root = Path.Combine(scratch.Path, "root");
        Touch(Path.Combine(root, "a", "flfxseed.txt"));
        WithScratchHome(Path.Combine(scratch.Path, "home"), () =>
        {
            using var events = new Events();
            using var core = Started(Path.Combine(scratch.Path, "data"), [root], events);
            _ = ScanAndWait(core);
            var mapper = new ChangeMapper(new SkipRules(["node_modules", "bin"], true), [Path.Combine(scratch.Path, "data")], new NoLongNames());
            var random = new Random(16);
            string[] parts = ["a", "b", "node_modules", ".hidden", "bin", "x.app", "PROGRA~1", "DOC~2.TXT", "flfx é ı İ ß", "日本", "space name", new string('z', 255), "trail.", "data", "~", "-"];
            WatchSpec[] specs =
            [
                new(root, null, root, false),
                new(root, "a", Path.Combine(root, "a"), true),
                new(root + @"\", "b", Path.Combine(root, "b"), true),
                new(@"C:\", "flfxnowhere", @"C:\flfxnowhere", true),
                new(Path.Combine(scratch.Path, "data"), null, Path.Combine(scratch.Path, "data"), true),
            ];
            var batch = new List<Mapped>();
            for (var i = 0; i < 3000; i++)
            {
                var spec = specs[random.Next(specs.Length)];
                var depth = spec.Recursive ? random.Next(1, 30) : 1;
                var name = string.Join(Sep, Enumerable.Range(0, depth).Select(_ => parts[random.Next(parts.Length)]));
                switch (random.Next(5))
                {
                    case 0: mapper.Created(spec, name, batch); break;
                    case 1: mapper.Deleted(spec, name, batch); break;
                    case 2: mapper.Renamed(spec, name, parts[random.Next(parts.Length)], batch); break;
                    case 3: mapper.Renamed(spec, random.Next(2) == 0 ? name : null, random.Next(2) == 0 ? null : name, batch); break;
                    default: mapper.Created(spec, name + @"\" + string.Join(Sep, Enumerable.Repeat(new string('q', 250), 20)), batch); break;
                }
            }
            Assert.NotEmpty(batch);
            var window = new ChangeWindow();
            foreach (var m in batch.Where(m => m.Change.Kind != FileChangeKind.RescanAll))
            {
                window.Add(m.Change, null, m.ShortRescan);
            }
            var (batches, _) = window.Take();
            foreach (var b in batches)
            {
                _ = core.FilesChanged(b, 0);
            }
            core.Flush(TimeSpan.FromSeconds(60));
            Assert.All(batch, m => Assert.True(m.Change.Kind == FileChangeKind.RescanAll || Path.IsPathFullyQualified(m.Change.Path)));
            return 0;
        });
    }

    // A full rescan sent as a record costs one walk: the controller never asks for a second one when
    // its progress comes in.
    [Fact]
    public void OneRescanAllRecordIsOneScan()
    {
        using var scratch = new Scratch("rescanall");
        var root = Path.Combine(scratch.Path, "root");
        for (var i = 0; i < 30; i++)
        {
            Touch(Path.Combine(root, $"d{i % 3}", $"flfxr{i}.txt"));
        }
        WithScratchHome(Path.Combine(scratch.Path, "home"), () =>
        {
            using var events = new Events();
            using var core = Started(Path.Combine(scratch.Path, "data"), [root], events);
            _ = ScanAndWait(core);
            var timing = new List<string>();
            var watch = new FakeWatch([]);
            var controller = new FileIndexController(new CoreClient(core), watch, null, new FilesStatus(), () => null, timing.Add);
            while (events.Progress.TryDequeue(out _))
            {
            }
            _ = controller.Deliver([new FileChange(FileChangeKind.RescanAll, false, "", "")]);
            core.Flush(TimeSpan.FromSeconds(60));
            // Progress comes on the core's own thread, after the flush; the closing one ends the cycle.
            var seen = new List<IndexStatus>();
            var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(10);
            while (DateTime.UtcNow < deadline && !(seen.Any(p => p.State == IndexState.Scanning) && seen[^1].State == IndexState.Ready))
            {
                if (events.Progress.TryDequeue(out var p))
                {
                    seen.Add(p);
                    controller.OnProgress(p);
                }
                else
                {
                    Thread.Sleep(10);
                }
            }
            core.Flush(TimeSpan.FromSeconds(60));
            Thread.Sleep(200);
            Assert.Contains(seen, p => p.State == IndexState.Scanning);
            Assert.Equal(IndexState.Ready, seen[^1].State);
            Assert.False(seen[^1].IsStale);
            Assert.DoesNotContain(timing, t => t.StartsWith("files scan ", StringComparison.Ordinal));
            Assert.True(events.Progress.IsEmpty);
            return 0;
        });
    }

    private const char Sep = (char)92;

    private sealed class NoLongNames : ILongNames
    {
        public string? Expand(string path) => null;
    }
}
