using Flash.Core;
using Flash.Kit.HotKey;
using Flash.Kit.Settings.Pages;

namespace Flash.Kit.Tests;

/// <summary>The Commands page's filter groups, its search, and its per-row on and off switch.</summary>
public sealed class CommandsPageTests
{
    private readonly SettingsCore _core = new();

    [Theory]
    [InlineData("commands:system.lock", CommandSource.BuiltIn)]
    [InlineData("windows:snap.left", CommandSource.BuiltIn)]
    [InlineData("apps:paint", CommandSource.Apps)]
    [InlineData("quicklinks:7", CommandSource.Custom)]
    [InlineData("snippets:3", CommandSource.Custom)]
    [InlineData("plugin:weather", CommandSource.Plugins)]
    [InlineData("external:tool", CommandSource.Plugins)]
    [InlineData("nocolon", CommandSource.Plugins)]
    public void TheSourceComesFromTheItemKeysPlugin(string itemKey, CommandSource source) =>
        Assert.Equal(source, CommandsPageModel.SourceOf(itemKey));

    [Fact]
    public void SearchMatchesTitlesAliasesAndHotkeysInsideTheChosenGroup()
    {
        var rows = new List<CommandRow>
        {
            new("commands:system.lock", "Lock", false, [], Combo.Parse("ctrl+alt+L"), null),
            new("apps:paint", "Paint", false, ["pt"], null, null),
            new("quicklinks:1", "Search Docs", false, ["docs"], null, null),
        };
        Assert.Equal(3, CommandsPageModel.Filter(rows, "", null).Count);
        Assert.Equal(["apps:paint"], CommandsPageModel.Filter(rows, "PT", null).Select(r => r.ItemKey));
        Assert.Equal(["commands:system.lock"], CommandsPageModel.Filter(rows, "lock", null).Select(r => r.ItemKey));
        Assert.Equal(["commands:system.lock"], CommandsPageModel.Filter(rows, "ctrl", null).Select(r => r.ItemKey));
        Assert.Equal(["quicklinks:1"], CommandsPageModel.Filter(rows, "  docs ", CommandSource.Custom).Select(r => r.ItemKey));
        Assert.Empty(CommandsPageModel.Filter(rows, "docs", CommandSource.Apps));
        Assert.Equal(["apps:paint"], CommandsPageModel.Filter(rows, null, CommandSource.Apps).Select(r => r.ItemKey));
    }

    [Fact]
    public void TheSwitchDisablesAndEnablesTheItemAndTheRowFollows()
    {
        _core.CommandEntries.Add(new CommandEntry("commands:system.lock", "Lock", "system.lock", ""));
        var model = new CommandsPageModel(_core, new SettingsServices());
        model.Reload();
        Assert.True(model.Rows.Single().Enabled);

        Assert.True(model.SetEnabled("commands:system.lock", false));
        Assert.Contains("disable commands:system.lock", _core.Writes);
        Assert.False(model.Rows.Single().Enabled);

        Assert.True(model.SetEnabled("commands:system.lock", true));
        Assert.Contains("enable commands:system.lock", _core.Writes);
        Assert.True(model.Rows.Single().Enabled);
        Assert.Null(model.ErrorOf(CommandsPageModel.EnabledControl("commands:system.lock")));
    }

    [Fact]
    public void CaptureCommandsRankAheadOfCategoryMatchesAndSupportAliases()
    {
        _core.CommandEntries.Add(new CommandEntry("commands:color.pick", "Pick Color", "color.pick", ""));
        _core.CommandEntries.Add(new CommandEntry("commands:capture.area", "Capture Area", "capture.area", ""));
        _core.CommandEntries.Add(new CommandEntry("commands:capture.copy", "Capture Area to Clipboard", "capture.copy", ""));
        var model = new CommandsPageModel(_core, new SettingsServices());
        model.Reload();

        var filtered = CommandsPageModel.Filter(model.Rows, "capture", null);
        Assert.Equal(
            ["commands:capture.area", "commands:capture.copy", "commands:color.pick"],
            filtered.Select(r => r.ItemKey));

        Assert.False(model.AddAlias("commands:capture.area", "   "));
        Assert.True(model.AddAlias("commands:capture.area", " captest "));
        Assert.Equal(["captest"], model.Rows.Single(r => r.ItemKey == "commands:capture.area").Aliases);

        var byAlias = CommandsPageModel.Filter(model.Rows, "captest", null);
        Assert.Equal(["commands:capture.area"], byAlias.Select(r => r.ItemKey));

        Assert.True(model.RemoveAlias("commands:capture.area", "captest"));
        Assert.Empty(model.Rows.Single(r => r.ItemKey == "commands:capture.area").Aliases);
    }
}
