using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack16BTests
{
    [Fact]
    public void Pack16BConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK16_B, (ulong)CoreFeatures2.Pack16B);
        Assert.Equal(1024UL, (ulong)CoreFeatures2.Pack16B);
        Assert.Equal((uint)FlashScope.FileBuffer, (uint)SearchScope.FileBuffer);
        Assert.Equal((uint)FlashScope.BatchRename, (uint)SearchScope.BatchRename);
        Assert.Equal(56u, (uint)SearchScope.FileBuffer);
        Assert.Equal(57u, (uint)SearchScope.BatchRename);
        Assert.Equal(68, NativeMethods.FLASH_PLUGIN_FILE_BUFFER);
        Assert.Equal(69, NativeMethods.FLASH_PLUGIN_BATCH_RENAME);
    }

    [Fact]
    public void FileBufferBatchRenameAndFlagGatingRoundtrip()
    {
        using var dir = new Scratch("pack16b-bridge");
        var workDir = Path.Combine(dir.Path, "work");
        Directory.CreateDirectory(workDir);
        var f1 = Path.Combine(workDir, "alpha.txt");
        var f2 = Path.Combine(workDir, "beta.txt");
        File.WriteAllText(f1, "a");
        File.WriteAllText(f2, "b");

        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features = CoreFeatures.FileSelection,
            Features2 = CoreFeatures2.Pack16B,
        });

        core.SetFileSelection([
            new FileSelectionRecord(f1, FileSelectionFlags.None),
            new FileSelectionRecord(f2, FileSelectionFlags.None),
        ]);
        var qSel = core.Search("", scope: SearchScope.FileSelection);
        using (var bSel = Block(queue, qSel))
        {
            Assert.True(bSel.Count >= 1);
            var addRes = core.Activate(qSel, bSel.BlockNo, 0, Pick.Action4);
            Assert.Equal(Core.FlashActionKind.ShowMessage, addRes.Kind);
            Assert.Equal("Added 2 to File Buffer (2 total)", addRes.Argument);
        }

        var qRen = core.Search("{name}_{n:02}.{ext}", scope: SearchScope.BatchRename);
        using (var bRen = Block(queue, qRen))
        {
            Assert.Equal(3, bRen.Count);
            Assert.Equal("Apply Batch Rename (2 files)", bRen.Record(0).Title);
            var applied = core.Activate(qRen, bRen.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.ShowMessage, applied.Kind);
            Assert.Equal("Renamed 2 files", applied.Argument);
        }

        Assert.True(File.Exists(Path.Combine(workDir, "alpha_01.txt")));
        Assert.True(File.Exists(Path.Combine(workDir, "beta_02.txt")));

        var qUndo = core.Search("undo", scope: SearchScope.BatchRename);
        using (var bUndo = Block(queue, qUndo))
        {
            Assert.Equal(1, bUndo.Count);
            var undone = core.Activate(qUndo, bUndo.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.ShowMessage, undone.Kind);
            Assert.Equal("Undid last batch rename (2 files)", undone.Argument);
        }

        Assert.True(File.Exists(f1));
        Assert.True(File.Exists(f2));

        using var offDir = new Scratch("pack16b-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.FileBuffer, SearchScope.BatchRename })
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
