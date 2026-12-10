using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack36ATests
{
    [Fact]
    public void Pack36AConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK36_A, (ulong)CoreFeatures2.Pack36A);
        Assert.Equal(65536UL, (ulong)CoreFeatures2.Pack36A);
        Assert.Equal((uint)FlashScope.DiskCacheHunter, (uint)SearchScope.DiskCacheHunter);
        Assert.Equal((uint)FlashScope.FileHash, (uint)SearchScope.FileHash);
        Assert.Equal(66u, (uint)SearchScope.DiskCacheHunter);
        Assert.Equal(67u, (uint)SearchScope.FileHash);
        Assert.Equal((ushort)78, NativeMethods.FLASH_PLUGIN_DISK_CACHE_HUNTER);
        Assert.Equal((ushort)79, NativeMethods.FLASH_PLUGIN_FILE_HASH);
    }

    [Fact]
    public void FileHashAndGatingRoundtrip()
    {
        using var dir = new Scratch("pack36a-bridge");
        var samplePath = Path.Combine(dir.Path, "sample.txt");
        File.WriteAllText(samplePath, "flash-pack36");

        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features2 = CoreFeatures2.Pack36A,
        });

        var qHash = core.Search($"\"{samplePath}\"", scope: SearchScope.FileHash);
        using (var bHash = Block(queue, qHash))
        {
            Assert.Equal(2, bHash.Count);
            Assert.Contains("SHA-256", bHash.Record(0).Title);
            Assert.Contains("BLAKE3", bHash.Record(1).Title);
            var shaHex = bHash.Record(0).Subtitle;
            Assert.Equal(64, shaHex.Length);

            var copied = core.Activate(qHash, bHash.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, copied.Kind);
            Assert.Equal(shaHex, copied.Argument);
        }

        // Gated off when Pack36A flag is absent.
        using var offDir = new Scratch("pack36a-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.DiskCacheHunter, SearchScope.FileHash })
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
