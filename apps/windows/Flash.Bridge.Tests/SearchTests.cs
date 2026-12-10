using System.Collections.Concurrent;
using System.Runtime.CompilerServices;
using Flash.Core;
using NativeAction = Flash.Core.Native.FlashAction;
using NativeActionKind = Flash.Core.Native.FlashActionKind;
using NativeAppRecord = Flash.Core.Native.FlashAppRecord;
using NativePick = Flash.Core.Native.FlashPick;
using NativeScope = Flash.Core.Native.FlashScope;
using NativeSearchRequest = Flash.Core.Native.FlashSearchRequest;

namespace Flash.Bridge.Tests;

public sealed class SearchTests
{
    // Under bin/, which git ignores, so test runs never write outside the repo.
    private static string TempDir(string name) =>
        Scratch.HeldDirectory(name);

    private static readonly AppRecord _safari = new("com.apple.Safari", "Safari", [], "/Applications/Safari.app", "icon:safari", 0);
    private static readonly AppRecord _slack = new("com.tinyspeck.slackmacgap", "Slack", [], "/Applications/Slack.app", "", 0);

    /// <summary>Collects events from the core thread and waits for them in arrival order.</summary>
    private sealed class Events : IDisposable
    {
        private readonly BlockingCollection<FlashEvent> _queue = [];

        public void Add(FlashEvent e) => _queue.Add(e);

        public T Next<T>(Func<T, bool> match) where T : FlashEvent
        {
            var deadline = DateTime.UtcNow.AddSeconds(5);
            while (true)
            {
                var left = deadline - DateTime.UtcNow;
                Assert.True(left > TimeSpan.Zero, $"no {typeof(T).Name} within 5 s");
                if (_queue.TryTake(out var e, left))
                {
                    if (e is T hit && match(hit))
                    {
                        return hit;
                    }
                    (e as ResultsEvent)?.Block.Dispose();
                }
            }
        }

        public ResultBlock Block(ulong queryNo) => Next<ResultsEvent>(r => r.Block.QueryNo == queryNo).Block;

        public void Stale() => Next<ResultsStaleEvent>(_ => true);

        public void Dispose()
        {
            while (_queue.TryTake(out var e))
            {
                (e as ResultsEvent)?.Block.Dispose();
            }
            _queue.Dispose();
        }
    }

    [Fact]
    public void LayoutsAndNumbersMatchTheNativeSide()
    {
        Assert.Equal(112, Unsafe.SizeOf<NativeSearchRequest>());
        Assert.Equal(88, Unsafe.SizeOf<NativeAppRecord>());
        Assert.Equal(24, Unsafe.SizeOf<NativeAction>());
        foreach (var kind in Enum.GetValues<FlashActionKind>())
        {
            Assert.Equal(kind.ToString(), ((NativeActionKind)(uint)kind).ToString());
        }
        Assert.Equal(Enum.GetValues<FlashActionKind>().Length, Enum.GetValues<NativeActionKind>().Length);
        foreach (var pick in Enum.GetValues<Pick>())
        {
            Assert.Equal(pick.ToString(), ((NativePick)(uint)pick).ToString());
        }
        Assert.Equal(Enum.GetValues<Pick>().Length, Enum.GetValues<NativePick>().Length);
        foreach (var scope in Enum.GetValues<SearchScope>())
        {
            Assert.Equal(scope.ToString(), ((NativeScope)(uint)scope).ToString());
        }
        Assert.Equal(Enum.GetValues<SearchScope>().Length, Enum.GetValues<NativeScope>().Length);
        Assert.Equal(1u, (uint)ProjectSource.Xcode);
        Assert.Equal(67_108_864UL, (ulong)CoreFeatures.Integrations);
    }

    [Fact]
    public void SyncThenSearchReadsTheBlock()
    {
        using var events = new Events();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("sync"), OnEvent = events.Add });
        core.AppsSync([_safari, _slack]);
        var n = core.Search("saf");
        using var block = events.Block(n);
        var row = block.Record(0);
        Assert.Equal("Safari", row.Title);
        Assert.Equal([((ushort)0, (ushort)3)], row.Matches);
        Assert.Equal("icon:safari", row.IconKey);
    }

    [Fact]
    public void ActivateOpensTheAppAndRejectsStaleClicks()
    {
        using var events = new Events();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("activate"), OnEvent = events.Add });
        core.AppsSync([_safari, _slack]);
        var n = core.Search("saf");
        ulong b;
        using (var block = events.Block(n))
        {
            b = block.BlockNo;
        }
        Assert.NotEqual(0ul, b);
        Assert.Equal(new FlashAction(FlashActionKind.OpenApp, "/Applications/Safari.app"), core.Activate(n, b, 0));
        var stale = Assert.Throws<FlashException>(() => core.Activate(n + 1000, b, 0));
        Assert.Equal(FlashErrorKind.NotFound, stale.Kind);
        var noBlock = Assert.Throws<FlashException>(() => core.Activate(n, 0, 0));
        Assert.Equal(FlashErrorKind.NotFound, noBlock.Kind);
    }

    [Theory]
    [InlineData("muzik", "Music", "/System/Applications/Music.app")]
    [InlineData("musique", "Music", "/System/Applications/Music.app")]
    [InlineData("notlar", "Notes", "/System/Applications/Notes.app")]
    [InlineData("bloknot", "Notes", "/System/Applications/Notes.app")]
    public void AltNamesFindTheirAppWithoutHighlights(string query, string title, string launch)
    {
        using var events = new Events();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("alt-names"), OnEvent = events.Add });
        // Alt names on the first and the last record with a record without any in between, so a
        // wrong per-record offset or a wrong index inside one record's span points at other bytes.
        core.AppsSync([
            new AppRecord("com.apple.Music", "Music", ["Müzik", "Musique"], "/System/Applications/Music.app", "", 0),
            _safari,
            new AppRecord("com.apple.Notes", "Notes", ["Notlar", "Bloknot"], "/System/Applications/Notes.app", "", 0),
        ]);
        var n = core.Search(query);
        using var block = events.Block(n);
        var row = block.Record(0);
        Assert.Equal(title, row.Title);
        Assert.Empty(row.Matches);
        Assert.Equal(new FlashAction(FlashActionKind.OpenApp, launch), core.Activate(n, block.BlockNo, 0));
    }

    [Fact]
    public void RemovingAnAppRaisesANewStaleEvent()
    {
        using var events = new Events();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("stale"), OnEvent = events.Add });
        core.AppsSync([_safari, _slack]);
        // The setup sync raises its own stale event; it must not count as the one under test.
        events.Stale();
        core.AppsChanged([], ["com.apple.Safari"]);
        events.Stale();
    }

    [Fact]
    public void TurkishTitlesHighlightInUtf16()
    {
        using var events = new Events();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("turkish"), OnEvent = events.Add });
        core.AppsSync([new AppRecord("tr.cagri", "Çağrı Merkezi", [], "/Applications/Cagri.app", "", 0)]);
        var n = core.Search("cagri");
        using var block = events.Block(n);
        var row = block.Record(0);
        Assert.Equal("Çağrı Merkezi", row.Title);
        Assert.Equal([((ushort)0, (ushort)5)], row.Matches);
    }
}
