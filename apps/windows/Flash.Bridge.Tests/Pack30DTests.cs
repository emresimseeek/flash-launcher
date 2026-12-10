using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack30DTests
{
    [Fact]
    public void Pack30DConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK30_D, (ulong)CoreFeatures2.Pack30D);
        Assert.Equal(33554432UL, (ulong)CoreFeatures2.Pack30D);
        Assert.Equal((uint)FlashScope.EnvDiff, (uint)SearchScope.EnvDiff);
        Assert.Equal((uint)FlashScope.HttpInspector, (uint)SearchScope.HttpInspector);
        Assert.Equal(84u, (uint)SearchScope.EnvDiff);
        Assert.Equal(85u, (uint)SearchScope.HttpInspector);
        Assert.Equal((ushort)96, NativeMethods.FLASH_PLUGIN_ENV_DIFF);
        Assert.Equal((ushort)97, NativeMethods.FLASH_PLUGIN_HTTP_INSPECTOR);
    }

    [Fact]
    public void EnvDiffAndHttpInspectorBridgeRoundtripPrivacyAndGating()
    {
        using var dir = new Scratch("pack30d-bridge");
        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features2 = CoreFeatures2.Pack30D,
        });

        const string envSecret = "BridgeTopSecretEnvVal_98765";
        var qEnv = core.Search($"API_KEY={envSecret}\\n---\\nAPI_KEY=\\nMISSING_TOKEN=", scope: SearchScope.EnvDiff);
        using (var bEnv = Block(queue, qEnv))
        {
            Assert.True(bEnv.Count >= 2);
            var stub = core.Activate(qEnv, bEnv.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, stub.Kind);
            Assert.Equal("MISSING_TOKEN=", stub.Argument);

            var report = core.Activate(qEnv, bEnv.BlockNo, 0, Pick.Alternate);
            Assert.Equal(Core.FlashActionKind.CopyText, report.Kind);
            Assert.DoesNotContain(envSecret, report.Argument, StringComparison.Ordinal);
        }

        const string bearerSecret = "BridgeBearerSecret_445566";
        var qHttp = core.Search(
            $"curl -H 'Authorization: Bearer {bearerSecret}' https://api.example.com/v1/users?q=hello%20world",
            scope: SearchScope.HttpInspector);
        using (var bHttp = Block(queue, qHttp))
        {
            Assert.True(bHttp.Count >= 3);
            var cleanUrl = core.Activate(qHttp, bHttp.BlockNo, 0, Pick.Primary);
            Assert.Equal("https://api.example.com/v1/users", cleanUrl.Argument);

            var fetch = core.Activate(qHttp, bHttp.BlockNo, 0, Pick.Alternate);
            Assert.Contains("[REDACTED]", fetch.Argument, StringComparison.Ordinal);
            Assert.DoesNotContain(bearerSecret, fetch.Argument, StringComparison.Ordinal);

            var httpReport = core.Activate(qHttp, bHttp.BlockNo, 0, Pick.Action3);
            Assert.Contains("[REDACTED]", httpReport.Argument, StringComparison.Ordinal);
            Assert.DoesNotContain(bearerSecret, httpReport.Argument, StringComparison.Ordinal);
        }

        // Gated off when Pack30D flag is absent.
        using var offDir = new Scratch("pack30d-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.EnvDiff, SearchScope.HttpInspector })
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
