using System.Text;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

/// <summary>A core whose <c>[files] roots</c> is a small tree of its own; no test scans a real folder.</summary>
internal sealed class FilesFixture : IDisposable
{
    public FilesFixture(string name, IEnumerable<string>? extra = null)
    {
        Dir = SettingsTests.TempDir(name);
        Tree = System.IO.Path.Combine(Dir, "tree");
        foreach (var p in new[] { "Documents/budget-2026.xlsx", "Documents/bridget-letter.md", "notes.txt" }.Concat(extra ?? []))
        {
            Touch(Path(p));
        }
        Events = new CoreEvents();
        Core = new Core.Core(new Core.CoreConfig { DataDir = System.IO.Path.Combine(Dir, "data"), OnEvent = Events.Add });
        Core.SetSetting("files.roots", $"[\"{Tree.Replace("\\", "\\\\", StringComparison.Ordinal)}\"]");
    }

    public string Dir { get; }

    public string Tree { get; }

    public Core.Core Core { get; }

    public CoreEvents Events { get; }

    public string Path(string rel) => System.IO.Path.GetFullPath(System.IO.Path.Combine(Tree, rel));

    public static void Touch(string path)
    {
        Directory.CreateDirectory(System.IO.Path.GetDirectoryName(path)!);
        File.WriteAllBytes(path, []);
    }

    public void Scan()
    {
        Core.ScanFiles();
        Core.Flush(TimeSpan.FromSeconds(60));
    }

    public void Changes(FileChange[] changes, ulong cursor = 0)
    {
        Core.FilesChanged(changes, cursor);
        Core.Flush(TimeSpan.FromSeconds(60));
    }

    public ResultBlock Files(string query) => Events.Block(Core.Search(query, SearchScope.Files));

    public List<string> Titles(string query)
    {
        using var block = Files(query);
        return Enumerable.Range(0, block.Count).Select(i => block.Record(i).Title).ToList();
    }

    public IndexStatus? Progress(Func<IndexStatus, bool> match, double seconds = 5) =>
        Events.Next<IndexProgressEvent>(TimeSpan.FromSeconds(seconds), e => match(e.Status))?.Status;

    /// <summary>Sends one raw batch packed by hand; returns (status, skipped).</summary>
    public unsafe (FlashStatus Status, uint Skipped) Raw(
        FlashFileChange[] records, byte[] text, uint structSize = 48, bool nullBatch = false, bool nullSkipped = false)
    {
        uint skipped = 99;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* t = text)
        fixed (FlashFileChange* r = records)
        {
            var batch = new FlashFileBatch
            {
                struct_size = structSize,
                record_size = 20,
                records = r,
                count = (nuint)records.Length,
                text = t,
                text_len = (nuint)text.Length,
                cursor = 0,
            };
            using var lease = Core.Acquire();
            status = nullBatch
                ? NativeMethods.flash_files_changed(lease.Raw, null, &skipped, &error)
                : nullSkipped
                    ? NativeMethods.flash_files_changed(lease.Raw, &batch, null, &error)
                    : NativeMethods.flash_files_changed(lease.Raw, &batch, &skipped, &error);
        }
        if (error != null)
        {
            NativeMethods.flash_error_free(error);
        }
        return (status, skipped);
    }

    public void Dispose()
    {
        Core.Dispose();
        Events.Dispose();
    }
}

public sealed class FilesTests
{
    private const ushort FileKind = 1;
    private const ushort FilesPlugin = 2;
    private const byte Created = 1;
    private const byte Renamed = 3;

    private static FlashFileChange Record(byte kind, (uint Off, uint Len) path, (uint Off, uint Len) old = default, byte isDir = 0, ushort reserved = 0) =>
        new()
        {
            kind = kind,
            is_dir = isDir,
            reserved = reserved,
            path = new FlashTextRef { offset = path.Off, len = path.Len },
            old_path = new FlashTextRef { offset = old.Off, len = old.Len },
        };

