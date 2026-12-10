using System.Collections.Concurrent;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class SmallWinsTests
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
    public void SmallWinsConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_SMALL_WINS, (ulong)CoreFeatures2.SmallWins);
        Assert.Equal(16UL, (ulong)CoreFeatures2.SmallWins);
        Assert.Equal((uint)FlashScope.Downloads, (uint)SearchScope.Downloads);
        Assert.Equal((uint)FlashScope.RecentFiles, (uint)SearchScope.RecentFiles);
        Assert.Equal(47u, (uint)SearchScope.Downloads);
        Assert.Equal(48u, (uint)SearchScope.RecentFiles);
        Assert.Equal(48, (int)FlashRecordKind.Bang);
        Assert.Equal(59, (int)NativeMethods.FLASH_PLUGIN_BANGS);
        Assert.Equal(60, (int)NativeMethods.FLASH_PLUGIN_RECENT_FILES);
        Assert.Equal(75, (int)Flash.Core.Native.FlashActionKind.CleanKeyboard);
        Assert.Equal(75, (int)Flash.Core.FlashActionKind.CleanKeyboard);
    }

    [Fact]
    public void BangsQuicklinkOverrideCleanKeyboardAndFlagOff()
    {
        using var dir = new Scratch("small-wins-bridge");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features2 = CoreFeatures2.SmallWins });

        var qGh = core.Search("!gh rustlings", scope: SearchScope.Root);
        using (var bGh = WaitForBlock(queue, qGh))
        {
            Assert.True(bGh.Count > 0);
            var r0 = bGh.Record(0);
            Assert.Equal((ushort)FlashRecordKind.Bang, r0.Kind);
            Assert.Equal("!gh", r0.Accessory);
            var open = core.Activate(qGh, bGh.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.OpenUrl, open.Kind);
            Assert.Equal("https://github.com/search?q=rustlings", open.Argument);
        }

        var qSuffix = core.Search("istanbul !w", scope: SearchScope.Root);
        using (var bSuffix = WaitForBlock(queue, qSuffix))
        {
            Assert.True(bSuffix.Count > 0);
            var r0 = bSuffix.Record(0);
            Assert.Equal((ushort)FlashRecordKind.Bang, r0.Kind);
            var open = core.Activate(qSuffix, bSuffix.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.OpenUrl, open.Kind);
            Assert.Equal("https://en.wikipedia.org/w/index.php?search=istanbul", open.Argument);
        }

        core.PutQuicklink(new QuicklinkInput(0, "!gh", "https://example.com/gh?q={query}"));
        var qOv = core.Search("!gh rust", scope: SearchScope.Root);
        using (var bOv = WaitForBlock(queue, qOv))
        {
            Assert.True(bOv.Count > 0);
            Assert.Equal((ushort)FlashRecordKind.Bang, bOv.Record(0).Kind);
            var open = core.Activate(qOv, bOv.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.OpenUrl, open.Kind);
            Assert.Equal("https://example.com/gh?q=rust", open.Argument);
        }

        var qClean = core.Search("clean keyboard", scope: SearchScope.Root);
        using (var bClean = WaitForBlock(queue, qClean))
        {
            Assert.True(bClean.Count > 0);
            Assert.Equal("Clean Keyboard", bClean.Record(0).Title);
            var clean = core.Activate(qClean, bClean.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.CleanKeyboard, clean.Kind);
        }

        using var offDir = new Scratch("small-wins-bridge-off");
        using var offQueue = new BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig { DataDir = offDir.Path, OnEvent = offQueue.Add });

        var exDownloads = Assert.Throws<FlashException>(() => offCore.Search("", scope: SearchScope.Downloads));
        Assert.Equal(FlashErrorKind.InvalidArgument, exDownloads.Kind);
        var exRecent = Assert.Throws<FlashException>(() => offCore.Search("", scope: SearchScope.RecentFiles));
        Assert.Equal(FlashErrorKind.InvalidArgument, exRecent.Kind);
    }
}
