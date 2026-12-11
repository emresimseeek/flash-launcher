using Flash.Core;
using Native = Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class FallbacksTests
{
    private const ushort FallbacksPlugin = 8;

    private static Core.Core NewCore(string name, CoreEvents events, bool fallbacks)
    {
        var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir(name), OnEvent = events.Add, DecimalSeparator = DecimalSeparator.Dot, Fallbacks = fallbacks });
        core.AppsSync(CommandsTests.SixApps);
        return core;
    }

    [Fact]
    public unsafe void TheNewStructsHaveTheirBridgeSizes()
    {
        Assert.Equal(120, sizeof(Native.FlashConfig));
        Assert.Equal(16, sizeof(Native.FlashHomeRequest));
        Assert.Equal(36, sizeof(Native.FlashHomeSections));
        Assert.Equal(20, sizeof(Native.FlashBlockSections));
        Assert.Equal(24, sizeof(Native.FlashFallbackRecord));
        Assert.Equal(13u, (uint)FlashActionKind.SearchList);
        Assert.Equal(11u, (uint)Native.FlashListKind.Fallbacks);
        Assert.Equal(1UL, Native.NativeMethods.FLASH_CONFIG_FLAG_FALLBACKS);
        Assert.Equal(2UL, Native.NativeMethods.FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES);
        Assert.Equal(0u, (uint)FallbackEdit.Move);
        Assert.Equal(1u, (uint)FallbackEdit.Remove);
        Assert.Equal(2u, (uint)FallbackEdit.Add);
    }

    [Fact]
    public void FallbacksEndARootList()
    {
        using var events = new CoreEvents();
        using var core = NewCore("fallbacks-end", events, fallbacks: true);
        var (shown, rows) = CommandsTests.Rows(core, events, "zq");
        Assert.Equal(["Search Files", "Clipboard History"], rows.Select(r => r.Title));
        Assert.All(rows, r => Assert.Equal(FallbacksPlugin, r.Plugin));
        Assert.Equal(new FlashAction(FlashActionKind.SearchList, "files\nzq"), core.Activate(shown.QueryNo, shown.BlockNo, 0));
        Assert.Equal(new FlashAction(FlashActionKind.SearchList, "clipboard\nzq"), core.Activate(shown.QueryNo, shown.BlockNo, 1));
    }

    [Fact]
    public void BlockSectionsCountTheParts()
    {
        using var events = new CoreEvents();
        using var core = NewCore("fallbacks-parts", events, fallbacks: true);
        var (shown, _) = CommandsTests.Rows(core, events, "zq");
        Assert.Equal(new BlockSections(0, 0, 2), core.BlockSections(shown.QueryNo, shown.BlockNo));
        CommandsTests.Rows(core, events, "zqx");
        var stale = Assert.Throws<FlashException>(() => core.BlockSections(shown.QueryNo, shown.BlockNo));
        Assert.Equal(FlashErrorKind.NotFound, stale.Kind);
    }

    [Fact]
    public void HomeCommandsNeedFillRows()
    {
        using var events = new CoreEvents();
        using var core = NewCore("fallbacks-fill", events, fallbacks: false);
        var (plain, sections) = core.Home();
        plain.Dispose();
        Assert.Equal(new HomeSections(1, 0, 0), sections);
        var (block, filled) = core.Home(fillRows: 8);
        using (block)
        {
            Assert.Equal(new HomeSections(1, 0, 0, 7), filled);
            Assert.Equal(8, block.Count);
        }
    }

    [Fact]
    public void ConfigWithoutFlagsHasNoFallbacks()
    {
        using var events = new CoreEvents();
        using var core = NewCore("fallbacks-off", events, fallbacks: false);
        var (shown, rows) = CommandsTests.Rows(core, events, "zq");
        Assert.Empty(rows);
        Assert.Equal(new BlockSections(0, 0, 0), core.BlockSections(shown.QueryNo, shown.BlockNo));
        Assert.Equal(["commands:files.search", "commands:clipboard.history"], core.FallbackList().Select(f => f.ItemKey));
    }

    [Fact]
    public void EditsMoveRemoveAndAddBackAnEntry()
    {
        using var events = new CoreEvents();
        using var core = NewCore("fallbacks-edit", events, fallbacks: false);
        var web = $"quicklinks:{core.AddQuicklink("Web", "https://web.test/?q={query}")}";
        IEnumerable<string> Shown() => core.FallbackList().Where(f => !f.Hidden).Select(f => f.ItemKey);
        core.EditFallback(web, FallbackEdit.Move, 0);
        Assert.Equal($"[\"{web}\"]", core.GetSetting("fallbacks.order"));
        Assert.Equal([web, "commands:files.search", "commands:clipboard.history"], Shown());
        core.EditFallback("commands:files.search", FallbackEdit.Remove);
        Assert.Equal("[\"commands:files.search\"]", core.GetSetting("fallbacks.hidden"));
        Assert.Equal([web, "commands:clipboard.history"], Shown());
        core.EditFallback("commands:files.search", FallbackEdit.Add);
        core.EditFallback(web, FallbackEdit.Move);
        Assert.Equal("[]", core.GetSetting("fallbacks.order"));
        Assert.Equal(["commands:files.search", "commands:clipboard.history", web], Shown());
        var unknown = Assert.Throws<FlashException>(() => core.EditFallback("quicklinks:999", FallbackEdit.Add));
        Assert.Equal(FlashErrorKind.NotFound, unknown.Kind);
        var malformed = Assert.Throws<FlashException>(() => core.EditFallback("apps:x", FallbackEdit.Remove));
        Assert.Equal(FlashErrorKind.InvalidArgument, malformed.Kind);
    }
}