    [Fact]
    public void AScanFindsBdgtInTheFilesScope()
    {
        using var f = new FilesFixture("files-scan");
        f.Scan();
        var status = f.Core.GetIndexStatus();
        Assert.Equal(IndexState.Ready, status.State);
        Assert.Equal(4UL, status.Entries);
        Assert.Equal(0UL, status.Skipped);
        using var block = f.Files("bdgt");
        var top = block.Record(0);
        Assert.Equal("budget-2026.xlsx", top.Title);
        Assert.Equal(FileKind, top.Kind);
        Assert.Equal(f.Path("Documents"), top.Subtitle);
        var action = f.Core.Activate(block.QueryNo, block.BlockNo, 0);
        Assert.Equal(new Flash.Core.FlashAction(Flash.Core.FlashActionKind.OpenFile, f.Path("Documents/budget-2026.xlsx")), action);
    }

    [Fact]
    public void RootGetsFilesFromThreeCharsCappedAtFive()
    {
        using var f = new FilesFixture("files-root", Enumerable.Range(0, 8).Select(i => $"many/budget-{i}.xlsx"));
        f.Scan();
        // A contiguous match: root file rows need one, the fuzzy "bdgt" stays in the files scope.
        var n = f.Core.Search("budget");
        f.Events.Block(n).Dispose();
        using var second = f.Events.Block(n);
        var plugins = Enumerable.Range(0, second.Count).Select(i => second.Record(i).Plugin).ToList();
        Assert.Contains(FilesPlugin, plugins);
        Assert.True(plugins.Count(p => p == FilesPlugin) <= 5);
        var shortQuery = f.Core.Search("bu");
        using var one = f.Events.Block(shortQuery);
        Assert.All(Enumerable.Range(0, one.Count), i => Assert.NotEqual(FilesPlugin, one.Record(i).Plugin));
        using var extra = f.Events.Next<ResultsEvent>(TimeSpan.FromSeconds(1), r => r.Block.QueryNo == shortQuery)?.Block;
        Assert.Null(extra);
    }

    [Fact]
    public void ChangesApplyInOrder()
    {
        using var f = new FilesFixture("files-changes");
        f.Scan();
        FilesFixture.Touch(f.Path("Documents/kiwi.txt"));
        f.Changes([new FileChange(FileChangeKind.Created, false, f.Path("Documents/kiwi.txt"), "")]);
        Assert.Equal(["kiwi.txt"], f.Titles("kiwi"));
        File.Delete(f.Path("Documents/kiwi.txt"));
        f.Changes([new FileChange(FileChangeKind.Removed, false, f.Path("Documents/kiwi.txt"), "")]);
        Assert.Empty(f.Titles("kiwi"));
        File.Move(f.Path("notes.txt"), f.Path("mango.txt"));
        f.Changes([new FileChange(FileChangeKind.Renamed, false, f.Path("mango.txt"), f.Path("notes.txt"))]);
        Assert.Equal(["mango.txt"], f.Titles("mango"));
        Directory.Move(f.Path("Documents"), f.Path("Papers"));
        f.Changes([new FileChange(FileChangeKind.Renamed, true, f.Path("Papers"), f.Path("Documents"))]);
        using var block = f.Files("bdgt");
        Assert.Equal(f.Path("Papers"), block.Record(0).Subtitle);
    }

    [Fact]
    public void APathThatIsNotUtf8IsSkippedAndCounted()
    {
        using var f = new FilesFixture("files-utf8");
        f.Scan();
        FilesFixture.Touch(f.Path("plum.txt"));
        var bad = Encoding.UTF8.GetBytes(f.Path("bad")).Concat(new byte[] { 0xFF }).Concat(Encoding.UTF8.GetBytes(".txt")).ToArray();
        var good = Encoding.UTF8.GetBytes(f.Path("plum.txt"));
        var text = bad.Concat(good).ToArray();
        var (status, skipped) = f.Raw(
            [Record(Created, (0, (uint)bad.Length)), Record(Created, ((uint)bad.Length, (uint)good.Length))], text);
        Assert.Equal(FlashStatus.Ok, status);
        Assert.Equal(1U, skipped);
        f.Core.Flush(TimeSpan.FromSeconds(60));
        Assert.Equal(["plum.txt"], f.Titles("plum"));
    }

