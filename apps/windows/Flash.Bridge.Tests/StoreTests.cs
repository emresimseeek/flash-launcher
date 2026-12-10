using Flash.Core;
using Native = Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class StoreTests
{
    [Fact]
    public unsafe void StoreAbiNumbersAndSizesMatchNative()
    {
        Assert.Equal((ulong)CoreFeatures.Store, Native.NativeMethods.FLASH_CONFIG_FLAG_STORE);
        Assert.Equal(27u, (uint)SearchScope.Store);
        Assert.Equal(28u, (uint)SearchScope.StoreSource);
        Assert.Equal(29u, (uint)SearchScope.StorePublish);
        Assert.Equal(50u, (uint)FlashActionKind.StoreTask);
        Assert.Equal(51u, (uint)FlashActionKind.OpenStoreSource);
        Assert.Equal(52u, (uint)FlashActionKind.PublishPlugin);
        Assert.Equal(15u, (uint)Native.FlashEventKind.StoreChanged);
        Assert.Equal(16u, (uint)Native.FlashEventKind.StoreNotice);
        Assert.Equal(33u, (uint)Native.FlashListKind.StoreDetail);
        Assert.Equal(15u, (uint)PluginState.Downloading);
        Assert.Equal(16u, (uint)PluginState.Revoked);
        Assert.Equal(16u, Native.NativeMethods.FLASH_PLUGIN_FLAG_STORE);
        Assert.Equal(16, sizeof(Native.FlashStoreDetailLine));
        Assert.Equal(48, sizeof(Native.FlashStoreNoticeEvent));
        Assert.Equal(32, sizeof(Native.FlashHomeSections));
    }

    private static string MakeTempDir(string tag)
    {
        var dir = Path.Combine(Path.GetTempPath(), $"flash-cs-{tag}-{Guid.NewGuid():N}");
        Directory.CreateDirectory(dir);
        return dir;
    }

    [Fact]
    public void StoreDetailReturnsNativeEntryLines()
    {
        var dir = MakeTempDir("store-detail");
        try
        {
            using var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = _ => { }, Features = CoreFeatures.Store | CoreFeatures.Integrations });

            var lines = core.StoreDetail("store:native.projects");
            Assert.NotEmpty(lines);
            Assert.Equal(StoreLineKind.Title, lines[0].Kind);
            Assert.Equal("Editor Projects", lines[0].Text);
            Assert.Equal(StoreLineKind.Byline, lines[1].Kind);
            Assert.Equal("Built into Flash", lines[1].Text);
        }
        finally
        {
            Directory.Delete(dir, recursive: true);
        }
    }

    [Fact]
    public void StoreDetailWithoutFeatureFlagThrowsInvalidArgument()
    {
        var dir = MakeTempDir("store-no-flag");
        try
        {
            using var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = _ => { } });

            var ex = Assert.Throws<FlashException>(() => core.StoreDetail("store:native.projects"));
            Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
        }
        finally
        {
            Directory.Delete(dir, recursive: true);
        }
    }
}
