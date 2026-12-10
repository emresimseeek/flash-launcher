using Flash.Core;

namespace Flash.Bridge.Tests;

/// <summary>A core on a fake clock that moves one second per copy, so every copy has its own last use.</summary>
internal sealed class ClipFixture : IDisposable
{
    private long _now = 1_764_000_000_000;

    public ClipFixture(string name)
    {
        Events = new CoreEvents();
        Core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir(name), OnEvent = Events.Add });
        TestHooks.SetClock(Core, _now);
    }

    public Core.Core Core { get; }

    public CoreEvents Events { get; }

    public long Tick()
    {
        _now += 1000;
        TestHooks.SetClock(Core, _now);
        return _now;
    }

    public void Copy(ClipContent content, string? sourceApp = null)
    {
        Tick();
        Core.ClipboardChanged(content, sourceApp);
    }

    public void Copy(string text) => Copy(new TextClip(text));

    public static List<string> Titles(ResultBlock block) =>
        Enumerable.Range(0, block.Count).Select(i => block.Record(i).Title).ToList();

    /// <summary>The one block of the empty clipboard query.</summary>
    public ResultBlock Browse() => Events.Block(Core.Search("", SearchScope.Clipboard));

    /// <summary>Both blocks of a clipboard query.</summary>
    public (ulong QueryNo, ResultBlock First, ResultBlock Second) TwoBlocks(string query)
    {
        var n = Core.Search(query, SearchScope.Clipboard);
        var first = Events.Block(n);
        return (n, first, Events.Block(n));
    }

    /// <summary>True when another block of <paramref name="queryNo"/> arrives within a second.</summary>
    public bool AnotherBlock(ulong queryNo)
    {
        using var block = Events.Next<ResultsEvent>(TimeSpan.FromSeconds(1), r => r.Block.QueryNo == queryNo)?.Block;
        return block is not null;
    }

    /// <summary>The PasteClip id of row <paramref name="row"/> of <paramref name="block"/>.</summary>
    public string Id(ulong queryNo, ResultBlock block, uint row)
    {
        var action = Core.Activate(queryNo, block.BlockNo, row);
        Assert.Equal(FlashActionKind.PasteClip, action.Kind);
        return action.Argument;
    }

    public void Dispose()
    {
        Core.Dispose();
        Events.Dispose();
    }
}

public sealed class ClipboardTests
{
    private const ushort ClipKindNumber = 3;
    private const ushort CommandKind = 2;
    private const ushort ClipboardPlugin = 3;

