using Flash.Core;
using Native = Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class HomeTests
{
    private const string Safari = "apps:com.apple.Safari";
    private const string Slack = "apps:com.tinyspeck.slackmacgap";

    [Fact]
    public unsafe void TheNewStructsHaveTheirBridgeSizes()
    {
        Assert.Equal(8, sizeof(Native.FlashPinRecord));
        Assert.Equal(16, sizeof(Native.FlashHomeRequest));
        Assert.Equal(36, sizeof(Native.FlashHomeSections));
        // The first version stays the smallest buffer a caller may pass.
        Assert.Equal(16u, Native.NativeMethods.FLASH_HOME_SECTIONS_V1_SIZE);
        Assert.Equal(1u, Native.NativeMethods.FLASH_HOME_FLAG_WHATS_NEW);
        Assert.Equal(2u, Native.NativeMethods.FLASH_HOME_FLAG_RECENT);
        Assert.Equal(11u, (uint)FlashActionKind.FlashCommand);
        Assert.Equal(6u, (uint)Native.FlashListKind.Pins);
    }

    [Fact]
    public void AColdStartShowsTheSettingsRowWhichRunsAFlashCommand()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("home-cold", events);
        var (block, sections) = core.Home();
        using (block)
        {
            Assert.Equal(new HomeSections(1, 0, 0), sections);
            Assert.Equal("Flash Settings", block.Record(0).Title);
            Assert.Equal("commands:flash.settings", core.RowItemKey(block.QueryNo, block.BlockNo, 0));
            Assert.Equal(new FlashAction(FlashActionKind.FlashCommand, "settings"), core.Activate(block.QueryNo, block.BlockNo, 0));
        }
    }

    [Fact]
    public void PinsComeFirstThenSuggestionsAndTheReleaseNotesLead()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("home-order", events);
        var (n, rows) = CommandsTests.Rows(core, events, "slack");
        core.Activate(n.QueryNo, n.BlockNo, (uint)rows.FindIndex(r => r.Title == "Slack"));
        core.SetPin(Safari);
        core.SetPin("commands:system.lock", 0);
        Assert.Equal(["commands:system.lock", Safari], core.Pins());
        var (block, sections) = core.Home(suggestionLimit: 3, whatsNew: true);
        using (block)
        {
            Assert.Equal(new HomeSections(1, 2, 1), sections);
            var keys = Enumerable.Range(0, block.Count).Select(i => core.RowItemKey(block.QueryNo, block.BlockNo, (uint)i));
            Assert.Equal(["commands:flash.whats_new", "commands:system.lock", Safari, Slack], keys);
        }
    }

    [Fact]
    public void HiddenSuggestionsLeaveAndComeBack()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("home-hide", events);
        var (n, rows) = CommandsTests.Rows(core, events, "slack");
        core.Activate(n.QueryNo, n.BlockNo, (uint)rows.FindIndex(r => r.Title == "Slack"));
        Assert.Equal(1, Sections(core).Suggested);
        core.HideSuggestion(Slack);
        Assert.Equal(new HomeSections(1, 0, 0), Sections(core));
        core.UnhideAllSuggestions();
        Assert.Equal(1, Sections(core).Suggested);
    }

    [Fact]
    public void TypedErrorsComeThroughTheWrapper()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("home-errors", events);
        Assert.Equal(FlashErrorKind.InvalidArgument, Assert.Throws<FlashException>(() => core.Home(suggestionLimit: 13)).Kind);
        Assert.Equal(FlashErrorKind.InvalidArgument, Assert.Throws<FlashException>(() => core.SetPin("files:/a.txt")).Kind);
        Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => core.RemovePin(Safari)).Kind);
        Assert.Equal(FlashErrorKind.InvalidArgument, Assert.Throws<FlashException>(() => core.HideSuggestion("quicklinks:1")).Kind);
        var (block, _) = core.Home();
        using (block)
        {
            Assert.Equal(FlashErrorKind.InvalidArgument, Assert.Throws<FlashException>(() => core.RowItemKey(block.QueryNo, block.BlockNo, 1)).Kind);
            CommandsTests.Rows(core, events, "safari");
            Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => core.RowItemKey(block.QueryNo, block.BlockNo, 0)).Kind);
        }
    }

    private static HomeSections Sections(Core.Core core)
    {
        var (block, sections) = core.Home();
        block.Dispose();
        return sections;
    }
}
