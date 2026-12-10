using System.Collections.Concurrent;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class EmojiTests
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
    public void EmojiConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_EMOJI, (ulong)CoreFeatures2.Emoji);
        Assert.Equal(8UL, (ulong)CoreFeatures2.Emoji);
        Assert.Equal((uint)FlashScope.Emoji, (uint)SearchScope.Emoji);
        Assert.Equal(46u, (uint)SearchScope.Emoji);
        Assert.Equal(47, (int)FlashRecordKind.Emoji);
        Assert.Equal(58, (int)NativeMethods.FLASH_PLUGIN_EMOJI);
    }

    [Fact]
    public void EmojiSearchActivateSkinToneAndFeatureFlag()
    {
        using var dir = new Scratch("emoji-bridge");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features2 = CoreFeatures2.Emoji });

        var qTr = core.Search("ates", scope: SearchScope.Emoji);
        using (var bTr = WaitForBlock(queue, qTr))
        {
            Assert.True(bTr.Count > 0);
            Assert.Equal("🔥", bTr.Record(0).Title);
            Assert.Equal("fire", bTr.Record(0).Subtitle);
            var paste = core.Activate(qTr, bTr.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.PasteText, paste.Kind);
            Assert.Equal("🔥", paste.Argument);
            var copy = core.Activate(qTr, bTr.BlockNo, 0, Pick.Alternate);
            Assert.Equal(Flash.Core.FlashActionKind.CopyText, copy.Kind);
            Assert.Equal("🔥", copy.Argument);
            var copyName = core.Activate(qTr, bTr.BlockNo, 0, Pick.Action3);
            Assert.Equal(Flash.Core.FlashActionKind.CopyText, copyName.Kind);
            Assert.Equal("fire", copyName.Argument);
        }

        core.SetSetting("emoji.skin_tone", "\"medium_dark\"");
        var qWave = core.Search("waving hand", scope: SearchScope.Emoji);
        using (var bWave = WaitForBlock(queue, qWave))
        {
            Assert.True(bWave.Count > 0);
            Assert.Equal("👋🏾", bWave.Record(0).Title);
        }

        using var offDir = new Scratch("emoji-bridge-off");
        using var offQueue = new BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig { DataDir = offDir.Path, OnEvent = offQueue.Add });
        var ex = Assert.Throws<FlashException>(() => offCore.Search("fire", scope: SearchScope.Emoji));
        Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
    }
}
