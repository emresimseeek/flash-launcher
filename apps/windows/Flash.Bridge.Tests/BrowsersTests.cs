using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class BrowsersTests
{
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
    public unsafe void BrowserConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG_BROWSERS, (ulong)CoreFeatures.Browsers);
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG_BROWSER_TABS, (ulong)CoreFeatures.BrowserTabs);
        Assert.Equal((uint)FlashRowActionKind.CopyUrl, (uint)RowActionKind.CopyUrl);
        Assert.Equal((uint)FlashScope.BrowserHistory, (uint)SearchScope.BrowserHistory);
        Assert.Equal((uint)FlashScope.Bookmarks, (uint)SearchScope.Bookmarks);
        Assert.Equal((uint)FlashScope.BrowserTabs, (uint)SearchScope.BrowserTabs);
        Assert.Equal((uint)Flash.Core.Native.FlashActionKind.BrowserTab, (uint)Flash.Core.FlashActionKind.BrowserTab);
        Assert.Equal((uint)FlashBookmarkSource.Safari, (uint)BookmarkSource.Safari);
        Assert.Equal(1u, (uint)BrowserTabsState.Listed);
        Assert.Equal(6u, (uint)BrowserTabsState.Failed);
        Assert.Equal(NativeMethods.FLASH_BROWSER_TAB_FLAG_ACTIVE, (uint)BrowserTabFlags.Active);
        Assert.Equal(NativeMethods.FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW, (uint)BrowserTabFlags.FrontWindow);
        Assert.Equal(NativeMethods.FLASH_BROWSER_FLAG_CAN_RELOAD, (uint)BrowserFlags.CanReload);
        Assert.Equal(40, (int)FlashRecordKind.WebPage);
        Assert.Equal(41, (int)FlashRecordKind.Bookmark);
        Assert.Equal(38, (int)FlashRecordKind.Tab);
        Assert.Equal(88, sizeof(FlashBrowserTab));
        Assert.Equal(24, sizeof(FlashBrowserState));
        Assert.Equal(32, sizeof(FlashBrowserTabsFeed));
        Assert.Equal(0, (int)Marshal.OffsetOf<FlashBrowserTab>(nameof(FlashBrowserTab.app)));
        Assert.Equal(80, (int)Marshal.OffsetOf<FlashBrowserTab>(nameof(FlashBrowserTab.flags)));
        Assert.Equal(84, (int)Marshal.OffsetOf<FlashBrowserTab>(nameof(FlashBrowserTab.reserved)));
        Assert.Equal(0, (int)Marshal.OffsetOf<FlashBrowserState>(nameof(FlashBrowserState.app)));
        Assert.Equal(16, (int)Marshal.OffsetOf<FlashBrowserState>(nameof(FlashBrowserState.state)));
        Assert.Equal(20, (int)Marshal.OffsetOf<FlashBrowserState>(nameof(FlashBrowserState.flags)));
        Assert.Equal(0, (int)Marshal.OffsetOf<FlashBrowserTabsFeed>(nameof(FlashBrowserTabsFeed.struct_size)));
        Assert.Equal(24, (int)Marshal.OffsetOf<FlashBrowserTabsFeed>(nameof(FlashBrowserTabsFeed.states)));
    }

    [Fact]
    public void BookmarksSupplyAcceptsValidAndRejectsInvalidRecords()
    {
        var dir = Scratch.HeldDirectory("browsers-supply");
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = _ => { }, Features = CoreFeatures.Browsers });
        core.BookmarksSupply(BookmarkSource.Safari, Array.Empty<BookmarkRecord>());
        core.BookmarksSupply(BookmarkSource.Safari, new[]
        {
            new BookmarkRecord("saf-1", "Apple Dev", "https://developer.apple.com/", "Reading List"),
        });

        Assert.Throws<FlashException>(() =>
            core.BookmarksSupply(BookmarkSource.Safari, new[]
            {
                new BookmarkRecord("", "No ID", "https://example.com/", ""),
            }));
    }

    [Fact]
    public void BrowserTabsRoundTripAndAddressBarUrl()
    {
        var dir = Scratch.HeldDirectory("browser-tabs-cs");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = queue.Add, Features = CoreFeatures.Browsers | CoreFeatures.BrowserTabs });

        core.ScopeShown(SearchScope.BrowserTabs);
        core.BrowserTabsSet(
            [
                new BrowserTabRecord(
                    "com.apple.Safari",
                    "42",
                    "2",
                    "Apple",
                    "https://apple.com/",
                    BrowserTabFlags.FrontWindow | BrowserTabFlags.Active),
            ],
            [
                new BrowserStateRecord("com.apple.Safari", BrowserTabsState.Listed),
            ]);

        var q = core.Search("", SearchScope.BrowserTabs);
        using (var block = WaitForBlock(queue, q))
        {
            Assert.Equal(1, block.Count);
            Assert.Equal((ushort)FlashRecordKind.Tab, block.Record(0).Kind);
            var action = core.Activate(block.QueryNo, block.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.BrowserTab, action.Kind);
            Assert.Equal("switch\ncom.apple.Safari\n42\n2\nhttps://apple.com/", action.Argument);
        }

        core.BrowserTabsSet(Array.Empty<BrowserTabRecord>(), Array.Empty<BrowserStateRecord>());
        core.ScopeLeft(SearchScope.BrowserTabs);

        Assert.Throws<FlashException>(() =>
            core.BrowserTabsSet(
                [new BrowserTabRecord("", "1", "1", "Bad", "https://example.com/")],
                Array.Empty<BrowserStateRecord>()));

        Assert.Equal("https://github.com/x", core.AddressBarUrl("github.com/x"));
        var miss = Assert.Throws<FlashException>(() => core.AddressBarUrl("search words"));
        Assert.Equal(FlashErrorKind.NotFound, miss.Kind);
        var tooLong = Assert.Throws<FlashException>(() => core.AddressBarUrl(new string('a', 8193)));
        Assert.Equal(FlashErrorKind.InvalidArgument, tooLong.Kind);
    }
}
