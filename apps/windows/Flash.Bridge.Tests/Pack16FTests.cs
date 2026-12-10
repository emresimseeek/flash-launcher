using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack16FTests
{
    [Fact]
    public void Pack16FConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK16_F, (ulong)CoreFeatures2.Pack16F);
        Assert.Equal(16384UL, (ulong)CoreFeatures2.Pack16F);
        Assert.Equal((uint)FlashScope.FloatingWebDocs, (uint)SearchScope.FloatingWebDocs);
        Assert.Equal((uint)FlashScope.HyperKey, (uint)SearchScope.HyperKey);
        Assert.Equal(63u, (uint)SearchScope.FloatingWebDocs);
        Assert.Equal(64u, (uint)SearchScope.HyperKey);
        Assert.Equal((ushort)75, NativeMethods.FLASH_PLUGIN_FLOATING_WEB_DOCS);
        Assert.Equal((ushort)76, NativeMethods.FLASH_PLUGIN_HYPER_KEY);
    }

    [Fact]
    public void FloatingWebDocsAndHyperKeyRoundtripAndGating()
    {
        using var dir = new Scratch("pack16f-bridge");
        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features = CoreFeatures.WebPanel,
            Features2 = CoreFeatures2.Pack16F,
        });

        // Floating Web Docs scope is retired (ABI slot reserved).
        var retired = Assert.Throws<FlashException>(() => core.Search("", scope: SearchScope.FloatingWebDocs));
        Assert.Equal(FlashErrorKind.InvalidArgument, retired.Kind);

        // Hyper Key: bind via inline query, then toggle and execute.
        var qBind = core.Search("bind g url https://github.com GitHub", scope: SearchScope.HyperKey);
        using (var bBind = Block(queue, qBind))
        {
            Assert.True(bBind.Count >= 1);
            var bound = core.Activate(qBind, bBind.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.ShowMessage, bound.Kind);
        }

        var qHyper = core.Search("", scope: SearchScope.HyperKey);
        using (var bHyper = Block(queue, qHyper))
        {
            Assert.Equal(2, bHyper.Count);
            var toggled = core.Activate(qHyper, bHyper.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.ShowMessage, toggled.Kind);
            var ran = core.Activate(qHyper, bHyper.BlockNo, 1, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.OpenUrl, ran.Kind);
            Assert.Equal("https://github.com", ran.Argument);
        }

        // Gated off when Pack16F flag is absent.
        using var offDir = new Scratch("pack16f-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.FloatingWebDocs, SearchScope.HyperKey })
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
