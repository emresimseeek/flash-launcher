using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack16DTests
{
    [Fact]
    public void Pack16DConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK16_D, (ulong)CoreFeatures2.Pack16D);
        Assert.Equal(4096UL, (ulong)CoreFeatures2.Pack16D);
        Assert.Equal((uint)FlashScope.Workspaces, (uint)SearchScope.Workspaces);
        Assert.Equal(60u, (uint)SearchScope.Workspaces);
        Assert.Equal(72, NativeMethods.FLASH_PLUGIN_WORKSPACES);
    }

    [Fact]
    public void WorkspacesCreateExportDuplicateDeleteAndFlagGatingRoundtrip()
    {
        using var dir = new Scratch("pack16d-bridge");
        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features2 = CoreFeatures2.Pack16D,
        });

        var qCreate = core.Search("new Focus | https://example.com | layout:Coding | awake", scope: SearchScope.Workspaces);
        using (var bCreate = Block(queue, qCreate))
        {
            Assert.True(bCreate.Count >= 1);
            Assert.Equal("Create Workspace 'Focus'", bCreate.Record(0).Title);
            var created = core.Activate(qCreate, bCreate.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.ShowMessage, created.Kind);
            Assert.Contains("Focus", created.Argument, StringComparison.Ordinal);
        }

        var qList = core.Search("", scope: SearchScope.Workspaces);
        using (var bList = Block(queue, qList))
        {
            Assert.Equal(1, bList.Count);
            Assert.Equal("Focus", bList.Record(0).Title);

            var exported = core.Activate(qList, bList.BlockNo, 0, Pick.Alternate);
            Assert.Equal(Core.FlashActionKind.CopyText, exported.Kind);
            Assert.Contains("https://example.com", exported.Argument, StringComparison.Ordinal);

            var dup = core.Activate(qList, bList.BlockNo, 0, Pick.Action3);
            Assert.Equal(Core.FlashActionKind.ShowMessage, dup.Kind);
            Assert.Contains("Focus Copy", dup.Argument, StringComparison.Ordinal);
        }

        var qDel = core.Search("Focus Copy", scope: SearchScope.Workspaces);
        using (var bDel = Block(queue, qDel))
        {
            Assert.True(bDel.Count >= 1);
            var deleted = core.Activate(qDel, bDel.BlockNo, 0, Pick.Action4);
            Assert.Equal(Core.FlashActionKind.ShowMessage, deleted.Kind);
            Assert.Contains("Deleted workspace", deleted.Argument, StringComparison.Ordinal);
        }

        using var offDir = new Scratch("pack16d-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        var ex = Assert.Throws<FlashException>(() => offCore.Search("", scope: SearchScope.Workspaces));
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
