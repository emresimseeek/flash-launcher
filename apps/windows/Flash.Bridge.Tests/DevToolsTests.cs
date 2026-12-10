using System.Runtime.CompilerServices;
using Flash.Core;
using Native = Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class DevToolsTests
{
    private static readonly byte[] _testKey =
    [
        0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87,
        0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f,
        0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88,
        0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
    ];

    private static string TempDir(string name) => SettingsTests.TempDir(name);

    [Fact]
    public void FlashConfigSizeMatchesNative()
    {
        Assert.Equal(120, Unsafe.SizeOf<Native.FlashConfig>());
    }

    [Fact]
    public void ConfigKeyRequiredWithDevTools()
    {
        var ex = Assert.Throws<FlashException>(() =>
            new Core.Core(new Core.CoreConfig { DataDir = TempDir("no-key"), OnEvent = _ => { }, Features = CoreFeatures.DevTools }));
        Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);

        var exZero = Assert.Throws<FlashException>(() =>
            new Core.Core(new Core.CoreConfig { DataDir = TempDir("zero-key"), OnEvent = _ => { }, Features = CoreFeatures.DevTools, RandomKey = new byte[32] }));
        Assert.Equal(FlashErrorKind.InvalidArgument, exZero.Kind);
    }

    [Fact]
    public void ColorPickedCopiesHex()
    {
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("pick"), OnEvent = _ => { }, Features = CoreFeatures.ColorPicker });
        Assert.Equal(
            new FlashAction(FlashActionKind.CopyText, "#3b82f6"),
            core.ColorPicked(0x3B82_F6FF));
        Assert.Equal(
            new FlashAction(FlashActionKind.CopyText, "#3b82f680"),
            core.ColorPicked(0x3B82_F680));
    }

    [Fact]
    public void DevToolsNeedTheFeature()
    {
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("off"), OnEvent = _ => { } });
        var ex = Assert.Throws<FlashException>(() => core.ColorPicked(0x3B82_F6FF));
        Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);

        using var withDev = new Core.Core(new Core.CoreConfig { DataDir = TempDir("on"), OnEvent = _ => { }, Features = CoreFeatures.DevTools, RandomKey = _testKey });
        Assert.NotNull(withDev);
    }
}
