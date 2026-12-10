using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack30CTests
{
    [Fact]
    public void Pack30CConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK30_C, (ulong)CoreFeatures2.Pack30C);
        Assert.Equal(16777216UL, (ulong)CoreFeatures2.Pack30C);
        Assert.Equal((uint)FlashScope.MarkdownTools, (uint)SearchScope.MarkdownTools);
        Assert.Equal((uint)FlashScope.SubnetCalc, (uint)SearchScope.SubnetCalc);
        Assert.Equal(82u, (uint)SearchScope.MarkdownTools);
        Assert.Equal(83u, (uint)SearchScope.SubnetCalc);
        Assert.Equal((ushort)94, NativeMethods.FLASH_PLUGIN_MARKDOWN_TOOLS);
        Assert.Equal((ushort)95, NativeMethods.FLASH_PLUGIN_SUBNET_CALC);
    }

    [Fact]
    public void MarkdownToolsAndSubnetCalcBridgeRoundtripAndGating()
    {
        using var dir = new Scratch("pack30c-bridge");
        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features2 = CoreFeatures2.Pack30C,
        });

        var qMd = core.Search("table: Name,Score\\nAlice,98\\nBob,87", scope: SearchScope.MarkdownTools);
        using (var bMd = Block(queue, qMd))
        {
            Assert.True(bMd.Count >= 3);
            var copyMd = core.Activate(qMd, bMd.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, copyMd.Kind);
            Assert.Contains("---:", copyMd.Argument);
            Assert.Contains("Alice", copyMd.Argument);
        }

        var qSub = core.Search("192.168.1.42/24", scope: SearchScope.SubnetCalc);
        using (var bSub = Block(queue, qSub))
        {
            Assert.Equal(3, bSub.Count);
            var reportAct = core.Activate(qSub, bSub.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, reportAct.Kind);
            Assert.Contains("192.168.1.0/24", reportAct.Argument);

            var rangeAct = core.Activate(qSub, bSub.BlockNo, 0, Pick.Alternate);
            Assert.Equal("192.168.1.1 - 192.168.1.254", rangeAct.Argument);

            var cidrAct = core.Activate(qSub, bSub.BlockNo, 0, Pick.Action3);
            Assert.Equal("192.168.1.0/24", cidrAct.Argument);
        }

        // Gated off when Pack30C flag is absent.
        using var offDir = new Scratch("pack30c-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.MarkdownTools, SearchScope.SubnetCalc })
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
