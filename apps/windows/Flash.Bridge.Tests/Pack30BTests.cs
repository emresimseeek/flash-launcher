using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack30BTests
{
    [Fact]
    public void Pack30BConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK30_B, (ulong)CoreFeatures2.Pack30B);
        Assert.Equal(4194304UL, (ulong)CoreFeatures2.Pack30B);
        Assert.Equal((uint)FlashScope.FolderTemplates, (uint)SearchScope.FolderTemplates);
        Assert.Equal((uint)FlashScope.PasswordAudit, (uint)SearchScope.PasswordAudit);
        Assert.Equal(78u, (uint)SearchScope.FolderTemplates);
        Assert.Equal(79u, (uint)SearchScope.PasswordAudit);
        Assert.Equal((ushort)90, NativeMethods.FLASH_PLUGIN_FOLDER_TEMPLATES);
        Assert.Equal((ushort)91, NativeMethods.FLASH_PLUGIN_PASSWORD_AUDIT);
    }

    [Fact]
    public void FolderTemplatesAndPasswordAuditBridgeRoundtripAndGating()
    {
        using var dir = new Scratch("pack30b-bridge");
        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features2 = CoreFeatures2.Pack30B,
        });

        var qTpl = core.Search("", scope: SearchScope.FolderTemplates);
        using (var bTpl = Block(queue, qTpl))
        {
            Assert.True(bTpl.Count >= 5);
            var previewAct = core.Activate(qTpl, bTpl.BlockNo, 0, Pick.Alternate);
            Assert.Equal(Core.FlashActionKind.CopyText, previewAct.Kind);
            Assert.Contains("Flash Project Scaffold Preview", previewAct.Argument);
        }

        const string rawSecret = "BridgeSecret!9876#XyZ";
        var qAudit = core.Search(rawSecret, scope: SearchScope.PasswordAudit);
        using (var bAudit = Block(queue, qAudit))
        {
            Assert.True(bAudit.Count >= 2);
            var summaryAct = core.Activate(qAudit, bAudit.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, summaryAct.Kind);
            Assert.Contains("Flash Offline Password Audit", summaryAct.Argument);
            Assert.DoesNotContain(rawSecret, summaryAct.Argument, StringComparison.Ordinal);
        }

        // Gated off when Pack30B flag is absent.
        using var offDir = new Scratch("pack30b-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.FolderTemplates, SearchScope.PasswordAudit })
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
