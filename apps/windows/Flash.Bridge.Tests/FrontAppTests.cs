using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class FrontAppTests
{
    private static string FileManagerId =>
        RuntimeInformation.IsOSPlatform(OSPlatform.Windows) ? "explorer.exe" : "com.apple.finder";

    private static string ExpectedRoute =>
        RuntimeInformation.IsOSPlatform(OSPlatform.Windows) ? "explorer" : "finder";

    private static string OsPath(string name) =>
        RuntimeInformation.IsOSPlatform(OSPlatform.Windows) ? $@"C:\work\{name}" : $"/work/{name}";

    private static ResultBlock WaitForBlock(BlockingCollection<FlashEvent> queue, ulong queryNo)
    {
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (true)
        {
            var left = deadline - DateTime.UtcNow;
            Assert.True(left > TimeSpan.Zero, "no ResultsEvent within 5 s");
            if (queue.TryTake(out var ev, left) && ev is ResultsEvent results)
            {
                if (results.Block.QueryNo == queryNo)
                {
                    return results.Block;
                }
                results.Block.Dispose();
            }
        }
    }

    [Fact]
    public void FrontAppAndFileSelectionRoundTrip()
    {
        using var dir = new Scratch("front-app-roundtrip");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features = CoreFeatures.FileSelection | CoreFeatures.FileActions });

        Assert.Equal((ulong)CoreFeatures.FileSelection, NativeMethods.FLASH_CONFIG_FLAG_FILE_SELECTION);

        core.SetFrontApp(FileManagerId);
        var q = core.Search("selection", SearchScope.Root);
        using (var block = WaitForBlock(queue, q))
        {
            var found = false;
            for (var i = 0; i < block.Count; i++)
            {
                var row = block.Record(i);
                if (row.Title is "Finder Selection" or "Explorer Selection")
                {
                    var action = core.Activate(block.QueryNo, block.BlockNo, (uint)i, Pick.Primary);
                    Assert.Equal(Flash.Core.FlashActionKind.OpenAppObjects, action.Kind);
                    Assert.Equal($"selection\n{ExpectedRoute}", action.Argument);
                    found = true;
                    break;
                }
            }
            Assert.True(found, "expected file-manager selection command");
        }

        var p1 = OsPath("budget.xlsx");
        var p2 = OsPath("notes.md");
        core.SetFileSelection([
            new FileSelectionRecord(p1),
            new FileSelectionRecord(p2),
        ]);
        var q2 = core.Search("", SearchScope.FileSelection);
        using (var block = WaitForBlock(queue, q2))
        {
            Assert.Equal(3, block.Count);
            Assert.Equal("2 Selected Items", block.Record(0).Title);
            var actions = core.RowActions(block.QueryNo, block.BlockNo, 0);
            Assert.Contains(actions, a => a.Kind == RowActionKind.ShowInfo);
        }

        core.SetFileSelection([]);
        core.SetFrontApp("");
    }

    [Fact]
    public void CoreWithoutBitListsNoSelectionCommand()
    {
        using var dir = new Scratch("front-app-no-bit");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = dir.Path, OnEvent = _ => { } });
        core.SetFrontApp(FileManagerId);
        var commands = core.CommandList();
        Assert.DoesNotContain(commands, c => c.ItemKey == "commands:files.selection");
        Assert.DoesNotContain(commands, c => c.ItemKey == "commands:browser.current_tab");
        Assert.DoesNotContain(commands, c => c.ItemKey == "commands:media.now_playing");
        var ex = Assert.Throws<FlashException>(() => core.Search("", SearchScope.NowPlaying));
        Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
    }

    [Fact]
    public void FrontTabRoundTripAndActions()
    {
        using var dir = new Scratch("front-tab-roundtrip");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features = CoreFeatures.FrontTab });

        Assert.Equal((ulong)CoreFeatures.FrontTab, NativeMethods.FLASH_CONFIG_FLAG_FRONT_TAB);

        core.SetFrontTab(new TabRecord(
            "Example Page",
            "https://example.com/a (b)",
            "com.apple.Safari",
            TabFlags.CanReadingList));

        var q = core.Search("", SearchScope.FrontTab);
        using (var block = WaitForBlock(queue, q))
        {
            Assert.Equal(1, block.Count);
            var row = block.Record(0);
            Assert.Equal("Example Page", row.Title);
            Assert.Equal("https://example.com/a (b)", row.Subtitle);
            var primary = core.Activate(block.QueryNo, block.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.CopyText, primary.Kind);
            Assert.Equal("https://example.com/a (b)", primary.Argument);
            var alt = core.Activate(block.QueryNo, block.BlockNo, 0, Pick.Alternate);
            Assert.Equal(Flash.Core.FlashActionKind.CopyText, alt.Kind);
            Assert.Equal("[Example Page](https://example.com/a%20%28b%29)", alt.Argument);
            var actions = core.RowActions(block.QueryNo, block.BlockNo, 0);
            Assert.Contains(actions, a => a.Kind == RowActionKind.AddToReadingList);
            Assert.Contains(actions, a => a.Kind == RowActionKind.SaveAsQuicklink);
            Assert.Contains(actions, a => a.Kind == RowActionKind.CopyName);
        }

        core.SetFrontTab(null);
    }

    [Fact]
    public void FrontAppBrowserRoutesMatchHostOs()
    {
        using var dir = new Scratch("front-app-browsers");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features = CoreFeatures.FrontTab });

        (string Id, string Route)[] pairs = RuntimeInformation.IsOSPlatform(OSPlatform.Windows)
            ? [("chrome.exe", "chromium"), ("msedge.exe", "chromium"), ("firefox.exe", "firefox")]
            : [("com.google.Chrome", "chromium"), ("com.apple.Safari", "safari")];

        foreach (var (appId, wantRoute) in pairs)
        {
            core.SetFrontApp(appId);
            var q = core.Search("current tab", SearchScope.Root);
            using var block = WaitForBlock(queue, q);
            var matched = false;
            for (var i = 0; i < block.Count; i++)
            {
                if (block.Record(i).Title == "Current Tab")
                {
                    var act = core.Activate(block.QueryNo, block.BlockNo, (uint)i, Pick.Primary);
                    Assert.Equal(Flash.Core.FlashActionKind.OpenAppObjects, act.Kind);
                    Assert.Equal($"tab\n{wantRoute}", act.Argument);
                    matched = true;
                    break;
                }
            }
            Assert.True(matched, $"expected Current Tab for {appId}");
        }
    }

    [Fact]
    public void NowPlayingRoundTripAndActions()
    {
        using var dir = new Scratch("now-playing-roundtrip");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features = CoreFeatures.NowPlaying });

        Assert.Equal((ulong)CoreFeatures.NowPlaying, NativeMethods.FLASH_CONFIG_FLAG_NOW_PLAYING);

        core.SetNowPlaying([
            new TrackRecord(
                "music",
                "Midnight City",
                "M83",
                "Hurry Up",
                "Music",
                "com.apple.Music",
                TrackFlags.Playing | TrackFlags.CanFavorite | TrackFlags.Favorited),
            new TrackRecord(
                "spotify",
                "Bohemian Rhapsody",
                "Queen",
                "A Night at the Opera",
                "Spotify",
                "com.spotify.client",
                TrackFlags.None),
        ]);

        var q = core.Search("", SearchScope.NowPlaying);
        using (var block = WaitForBlock(queue, q))
        {
            Assert.Equal(2, block.Count);
            var music = block.Record(0);
            Assert.Equal("Midnight City", music.Title);
            Assert.Equal("M83 \u00b7 Hurry Up", music.Subtitle);
            Assert.Equal("Playing", music.Accessory);
            var toggle = core.Activate(block.QueryNo, block.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.TogglePlayback, toggle.Kind);
            Assert.Equal("music", toggle.Argument);

            var musicActions = core.RowActions(block.QueryNo, block.BlockNo, 0);
            Assert.Contains(musicActions, a => a.Kind == RowActionKind.NextTrack);
            Assert.Contains(musicActions, a => a.Kind == RowActionKind.PreviousTrack);
            Assert.Contains(musicActions, a => a.Kind == RowActionKind.FavoriteTrack && a.Title == "Remove from Favorites");
            Assert.Contains(musicActions, a => a.Kind == RowActionKind.ShowTrackInApp && a.Title == "Show in Music");

            var spotifyActions = core.RowActions(block.QueryNo, block.BlockNo, 1);
            Assert.DoesNotContain(spotifyActions, a => a.Kind == RowActionKind.FavoriteTrack);
            Assert.Contains(spotifyActions, a => a.Kind == RowActionKind.ShowTrackInApp && a.Title == "Show in Spotify");
        }

        core.SetNowPlaying([]);
    }
}
