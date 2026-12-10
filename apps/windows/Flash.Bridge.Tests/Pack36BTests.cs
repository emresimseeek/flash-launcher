using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack36BTests
{
    [Fact]
    public void Pack36BConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK36_B, (ulong)CoreFeatures2.Pack36B);
        Assert.Equal(131072UL, (ulong)CoreFeatures2.Pack36B);
        Assert.Equal((uint)FlashScope.FolderRules, (uint)SearchScope.FolderRules);
        Assert.Equal((uint)FlashScope.LanDrop, (uint)SearchScope.LanDrop);
        Assert.Equal(68u, (uint)SearchScope.FolderRules);
        Assert.Equal(69u, (uint)SearchScope.LanDrop);
        Assert.Equal((ushort)80, NativeMethods.FLASH_PLUGIN_FOLDER_RULES);
        Assert.Equal((ushort)81, NativeMethods.FLASH_PLUGIN_LAN_DROP);
    }

    [Fact]
    public void FolderRulesAndLanDropBridgeRoundtripAndGating()
    {
        using var dir = new Scratch("pack36b-bridge");
        var samplePath = Path.Combine(dir.Path, "drop.txt");
        File.WriteAllText(samplePath, "lan-drop-bridge");

        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features = CoreFeatures.QrCodes,
            Features2 = CoreFeatures2.Pack36B,
        });

        // Folder Rules empty state shows Run Folder Rules (0 planned).
        var qRules = core.Search("", scope: SearchScope.FolderRules);
        using (var bRules = Block(queue, qRules))
        {
            Assert.Equal(1, bRules.Count);
            Assert.Contains("Run Folder Rules", bRules.Record(0).Title);
        }

        // LAN Drop: start share, verify active URL & QR action, then stop cleanly.
        var qStart = core.Search(samplePath, scope: SearchScope.LanDrop);
        using (var bStart = Block(queue, qStart))
        {
            Assert.Equal(1, bStart.Count);
            var msg = core.Activate(qStart, bStart.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.ShowMessage, msg.Kind);
            Assert.Contains("PIN ", msg.Argument);
        }

        var qActive = core.Search("", scope: SearchScope.LanDrop);
        using (var bActive = Block(queue, qActive))
        {
            Assert.Equal(3, bActive.Count);
            var copy = core.Activate(qActive, bActive.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, copy.Kind);
            Assert.StartsWith("http://127.0.0.1:", copy.Argument);
            var qr = core.Activate(qActive, bActive.BlockNo, 1, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.ShowQrCode, qr.Kind);
            var stop = core.Activate(qActive, bActive.BlockNo, 2, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.ShowMessage, stop.Kind);
        }

        // Gated off when Pack36B flag is absent.
        using var offDir = new Scratch("pack36b-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.FolderRules, SearchScope.LanDrop })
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