    [Fact]
    public void ALoneSurrogateInAPathIsSkippedNotRepaired()
    {
        using var f = new FilesFixture("files-surrogate");
        f.Scan();
        FilesFixture.Touch(f.Path("plum.txt"));
        var skippedBefore = f.Core.GetIndexStatus().Skipped;
        var lone = f.Path("bad") + "\uD800" + ".txt";
        var pair = f.Path("emoji-🍑.txt");
        FilesFixture.Touch(pair);
        var skipped = f.Core.FilesChanged(
            [
                new FileChange(FileChangeKind.Created, false, lone, ""),
                new FileChange(FileChangeKind.Renamed, false, f.Path("plum.txt"), f.Path("old") + "\uDC00"),
                new FileChange(FileChangeKind.Created, false, pair, ""),
            ],
            0);
        f.Core.Flush(TimeSpan.FromSeconds(60));
        Assert.Equal(2, skipped);
        Assert.Equal(skippedBefore + 2, f.Core.GetIndexStatus().Skipped);
        Assert.Empty(f.Titles("bad"));
        Assert.Equal(["emoji-🍑.txt"], f.Titles("emoji"));
    }

    [Fact]
    public void MalformedBatchesAreRefusedWhole()
    {
        using var f = new FilesFixture("files-errors");
        f.Scan();
        FilesFixture.Touch(f.Path("quince.txt"));
        var good = Encoding.UTF8.GetBytes(f.Path("quince.txt"));
        var rel = Encoding.UTF8.GetBytes("relative/x.txt");
        var text = good.Concat(rel).ToArray();
        var g = (0U, (uint)good.Length);
        var r = ((uint)good.Length, (uint)rel.Length);
        var cases = new (string Label, FlashFileChange[] Records, uint Size)[]
        {
            ("struct_size 40", [Record(Created, g)], 40),
            ("kind 0", [Record(Created, g), Record(0, g)], 48),
            ("kind 6", [Record(Created, g), Record(6, g)], 48),
            ("is_dir 2", [Record(Created, g), Record(Created, g, isDir: 2)], 48),
            ("reserved 1", [Record(Created, g), Record(Created, g, reserved: 1)], 48),
            ("ref past text_len", [Record(Created, g), Record(Created, (0, 9999))], 48),
            ("renamed without old_path", [Record(Created, g), Record(Renamed, g)], 48),
            ("relative path", [Record(Created, g), Record(Created, r)], 48),
        };
        foreach (var (label, records, size) in cases)
        {
            var (status, skipped) = f.Raw(records, text, size);
            Assert.True(status == FlashStatus.InvalidArgument, label);
            Assert.True(skipped == 0, label);
        }
        Assert.Equal(FlashStatus.InvalidArgument, f.Raw([Record(Created, g)], text, nullBatch: true).Status);
        Assert.Equal(FlashStatus.InvalidArgument, f.Raw([Record(Created, g)], text, nullSkipped: true).Status);
        f.Core.Flush(TimeSpan.FromSeconds(60));
        Assert.Empty(f.Titles("quince"));
    }

