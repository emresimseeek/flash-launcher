using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack36ETests
{
    [Fact]
    public void Pack36EConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK36_E, (ulong)CoreFeatures2.Pack36E);
        Assert.Equal(2097152UL, (ulong)CoreFeatures2.Pack36E);
        Assert.Equal((uint)FlashScope.AppLeftovers, (uint)SearchScope.AppLeftovers);
        Assert.Equal((uint)FlashScope.CertInspector, (uint)SearchScope.CertInspector);
        Assert.Equal(76u, (uint)SearchScope.AppLeftovers);
        Assert.Equal(77u, (uint)SearchScope.CertInspector);
        Assert.Equal((ushort)88, NativeMethods.FLASH_PLUGIN_APP_LEFTOVERS);
        Assert.Equal((ushort)89, NativeMethods.FLASH_PLUGIN_CERT_INSPECTOR);
    }

    [Fact]
    public void AppLeftoversAndCertInspectorBridgeRoundtripAndGating()
    {
        using var dir = new Scratch("pack36e-bridge");
        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features2 = CoreFeatures2.Pack36E,
        });

        var qLeft = core.Search("", scope: SearchScope.AppLeftovers);
        using (var bLeft = Block(queue, qLeft, _leftoverScanWait))
        {
            Assert.True(bLeft.Count >= 1);
            Assert.StartsWith("Copy Leftover Report", bLeft.Record(0).Title, StringComparison.Ordinal);
            var act = core.Activate(qLeft, bLeft.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, act.Kind);
            Assert.Contains("Flash App Leftover & Data Report", act.Argument);
        }

        // Private key redaction check through the FFI bridge.
        const string keyBlock = "-----BEGIN PRIVATE KEY-----\nTEST\n-----END PRIVATE KEY-----";
        var qCert = core.Search(keyBlock, scope: SearchScope.CertInspector);
        using (var bCert = Block(queue, qCert, _blockWait))
        {
            Assert.True(bCert.Count >= 1);
            Assert.Contains("Private Key Redacted", bCert.Record(0).Title, StringComparison.Ordinal);
        }

        // Gated off when Pack36E flag is absent.
        using var offDir = new Scratch("pack36e-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.AppLeftovers, SearchScope.CertInspector })
        {
            var ex = Assert.Throws<FlashException>(() => offCore.Search("", scope: scope));
            Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
        }
    }

    private static readonly TimeSpan _blockWait = TimeSpan.FromSeconds(5);

    // The leftover scope walks this machine's real LocalAppData and AppData folders, so on a busy machine with
    // many installed apps its first block can take longer than a plain search.
    private static readonly TimeSpan _leftoverScanWait = TimeSpan.FromSeconds(30);

    private static ResultBlock Block(System.Collections.Concurrent.BlockingCollection<FlashEvent> queue, ulong queryNo, TimeSpan wait)
    {
        var deadline = DateTime.UtcNow.Add(wait);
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
