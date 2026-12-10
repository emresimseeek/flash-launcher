using System.Text.Json;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack16ATests
{
    [Fact]
    public void Pack16AConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK16_A, (ulong)CoreFeatures2.Pack16A);
        Assert.Equal(64UL, (ulong)CoreFeatures2.Pack16A);
        Assert.Equal((uint)FlashScope.FolderBrowse, (uint)SearchScope.FolderBrowse);
        Assert.Equal((uint)FlashScope.LargeFiles, (uint)SearchScope.LargeFiles);
        Assert.Equal((uint)FlashScope.GitRepos, (uint)SearchScope.GitRepos);
        Assert.Equal((uint)FlashScope.SshHosts, (uint)SearchScope.SshHosts);
        Assert.Equal((uint)FlashScope.DevTester, (uint)SearchScope.DevTester);
        Assert.Equal(51u, (uint)SearchScope.FolderBrowse);
        Assert.Equal(52u, (uint)SearchScope.LargeFiles);
        Assert.Equal(53u, (uint)SearchScope.GitRepos);
        Assert.Equal(54u, (uint)SearchScope.SshHosts);
        Assert.Equal(55u, (uint)SearchScope.DevTester);
        Assert.Equal(51, (int)FlashRecordKind.GitRepo);
        Assert.Equal(52, (int)FlashRecordKind.SshHost);
        Assert.Equal(53, (int)FlashRecordKind.DevTester);
    }

    [Fact]
    public void DevTesterAndFeatureFlagGatingRoundtrip()
    {
        using var dir = new Scratch("pack16a-bridge");
        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features2 = CoreFeatures2.Pack16A });

        var q = core.Search(@"/([a-z]+)-(\d+)/gi item-42 foo-99", scope: SearchScope.DevTester);
        using (var b = Block(queue, q))
        {
            Assert.Equal(3, b.Count);
            var r0 = b.Record(0);
            Assert.Equal((ushort)FlashRecordKind.DevTester, r0.Kind);
            Assert.Equal("2 matches found", r0.Title);
            var r1 = b.Record(1);
            Assert.Equal("item-42", r1.Title);
            Assert.Equal("copy_text:item-42", ActionString(core.Activate(q, b.BlockNo, 1, Pick.Primary)));
            var json = core.Activate(q, b.BlockNo, 0, Pick.Alternate);
            Assert.Equal(Core.FlashActionKind.CopyText, json.Kind);
            using var doc = JsonDocument.Parse(json.Argument);
            Assert.Equal(2, doc.RootElement.GetArrayLength());
        }

        using var offDir = new Scratch("pack16a-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig { DataDir = offDir.Path, OnEvent = offQueue.Add, Features2 = CoreFeatures2.None });
        foreach (var scope in new[] { SearchScope.FolderBrowse, SearchScope.LargeFiles, SearchScope.GitRepos, SearchScope.SshHosts, SearchScope.DevTester })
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

    private static string ActionString(Core.FlashAction action) => $"{action.Kind.ToString().ToLowerInvariant() switch { "copytext" => "copy_text", var other => other }}:{action.Argument}";
}
