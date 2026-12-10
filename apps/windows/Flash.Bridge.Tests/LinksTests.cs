using Flash.Core;
using Native = Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class LinksTests
{
    [Fact]
    public unsafe void LinkRecordSizeAndConstantsMatchAbi()
    {
        Assert.Equal(24, sizeof(Native.FlashLinkRecord));
        Assert.Equal(Native.NativeMethods.FLASH_CONFIG_FLAG_LINK_ENTRIES, (ulong)CoreFeatures.LinkEntries);
        Assert.Equal(39u, (uint)RowActionKind.CopyLink);
    }

    [Fact]
    public void ParseLinkFormatAndItemBlockActivate()
    {
        using var dir = new Scratch("links");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = dir.Path, OnEvent = _ => { }, Features = CoreFeatures.LinkEntries });

        var link = core.LinkFor("commands:system.lock");
        Assert.Equal("flash://item/commands%3Asystem.lock", link);

        var parsed = core.ParseLink(link);
        Assert.Equal(new FlashLink(FlashLinkKind.Item, SearchScope.Root, "", "commands:system.lock"), parsed);

        var search = core.ParseLink("flash://search?text=budget&scope=files");
        Assert.Equal(new FlashLink(FlashLinkKind.Search, SearchScope.Files, "budget", ""), search);

        using var block = core.LinkItemBlock("commands:system.lock");
        Assert.Equal(1, block.Count);
        var actions = core.RowActions(block.QueryNo, block.BlockNo, 0);
        Assert.Contains(actions, a => a.Kind == RowActionKind.CopyLink);

        var action = core.Activate(block.QueryNo, block.BlockNo, 0, Pick.Primary);
        Assert.Equal(FlashActionKind.System, action.Kind);
        Assert.Equal("lock", action.Argument);
    }
}
