using Flash.Core;

namespace Flash.Bridge.Tests;

public sealed class ShortcutsTests
{
    private const string Slack = "apps:com.tinyspeck.slackmacgap";
    private const string Safari = "apps:com.apple.Safari";

    [Fact]
    public void AnAliasPutsItsItemFirst()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("shortcuts-alias", events);
        core.AddAlias("chat", Slack);
        Assert.Equal(new SettingsChangedEvent("commands"), events.Next<SettingsChangedEvent>(TimeSpan.FromSeconds(5)));
        Assert.Equal("Slack", CommandsTests.Rows(core, events, "chat").Rows[0].Title);
        Assert.Contains(CommandsTests.Rows(core, events, "ch").Rows, r => r.Title == "Slack");
        Assert.Equal([("chat", Slack)], core.Aliases());
        Assert.Equal(FlashErrorKind.InvalidArgument, Assert.Throws<FlashException>(() => core.AddAlias("chat", Safari)).Kind);
        Assert.Equal(
            FlashErrorKind.InvalidArgument,
            Assert.Throws<FlashException>(() => core.AddAlias("calc", "calculator:result")).Kind);
        core.RemoveAlias("chat");
        Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => core.RemoveAlias("chat")).Kind);
    }

    [Fact]
    public void AHotkeyRunsItsItem()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("shortcuts-hotkey", events);
        core.SetHotkey("cmd+shift+KeyS", Safari);
        Assert.Equal(["shift+cmd+KeyS"], core.Hotkeys().Select(h => h.Combo));
        Assert.Equal(new FlashAction(FlashActionKind.OpenApp, "/Applications/Safari.app"), core.HotkeyFired("shift+cmd+KeyS"));
        Assert.Equal(FlashErrorKind.InvalidArgument, Assert.Throws<FlashException>(() => core.SetHotkey("shift+cmd+KeyS", Slack)).Kind);
        Assert.Equal(FlashErrorKind.InvalidArgument, Assert.Throws<FlashException>(() => core.SetHotkey("alt+Space", Slack)).Kind);
        Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => core.HotkeyFired("ctrl+KeyQ")).Kind);
        Assert.Equal(FlashErrorKind.InvalidArgument, Assert.Throws<FlashException>(() => core.HotkeyFired("cmd+k")).Kind);
        Assert.Equal("\"alt+Space\"", core.GetSetting("commands.launcher_hotkey"));
    }

    [Fact]
    public void ShortcutsPersistInConfigToml()
    {
        var dir = SettingsTests.TempDir("shortcuts-persist");
        using (var events = new CoreEvents())
        using (var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = events.Add }))
        {
            core.AddAlias("chat", Slack);
            core.SetHotkey("cmd+shift+KeyS", Safari);
        }
        using var again = new CoreEvents();
        using var reopened = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = again.Add });
        Assert.Equal(["chat"], reopened.Aliases().Select(a => a.Alias));
        Assert.Equal([Safari], reopened.Hotkeys().Select(h => h.ItemKey));
        var text = File.ReadAllText(Path.Combine(dir, "config.toml"));
        Assert.Contains("\"chat\"", text);
        Assert.Contains("\"shift+cmd+KeyS\"", text);
    }

    [Fact]
    public void CommandsDescriptorsFollowTheCoreSection()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("shortcuts-descriptors"), OnEvent = events.Add });
        // [core] gained `learning` in 0.5.1.
        var descriptors = core.SettingDescriptors().Take(5).ToList();
        Assert.Equal(
            ["core.developer_mode", "core.learning", "commands.launcher_hotkey", "commands.hotkeys", "commands.aliases"],
            descriptors.Select(d => d.Key));
        Assert.Equal(
            [SettingKind.Bool, SettingKind.Bool, SettingKind.String, SettingKind.StringMap, SettingKind.StringListMap],
            descriptors.Select(d => d.Kind));
    }
}
