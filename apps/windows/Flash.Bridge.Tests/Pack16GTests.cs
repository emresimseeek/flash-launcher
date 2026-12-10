using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack16GTests
{
    [Fact]
    public void Pack16GConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK16_G, (ulong)CoreFeatures2.Pack16G);
        Assert.Equal(32768UL, (ulong)CoreFeatures2.Pack16G);
        Assert.Equal((uint)FlashScope.ImageTools, (uint)SearchScope.ImageTools);
        Assert.Equal(65u, (uint)SearchScope.ImageTools);
        Assert.Equal(77, NativeMethods.FLASH_PLUGIN_IMAGE_TOOLS);
    }

    [Fact]
    public void ImageToolsScopeAndFlagGatingRoundtrip()
    {
        using var dir = new Scratch("pack16g-bridge");
        var imgPath = Path.Combine(dir.Path, "sample.png");
        File.WriteAllText(imgPath, "png");

        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features = CoreFeatures.FileSelection,
            Features2 = CoreFeatures2.Pack16G,
        });

        core.SetFileSelection([new FileSelectionRecord(imgPath, FileSelectionFlags.None)]);
        var q = core.Search("resize 1200", scope: SearchScope.ImageTools);
        using (var block = Block(queue, q))
        {
            Assert.Equal(1, block.Count);
            Assert.Equal("Resize to 1200px wide", block.Record(0).Title);
            var act = core.Activate(q, block.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.RunProgram, act.Kind);
            Assert.StartsWith("image_tools:", act.Argument, StringComparison.Ordinal);
            Assert.Contains("sample_1200w.png", act.Argument, StringComparison.Ordinal);
        }

        using var offDir = new Scratch("pack16g-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        var ex = Assert.Throws<FlashException>(() => offCore.Search("", scope: SearchScope.ImageTools));
        Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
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
