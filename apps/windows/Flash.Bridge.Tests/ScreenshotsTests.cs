using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class ScreenshotsTests
{
    private static readonly byte[] _pngPrefix =
    [
        0x89, (byte)'P', (byte)'N', (byte)'G', (byte)'\r', (byte)'\n', 0x1A, (byte)'\n',
        0x00, 0x00, 0x00, 0x0D, (byte)'I', (byte)'H', (byte)'D', (byte)'R',
    ];

    [Fact]
    public void ScreenshotConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG_SCREENSHOTS, (ulong)CoreFeatures.Screenshots);
        Assert.Equal(1UL << 58, (ulong)CoreFeatures.Screenshots);
        Assert.Equal((uint)FlashScope.Screenshots, (uint)SearchScope.Screenshots);
        Assert.Equal(39u, (uint)SearchScope.Screenshots);
        Assert.Equal(42, (int)FlashRecordKind.Screenshot);
        Assert.Equal(50, (int)NativeMethods.FLASH_PLUGIN_SCREENSHOTS);
        Assert.Equal(61, (int)Flash.Core.FlashActionKind.PasteImage);
        Assert.Equal(62, (int)Flash.Core.FlashActionKind.LatestScreenshot);
        Assert.Equal(61, (int)Flash.Core.Native.FlashActionKind.PasteImage);
        Assert.Equal(62, (int)Flash.Core.Native.FlashActionKind.LatestScreenshot);
    }

    [Fact]
    public void SetScreenshotsAndLatestRoundTripAndValidate()
    {
        var dir = Scratch.HeldDirectory("screenshots-bridge");
        var shotPath = Path.Combine(dir, "shot.png");
        File.WriteAllBytes(shotPath, _pngPrefix);

        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = _ => { }, Features = CoreFeatures.Screenshots });
        core.SetScreenshots(Array.Empty<ScreenshotRecord>());
        core.SetScreenshots([new ScreenshotRecord(1_000, (ulong)_pngPrefix.Length, shotPath)]);

        var action = core.ScreenshotsLatest(
            [new ScreenshotRecord(2_000, (ulong)_pngPrefix.Length, shotPath)],
            "paste");
        Assert.Equal(Flash.Core.FlashActionKind.PasteImage, action.Kind);
        Assert.Equal($"png\n{shotPath}", action.Argument);

        Assert.Throws<FlashException>(() =>
            core.SetScreenshots([new ScreenshotRecord(-1, 16, shotPath)]));
        Assert.Throws<FlashException>(() =>
            core.ScreenshotsLatest(Array.Empty<ScreenshotRecord>(), "paste"));
    }
}