    // A 1x1 PNG.
    private static readonly byte[] _onePixel = Convert.FromBase64String(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==");

    [Fact]
    public void CopyClipDecodes()
    {
        using var f = new ClipFixture("clip-copy-decodes");
        f.Copy("alpha");
        var n = f.Core.Search("", SearchScope.Clipboard);
        using var block = f.Events.Block(n);
        var pasted = f.Id(n, block, 0);
        Assert.Equal(12u, (uint)FlashActionKind.CopyClip);
        Assert.Equal(new FlashAction(FlashActionKind.CopyClip, pasted), f.Core.Activate(n, block.BlockNo, 0, Pick.Alternate));
    }

    [Fact]
    public void BrowseShowsTheNewestFirstInOneBlock()
    {
        using var f = new ClipFixture("clip-browse");
        foreach (var text in new[] { "alpha", "beta", "gamma" })
        {
            f.Copy(text);
        }
        var n = f.Core.Search("", SearchScope.Clipboard);
        using var block = f.Events.Block(n);
        Assert.Equal(["gamma", "beta", "alpha"], ClipFixture.Titles(block));
        for (var i = 0; i < block.Count; i++)
        {
            Assert.Equal(ClipKindNumber, block.Record(i).Kind);
            Assert.Equal(ClipboardPlugin, block.Record(i).Plugin);
        }
        Assert.False(f.AnotherBlock(n), "browse is one block");
    }

    [Fact]
    public void ARepeatCopyIsOneItemWithOneId()
    {
        using var f = new ClipFixture("clip-dedup");
        f.Copy("a1");
        f.Copy("b1");
        f.Copy("a1");
        var n = f.Core.Search("", SearchScope.Clipboard);
        using var block = f.Events.Block(n);
        Assert.Equal(["a1", "b1"], ClipFixture.Titles(block));
        var first = f.Id(n, block, 0);
        f.Tick();
        var (m, again, second) = f.TwoBlocks("a1");
        using (again)
        using (second)
        {
            Assert.Equal("a1", ClipFixture.Titles(again)[0]);
            Assert.Equal(first, f.Id(m, again, 0));
        }
    }

    [Fact]
    public void TurkishFoldingFindsClipsInRamAndOnDisk()
    {
        using var f = new ClipFixture("clip-turkish");
        foreach (var text in new[] { "Şeker listesi", "Çağrı merkezi", "ılık su" })
        {
            f.Copy(text);
        }
        foreach (var (query, title) in new[] { ("seker", "Şeker listesi"), ("cagri", "Çağrı merkezi"), ("ilik", "ılık su") })
        {
            var (_, first, second) = f.TwoBlocks(query);
            using (first)
            using (second)
            {
                Assert.Equal(title, ClipFixture.Titles(first)[0]);
            }
        }
        TestHooks.SetClipMirrorCap(f.Core, 1);
        f.Core.Flush(TimeSpan.FromSeconds(5));
        foreach (var (query, title) in new[] { ("seker", "Şeker listesi"), ("cagri", "Çağrı merkezi") })
        {
            var (_, first, second) = f.TwoBlocks(query);
            using (first)
            using (second)
            {
                Assert.DoesNotContain(title, ClipFixture.Titles(first));
                Assert.Equal(title, ClipFixture.Titles(second)[0]);
            }
        }
        var (_, ram, fts) = f.TwoBlocks("ilik");
        using (ram)
        using (fts)
        {
            Assert.Equal("ılık su", ClipFixture.Titles(ram)[0]);
        }
    }

    [Fact]
    public void EachBlockOfATwoPhaseQueryPastesWhatItShowed()
    {
        using var f = new ClipFixture("clip-two-blocks");
        f.Copy("alpha old");
        f.Copy("axlxpxhxa new");
        TestHooks.SetClipMirrorCap(f.Core, 1);
        f.Core.Flush(TimeSpan.FromSeconds(5));
        var (n, first, second) = f.TwoBlocks("alpha");
        using (first)
        using (second)
        {
            Assert.Equal(["axlxpxhxa new"], ClipFixture.Titles(first));
            Assert.Equal(["alpha old", "axlxpxhxa new"], ClipFixture.Titles(second));
            Assert.Equal(first.BlockNo + 1, second.BlockNo);
            var fast = f.Id(n, first, 0);
            var slow = f.Id(n, second, 0);
            Assert.NotEqual(fast, slow);
            Assert.Equal(fast, f.Id(n, second, 1));
            Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => f.Core.Activate(n, 0, 0)).Kind);
            using var browse = f.Browse();
            Assert.Equal(
                FlashErrorKind.NotFound,
                Assert.Throws<FlashException>(() => f.Core.Activate(n, first.BlockNo, 0)).Kind);
        }
    }

    [Fact]
    public void ClipReadsEveryFormat()
    {
        using var f = new ClipFixture("clip-get");
        var html = "<b>rich</b>"u8.ToArray();
        var rtf = "{\\rtf1 rich}"u8.ToArray();
        f.Copy(new TextClip("rich text", html, rtf));
        f.Copy(new ImageClip(_onePixel));
        f.Copy(new FilesClip(["/tmp/a.txt", "/tmp/b.txt"]));
        using var browse = f.Browse();
        // The image title carries the size from its PNG header.
        Assert.Equal(["a.txt and 1 more", "Image 1\u00d71", "rich text"], ClipFixture.Titles(browse));
        var n = browse.QueryNo;
        var files = f.Core.Clip(f.Id(n, browse, 0));
        Assert.Equal(ClipKind.Files, files.Kind);
        Assert.Equal(["/tmp/a.txt", "/tmp/b.txt"], files.FilePaths);
        var image = f.Core.Clip(f.Id(n, browse, 1));
        Assert.Equal(ClipKind.Image, image.Kind);
        Assert.Equal(_onePixel, File.ReadAllBytes(image.ImagePath!));
        var rich = f.Core.Clip(f.Id(n, browse, 2));
        Assert.Equal("rich text", rich.Text);
        Assert.Equal(html, File.ReadAllBytes(rich.HtmlPath!));
        Assert.Equal(rtf, File.ReadAllBytes(rich.RtfPath!));
        Assert.True(rich.CopiedAt <= rich.LastUsedAt);
    }

    [Fact]
    public void DeleteAndClearRemoveClips()
    {
        using var f = new ClipFixture("clip-delete");
        f.Copy(new ImageClip(_onePixel));
        string id;
        using (var browse = f.Browse())
        {
            id = f.Id(browse.QueryNo, browse, 0);
        }
        var path = f.Core.Clip(id).ImagePath!;
        f.Core.DeleteClip(id);
        Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => f.Core.Clip(id)).Kind);
        Assert.False(File.Exists(path));

        f.Copy("first");
        f.Copy("second");
        DateTimeOffset t2;
        using (var latest = f.Browse())
        {
            t2 = f.Core.Clip(f.Id(latest.QueryNo, latest, 0)).LastUsedAt;
        }
        Assert.Equal(1UL, f.Core.ClearClips(ClipClear.LastUsedBefore, t2));
        using (var after = f.Browse())
        {
            Assert.Equal(["second"], ClipFixture.Titles(after));
        }
        Assert.Equal(1UL, f.Core.ClearClips(ClipClear.All));
        using var empty = f.Browse();
        Assert.Equal(0, empty.Count);
    }

    [Fact]
    public void IgnoredAppsHugeTextsAndBadImagesAreNotKept()
    {
        using var f = new ClipFixture("clip-privacy");
        f.Copy("kept");
        f.Core.SetSetting("clipboard.ignored_apps", "[\"com.example.secret\"]");
        f.Copy(new TextClip("a password"), "com.example.secret");
        f.Copy(new TextClip(new string('x', 11 * 1024 * 1024)));
        using (var browse = f.Browse())
        {
            Assert.Equal(["kept"], ClipFixture.Titles(browse));
        }
        Assert.Equal(
            FlashErrorKind.InvalidArgument,
            Assert.Throws<FlashException>(() => f.Core.ClipboardChanged(new ImageClip("GIF89a"u8.ToArray()))).Kind);
    }

    [Fact]
    public void RootShowsClipboardHistoryAndNoClips()
    {
        using var f = new ClipFixture("clip-root");
        f.Copy("alpha clip");
        var n = f.Core.Search("clipboard");
        using (var block = f.Events.Block(n))
        {
            Assert.Equal("Clipboard History", block.Record(0).Title);
            Assert.Equal(CommandKind, block.Record(0).Kind);
            Assert.Equal(new FlashAction(FlashActionKind.ShowList, "clipboard"), f.Core.Activate(n, block.BlockNo, 0));
        }
        var m = f.Core.Search("alpha");
        using (var root = f.Events.Block(m))
        {
            for (var i = 0; i < root.Count; i++)
            {
                Assert.NotEqual(ClipboardPlugin, root.Record(i).Plugin);
            }
        }
        Assert.False(f.AnotherBlock(m), "root keeps one block");
    }
}
