using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack16CTests
{
    [Fact]
    public void Pack16CConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK16_C, (ulong)CoreFeatures2.Pack16C);
        Assert.Equal(2048UL, (ulong)CoreFeatures2.Pack16C);
        Assert.Equal((uint)FlashScope.Docker, (uint)SearchScope.Docker);
        Assert.Equal((uint)FlashScope.PasteStack, (uint)SearchScope.PasteStack);
        Assert.Equal(58u, (uint)SearchScope.Docker);
        Assert.Equal(59u, (uint)SearchScope.PasteStack);
        Assert.Equal((ushort)70, NativeMethods.FLASH_PLUGIN_DOCKER);
        Assert.Equal((ushort)71, NativeMethods.FLASH_PLUGIN_PASTE_STACK);
    }

    [Fact]
    public void PasteStackAndFeatureFlagGatingRoundtrip()
    {
        using var dir = new Scratch("pack16c-bridge");
        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features2 = CoreFeatures2.Pack16C });

        core.ClipboardChanged(new TextClip("first-item"), null);
        core.ClipboardChanged(new TextClip("second-item"), null);
        core.Flush(TimeSpan.FromSeconds(10));

        var qClip = core.Search("", scope: SearchScope.Clipboard);
        using (var bClip = Block(queue, qClip))
        {
            Assert.Equal(2, bClip.Count);
            var add1 = core.Activate(qClip, bClip.BlockNo, 1, Pick.Action4);
            Assert.Equal(Core.FlashActionKind.ShowMessage, add1.Kind);
            Assert.Equal("Added to paste stack (1 queued)", add1.Argument);
            var add2 = core.Activate(qClip, bClip.BlockNo, 0, Pick.Action4);
            Assert.Equal(Core.FlashActionKind.ShowMessage, add2.Kind);
            Assert.Equal("Added to paste stack (2 queued)", add2.Argument);
        }

        var qStack = core.Search("", scope: SearchScope.PasteStack);
        using (var bStack = Block(queue, qStack))
        {
            Assert.Equal(5, bStack.Count);
            Assert.Equal("Paste Next from Stack", bStack.Record(0).Title);
            Assert.Equal("first-item", bStack.Record(3).Title);
            var popped = core.Activate(qStack, bStack.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.PasteText, popped.Kind);
            Assert.Equal("first-item", popped.Argument);
        }

        using var offDir = new Scratch("pack16c-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig { DataDir = offDir.Path, OnEvent = offQueue.Add, Features2 = CoreFeatures2.None });
        foreach (var scope in new[] { SearchScope.Docker, SearchScope.PasteStack })
        {
            var ex = Assert.Throws<FlashException>(() => offCore.Search("", scope: scope));
            Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
        }
    }

    private static ResultBlock Block(System.Collections.Concurrent.BlockingCollection<FlashEvent> queue, ulong queryNo)
    {
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (DateTime.UtcNow < deadline)
        {
            if (queue.TryTake(out var ev, TimeSpan.FromMilliseconds(200))
                && ev is ResultsEvent r
                && r.Block.QueryNo == queryNo)
            {
                return r.Block;
            }
        }
        throw new TimeoutException($"Timed out waiting for block of query {queryNo}");
    }
}
