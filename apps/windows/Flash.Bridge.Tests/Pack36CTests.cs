using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack36CTests
{
    [Fact]
    public void Pack36CConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK36_C, (ulong)CoreFeatures2.Pack36C);
        Assert.Equal(262144UL, (ulong)CoreFeatures2.Pack36C);
        Assert.Equal((uint)FlashScope.HostsProfiles, (uint)SearchScope.HostsProfiles);
        Assert.Equal((uint)FlashScope.EnvManager, (uint)SearchScope.EnvManager);
        Assert.Equal(70u, (uint)SearchScope.HostsProfiles);
        Assert.Equal(71u, (uint)SearchScope.EnvManager);
        Assert.Equal((ushort)82, NativeMethods.FLASH_PLUGIN_HOSTS_PROFILES);
        Assert.Equal((ushort)83, NativeMethods.FLASH_PLUGIN_ENV_MANAGER);
    }

    [Fact]
    public void HostsProfilesAndEnvManagerBridgeRoundtripAndGating()
    {
        using var dir = new Scratch("pack36c-bridge");
        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features2 = CoreFeatures2.Pack36C,
        });

        // HostsProfiles lists starter profiles and returns CopyText for Copy Hosts Block.
        var qHosts = core.Search("Local Dev", scope: SearchScope.HostsProfiles);
        using (var bHosts = Block(queue, qHosts))
        {
            Assert.True(bHosts.Count >= 1);
            Assert.Contains("Local Dev", bHosts.Record(0).Title);
            var act = core.Activate(qHosts, bHosts.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, act.Kind);
            Assert.Contains("app.local", act.Argument);
        }

        // EnvManager lists Copy Clean Deduplicated PATH at row 0.
        var qEnv = core.Search("Copy Clean Deduplicated PATH", scope: SearchScope.EnvManager);
        using (var bEnv = Block(queue, qEnv))
        {
            Assert.True(bEnv.Count >= 1);
            Assert.Equal("Copy Clean Deduplicated PATH", bEnv.Record(0).Title);
            var act = core.Activate(qEnv, bEnv.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, act.Kind);
        }

        // Gated off when Pack36C flag is absent.
        using var offDir = new Scratch("pack36c-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.HostsProfiles, SearchScope.EnvManager })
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
