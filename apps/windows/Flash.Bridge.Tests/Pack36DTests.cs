using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack36DTests
{
    [Fact]
    public void Pack36DConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK36_D, (ulong)CoreFeatures2.Pack36D);
        Assert.Equal(1048576UL, (ulong)CoreFeatures2.Pack36D);
        Assert.Equal((uint)FlashScope.StartupServices, (uint)SearchScope.StartupServices);
        Assert.Equal((uint)FlashScope.ArchiveInspector, (uint)SearchScope.ArchiveInspector);
        Assert.Equal(74u, (uint)SearchScope.StartupServices);
        Assert.Equal(75u, (uint)SearchScope.ArchiveInspector);
        Assert.Equal((ushort)86, NativeMethods.FLASH_PLUGIN_STARTUP_SERVICES);
        Assert.Equal((ushort)87, NativeMethods.FLASH_PLUGIN_ARCHIVE_INSPECTOR);
    }

    [Fact]
    public void StartupServicesAndArchiveInspectorBridgeRoundtripAndGating()
    {
        using var dir = new Scratch("pack36d-bridge");
        var tarPath = Path.Combine(dir.Path, "demo.tar");
        File.WriteAllBytes(tarPath, BuildSimpleUstar("readme.txt", "hello from bridge"u8.ToArray()));

        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features2 = CoreFeatures2.Pack36D,
        });

        var qStartup = core.Search("", scope: SearchScope.StartupServices);
        using (var bStartup = Block(queue, qStartup))
        {
            Assert.True(bStartup.Count >= 1);
            Assert.StartsWith("Copy Startup Report", bStartup.Record(0).Title, StringComparison.Ordinal);
            var act = core.Activate(qStartup, bStartup.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, act.Kind);
            Assert.Contains("Flash Startup & Background Services Report", act.Argument);
        }

        var qArchive = core.Search(tarPath, scope: SearchScope.ArchiveInspector);
        using (var bArchive = Block(queue, qArchive))
        {
            Assert.True(bArchive.Count >= 3);
            var manifestAct = core.Activate(qArchive, bArchive.BlockNo, 1, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyText, manifestAct.Kind);
            Assert.Contains("readme.txt", manifestAct.Argument);

            var extractAct = core.Activate(qArchive, bArchive.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.ShowMessage, extractAct.Kind);
            Assert.Contains("Extracted 1 files", extractAct.Argument);
        }

        // Gated off when Pack36D flag is absent.
        using var offDir = new Scratch("pack36d-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.StartupServices, SearchScope.ArchiveInspector })
        {
            var ex = Assert.Throws<FlashException>(() => offCore.Search("", scope: scope));
            Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
        }
    }

    private static byte[] BuildSimpleUstar(string name, byte[] payload)
    {
        var header = new byte[512];
        var nameBytes = System.Text.Encoding.ASCII.GetBytes(name);
        Array.Copy(nameBytes, header, Math.Min(nameBytes.Length, 100));
        WriteAscii(header, 100, "0000644\0");
        WriteAscii(header, 108, "0000000\0");
        WriteAscii(header, 116, "0000000\0");
        WriteAscii(header, 124, Convert.ToString(payload.Length, 8).PadLeft(11, '0') + "\0");
        WriteAscii(header, 136, "00000000000\0");
        WriteAscii(header, 148, "        ");
        header[156] = (byte)'0';
        WriteAscii(header, 257, "ustar\0");
        WriteAscii(header, 263, "00");

        var sum = 0;
        for (var i = 0; i < 512; i++)
        {
            sum += header[i];
        }
        WriteAscii(header, 148, Convert.ToString(sum, 8).PadLeft(6, '0') + "\0 ");

        var pad = (512 - (payload.Length % 512)) % 512;
        var result = new byte[512 + payload.Length + pad + 1024];
        Array.Copy(header, 0, result, 0, 512);
        Array.Copy(payload, 0, result, 512, payload.Length);
        return result;
    }

    private static void WriteAscii(byte[] dst, int offset, string text)
    {
        var bytes = System.Text.Encoding.ASCII.GetBytes(text);
        Array.Copy(bytes, 0, dst, offset, bytes.Length);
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
