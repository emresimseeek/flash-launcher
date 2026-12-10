using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack36FTests
{
    [Fact]
    public void Pack36FConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK36_F, (ulong)CoreFeatures2.Pack36F);
        Assert.Equal(8388608UL, (ulong)CoreFeatures2.Pack36F);
        Assert.Equal((uint)FlashScope.DirCompare, (uint)SearchScope.DirCompare);
        Assert.Equal((uint)FlashScope.GitignoreGen, (uint)SearchScope.GitignoreGen);
        Assert.Equal(80u, (uint)SearchScope.DirCompare);
        Assert.Equal(81u, (uint)SearchScope.GitignoreGen);
        Assert.Equal((ushort)92, NativeMethods.FLASH_PLUGIN_DIR_COMPARE);
        Assert.Equal((ushort)93, NativeMethods.FLASH_PLUGIN_GITIGNORE_GEN);
    }

    [Fact]
    public void DirCompareAndGitignoreGenBridgeRoundtripAndGating()
    {
        using var dir = new Scratch("pack36f-bridge");
        var left = Path.Combine(dir.Path, "left");
        var right = Path.Combine(dir.Path, "right");
        Directory.CreateDirectory(left);
        Directory.CreateDirectory(right);
        File.WriteAllText(Path.Combine(left, "same.txt"), "hello");
        File.WriteAllText(Path.Combine(right, "same.txt"), "hello");
        File.WriteAllText(Path.Combine(left, "diff.txt"), "AAAA");
        File.WriteAllText(Path.Combine(right, "diff.txt"), "BBBB");

        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = Path.Combine(dir.Path, "data"),
            OnEvent = queue.Add,
            Features2 = CoreFeatures2.Pack36F,
        });

        var qDiff = core.Search($"{left} | {right}", scope: SearchScope.DirCompare);
        using (var bDiff = Block(queue, qDiff))
        {
            Assert.True(bDiff.Count >= 3);
            var reportAct = core.Activate(qDiff, bDiff.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, reportAct.Kind);
            Assert.Contains("Flash Folder Diff Report", reportAct.Argument);
            Assert.Contains("[Modified] diff.txt", reportAct.Argument);
            Assert.Contains("[Identical] same.txt", reportAct.Argument);
        }

        var qGi = core.Search("rust macos vscode", scope: SearchScope.GitignoreGen);
        using (var bGi = Block(queue, qGi))
        {
            Assert.True(bGi.Count >= 4);
            var copyGi = core.Activate(qGi, bGi.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, copyGi.Kind);
            Assert.Contains("target/", copyGi.Argument);
            Assert.Contains(".DS_Store", copyGi.Argument);
            Assert.Contains("!.vscode/settings.json", copyGi.Argument);
        }

        var qCheck = core.Search("rust macos check target/debug/app", scope: SearchScope.GitignoreGen);
        using (var bCheck = Block(queue, qCheck))
        {
            Assert.Equal(2, bCheck.Count);
            var summaryAct = core.Activate(qCheck, bCheck.BlockNo, 0, Pick.Alternate);
            Assert.Equal(Core.FlashActionKind.CopyText, summaryAct.Kind);
            Assert.Contains("IGNORED", summaryAct.Argument);
        }

        // Gated off when Pack36F flag is absent.
        using var offDir = new Scratch("pack36f-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.DirCompare, SearchScope.GitignoreGen })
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
