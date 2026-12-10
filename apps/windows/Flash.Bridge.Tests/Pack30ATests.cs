using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack30ATests
{
    [Fact]
    public void Pack30AConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK30_A, (ulong)CoreFeatures2.Pack30A);
        Assert.Equal(524288UL, (ulong)CoreFeatures2.Pack30A);
        Assert.Equal((uint)FlashScope.DuplicateFinder, (uint)SearchScope.DuplicateFinder);
        Assert.Equal((uint)FlashScope.DesktopTidy, (uint)SearchScope.DesktopTidy);
        Assert.Equal(72u, (uint)SearchScope.DuplicateFinder);
        Assert.Equal(73u, (uint)SearchScope.DesktopTidy);
        Assert.Equal((ushort)84, NativeMethods.FLASH_PLUGIN_DUPLICATE_FINDER);
        Assert.Equal((ushort)85, NativeMethods.FLASH_PLUGIN_DESKTOP_TIDY);
    }

    [Fact]
    public void DuplicateFinderAndDesktopTidyBridgeRoundtripAndGating()
    {
        using var dir = new Scratch("pack30a-bridge");
        var scanDir = Path.Combine(dir.Path, "dups");
        Directory.CreateDirectory(scanDir);
        File.WriteAllText(Path.Combine(scanDir, "alpha.txt"), "same-duplicate-bytes-for-bridge");
        File.WriteAllText(Path.Combine(scanDir, "beta.txt"), "same-duplicate-bytes-for-bridge");

        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features2 = CoreFeatures2.Pack30A,
        });

        // Passing an explicit folder path to DuplicateFinder scans that folder and returns Copy Duplicate Report.
        var qDup = core.Search(scanDir, scope: SearchScope.DuplicateFinder);
        using (var bDup = Block(queue, qDup))
        {
            Assert.True(bDup.Count >= 3);
            Assert.StartsWith("Copy Duplicate Report", bDup.Record(0).Title, StringComparison.Ordinal);
            var act = core.Activate(qDup, bDup.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, act.Kind);
            Assert.Contains("1 duplicates", act.Argument);
        }

        // DesktopTidy answers cleanly in scope when Pack30A flag is enabled.
        var qTidy = core.Search("", scope: SearchScope.DesktopTidy);
        using (var bTidy = Block(queue, qTidy))
        {
            Assert.True(bTidy.Count >= 1);
        }

        // Gated off when Pack30A flag is absent.
        using var offDir = new Scratch("pack30a-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.DuplicateFinder, SearchScope.DesktopTidy })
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