    [Fact]
    public void TheCursorAndTheIndexPersist()
    {
        string data;
        ulong entries;
        using (var f = new FilesFixture("files-persist"))
        {
            f.Scan();
            f.Changes([new FileChange(FileChangeKind.Removed, false, f.Path("never.txt"), "")], 77);
            Assert.Equal(77UL, f.Core.GetIndexStatus().Cursor);
            entries = f.Core.GetIndexStatus().Entries;
            data = Path.Combine(f.Dir, "data");
        }
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = data, OnEvent = events.Add });
        var ready = events.Next<IndexProgressEvent>(TimeSpan.FromSeconds(5), e => e.Status.State == IndexState.Ready)?.Status;
        Assert.NotNull(ready);
        Assert.Equal(77UL, ready.Value.Cursor);
        Assert.Equal(entries, ready.Value.Entries);
        using var block = events.Block(core.Search("bdgt", SearchScope.Files));
        Assert.Equal("budget-2026.xlsx", block.Record(0).Title);
    }

    [Fact]
    public void ProgressArrivesInOrderAndIsCopied()
    {
        using var f = new FilesFixture("files-progress", Enumerable.Range(0, 200).Select(i => $"bulk/d{i % 20}/f{i}.txt"));
        Assert.NotNull(f.Progress(s => s.State == IndexState.Empty));
        f.Scan();
        var states = new List<IndexStatus>();
        while (f.Progress(_ => true, 1) is { } s)
        {
            states.Add(s);
            if (s.State == IndexState.Ready)
            {
                break;
            }
        }
        Assert.Equal(IndexState.Ready, states[^1].State);
        Assert.DoesNotContain(states, s => s.State == IndexState.Loading);
        var scanning = states.Where(s => s.State == IndexState.Scanning).Select(s => s.Scanned).ToList();
        Assert.Equal(scanning.Order().ToList(), scanning);
        Thread.Sleep(50);
        Assert.Equal(225UL, states[^1].Entries);
    }

    [Fact]
    public void AChangedSkipListMarksTheIndexStale()
    {
        using var f = new FilesFixture("files-stale");
        f.Scan();
        f.Core.SetSetting("files.skip", "[\"Documents\"]");
        Assert.NotNull(f.Events.Next<SettingsChangedEvent>(TimeSpan.FromSeconds(5), e => e.Section == "files"));
        Assert.NotNull(f.Progress(s => s.IsStale));
        f.Scan();
        Assert.False(f.Core.GetIndexStatus().IsStale);
        Assert.DoesNotContain("budget-2026.xlsx", f.Titles("bdgt"));
    }

    [Fact]
    public unsafe void SetBlockedPathsRefusesRelative()
    {
        Assert.Equal(40, sizeof(FlashPathList));
        using var f = new FilesFixture("files-blocked");
        f.Core.SetBlockedPaths([f.Path("Documents")]);
        f.Scan();
        Assert.DoesNotContain("budget-2026.xlsx", f.Titles("bdgt"));
        Assert.Equal(["Documents"], f.Titles("documents"));
        // A relative path refuses the whole call; on every OS it is neither rooted nor absolute.
        var refused = Assert.Throws<FlashException>(() => f.Core.SetBlockedPaths(["relative", f.Path("Documents")]));
        Assert.Equal(FlashErrorKind.InvalidArgument, refused.Kind);
        f.Core.SetBlockedPaths([]);
        Assert.True(f.Core.GetIndexStatus().IsStale);
        f.Scan();
        Assert.Contains("budget-2026.xlsx", f.Titles("bdgt"));
    }

    [Fact]
    public void SetIndexPriorityAcceptsBoth()
    {
        using var f = new FilesFixture("files-priority");
        f.Core.SetIndexPriority(IndexPriority.Low);
        f.Scan();
        Assert.Equal(4UL, f.Core.GetIndexStatus().Entries);
        f.Core.SetIndexPriority(IndexPriority.Normal);
        var refused = Assert.Throws<FlashException>(() => f.Core.SetIndexPriority((IndexPriority)2));
        Assert.Equal(FlashErrorKind.InvalidArgument, refused.Kind);
    }

    [Fact]
    public unsafe void IndexRootsListEveryRoot()
    {
        Assert.Equal(16, sizeof(FlashIndexRootRecord));
        using var f = new FilesFixture("files-roots", ["Secret/a.txt"]);
        var missing = System.IO.Path.Combine(f.Dir, "missing");
        var docs = f.Path("Documents");
        var secret = f.Path("Secret");
        string Quoted(string p) => $"\"{p.Replace("\\", "\\\\", StringComparison.Ordinal)}\"";
        f.Core.SetSetting("files.roots", $"[{Quoted(docs)}, {Quoted(missing)}, {Quoted(secret)}]");
        f.Core.SetBlockedPaths([secret]);
        Assert.Equal(
            [new IndexRoot(docs, IndexRootState.Unread), new IndexRoot(missing, IndexRootState.Unread), new IndexRoot(secret, IndexRootState.Blocked)],
            f.Core.GetIndexRoots());
        f.Scan();
        Assert.Equal(
            [IndexRootState.Read, IndexRootState.Missing, IndexRootState.Blocked],
            f.Core.GetIndexRoots().Select(r => r.State));
        Assert.False(f.Core.GetIndexStatus().IsUnreachable);
    }

    [Fact]
    public void IndexRootsUseThisOsSpelling()
    {
        using var f = new FilesFixture("files-roots-spelling");
        var typed = f.Tree.Replace('\\', '/') + "/docs/";
        f.Core.SetSetting("files.roots", $"[\"{typed}\"]");
        var want = OperatingSystem.IsWindows()
            ? f.Tree.Replace('/', '\\') + "\\docs"
            : f.Tree + "/docs";
        Assert.Equal([new IndexRoot(want, IndexRootState.Unread)], f.Core.GetIndexRoots());
    }
}
