using System.Collections.Concurrent;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class LookupsTests
{
    [Fact]
    public unsafe void LookupAnswerStructSizeMatchesAbi()
    {
        Assert.Equal(96, sizeof(FlashLookupAnswer));
        Assert.Equal((ulong)CoreFeatures.Lookups, NativeMethods.FLASH_CONFIG_FLAG_LOOKUPS);
    }

    [Fact]
    public void RetiredLookupExportsAreSafeNoOpsAndScopesAreRejected()
    {
        using var dir = new Scratch("lookups-retired");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features = CoreFeatures.Lookups });

        core.LookupAnswer(new LookupAnswer(
            LookupKind.Translate,
            LookupStatus.Ok,
            "hello world",
            "merhaba dünya",
            "",
            "English",
            "Turkish"));
        core.ClearLookups();

        var translateEx = Assert.Throws<FlashException>(() => core.Search("hello", scope: SearchScope.Translate));
        Assert.Equal(FlashErrorKind.InvalidArgument, translateEx.Kind);
        var defineEx = Assert.Throws<FlashException>(() => core.Search("serendipity", scope: SearchScope.Define));
        Assert.Equal(FlashErrorKind.InvalidArgument, defineEx.Kind);
    }
}
