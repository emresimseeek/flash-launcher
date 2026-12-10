using Flash.Core;

namespace Flash.Bridge.Tests;

/// <summary>Long queries, repeated ids, learned history, dangling shortcuts and the calculator, through the bridge.</summary>
public sealed class ProductRulesTests
{
    private static readonly AppRecord[] _apps =
    [
        new("com.apple.Safari", "Safari", [], "/Applications/Safari.app", "", 0),
        new("com.tinyspeck.slackmacgap", "Slack", [], "/Applications/Slack.app", "", 0),
        new("com.spotify.client", "Spotify", [], "/Applications/Spotify.app", "", 0),
        new("com.apple.systempreferences", "System Settings", [], "/System/Applications/System Settings.app", "", 0),
        new("com.apple.Notes", "Notes", [], "/System/Applications/Notes.app", "", 0),
        new("com.apple.calculator", "Calculator", [], "/System/Applications/Calculator.app", "", 0),
    ];

    private static List<string> Titles(Core.Core core, CoreEvents events, string query)
    {
        using var block = events.Block(core.Search(query));
        return Enumerable.Range(0, block.Count).Select(i => block.Record(i).Title).ToList();
    }

    private static void PickRow(Core.Core core, CoreEvents events, string query, string title, int times)
    {
        for (var i = 0; i < times; i++)
        {
            var n = core.Search(query);
            using var block = events.Block(n);
            var row = Enumerable.Range(0, block.Count).First(r => block.Record(r).Title == title);
            core.Activate(n, block.BlockNo, (uint)row);
        }
    }

    /// <summary>The first-run top for "s" and the first row that differs from it; never hard-coded.</summary>
    private static (string Top, string Other) TopAndOther(Core.Core core, CoreEvents events)
    {
        var rows = Titles(core, events, "s");
        return (rows[0], rows.First(t => t != rows[0]));
    }

    [Fact]
    public void ALongQueryIsCutNotRefused()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("owner-long-query"), OnEvent = events.Add });
        core.AppsSync(_apps);
        using (events.Block(core.Search(new string('x', 1025))))
        {
        }
        using (events.Block(core.Search(new string('a', 1023) + "ş")))
        {
        }
    }

    [Fact]
    public void ARepeatedStableIdKeepsTheFirstRecord()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("owner-duplicate"), OnEvent = events.Add });
        core.AppsSync([
            new AppRecord("com.tinyspeck.slackmacgap", "Slack", [], "/Applications/Slack.app", "", 0),
            new AppRecord("com.tinyspeck.slackmacgap", "Slack Beta", [], "/Applications/Slack Beta.app", "", 0),
        ]);
        Assert.Equal(["Slack"], Titles(core, events, "slack").Where(t => t.StartsWith("Slack", StringComparison.Ordinal)));
    }

    [Fact]
    public void ClearingLearnedHistoryReturnsToTheFirstRunOrder()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("owner-clear"), OnEvent = events.Add });
        core.AppsSync(_apps);
        var (top, other) = TopAndOther(core, events);
        PickRow(core, events, "s", other, 3);
        Assert.Equal(other, Titles(core, events, "s")[0]);
        core.ClearLearnedHistory();
        Assert.Equal(top, Titles(core, events, "s")[0]);
    }

    [Fact]
    public void LearningOffRecordsNothing()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("owner-learning"), OnEvent = events.Add });
        core.AppsSync(_apps);
        var (top, other) = TopAndOther(core, events);
        core.SetSetting("core.learning", "false");
        PickRow(core, events, "s", other, 3);
        Assert.Equal(top, Titles(core, events, "s")[0]);
        core.SetSetting("core.learning", "true");
        PickRow(core, events, "s", other, 3);
        Assert.Equal(other, Titles(core, events, "s")[0]);
    }

    [Fact]
    public void DanglingShortcutsAreCountedWhenAsked()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("owner-dangling"), OnEvent = events.Add });
        core.SetSetting("commands.aliases", """{ "apps:com.example.missing" = ["miss"] }""");
        Assert.Equal(new DanglingShortcuts(1, 0), core.GetDanglingShortcuts());
        core.AppsSync([.. _apps, new AppRecord("com.example.missing", "Missing", [], "/Applications/M.app", "", 0)]);
        Assert.Equal(new DanglingShortcuts(0, 0), core.GetDanglingShortcuts());
    }

    [Fact]
    public void TheCalculatorTakesSignsAndAlternatePastes()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("owner-calculator"), OnEvent = events.Add });
        core.AppsSync(_apps);
        var n = core.Search("12×7");
        using var block = events.Block(n);
        Assert.Equal("84", block.Record(0).Title);
        Assert.Equal(new FlashAction(FlashActionKind.CopyText, "84"), core.Activate(n, block.BlockNo, 0, Pick.Primary));
        // The calculator's Alternate has its own kind, so the app can tell a paste of a result apart.
        Assert.Equal(new FlashAction(FlashActionKind.PasteCalcResult, "84"), core.Activate(n, block.BlockNo, 0, Pick.Alternate));
    }
}
