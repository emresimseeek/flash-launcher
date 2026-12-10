using Flash.Core;

namespace Flash.Bridge.Tests;

public sealed class RankingTests
{
    private static readonly AppRecord[] _sixApps =
    [
        new("com.apple.Safari", "Safari", [], "/Applications/Safari.app", "", 0),
        new("com.tinyspeck.slackmacgap", "Slack", [], "/Applications/Slack.app", "", 0),
        new("com.spotify.client", "Spotify", [], "/Applications/Spotify.app", "", 0),
        new("com.apple.systempreferences", "System Settings", [], "/System/Applications/System Settings.app", "", 0),
        new("com.apple.Notes", "Notes", [], "/System/Applications/Notes.app", "", 0),
        new("com.apple.calculator", "Calculator", [], "/System/Applications/Calculator.app", "", 0),
    ];

    private static List<string> Titles(ResultBlock block) =>
        Enumerable.Range(0, block.Count).Select(i => block.Record(i).Title).ToList();

    private static string FirstTitle(Core.Core core, CoreEvents events, string query)
    {
        using var block = events.Block(core.Search(query));
        return block.Count == 0 ? "" : block.Record(0).Title;
    }

    /// <summary>Searches <paramref name="query"/> and activates the row titled <paramref name="title"/>, <paramref name="times"/> times.</summary>
    private static void Pick(Core.Core core, CoreEvents events, string query, string title, int times)
    {
        for (var i = 0; i < times; i++)
        {
            var n = core.Search(query);
            using var block = events.Block(n);
            var row = Titles(block).IndexOf(title);
            Assert.True(row >= 0, $"{title} not shown for {query}");
            core.Activate(n, block.BlockNo, (uint)row);
        }
    }

    [Fact]
    public void SlackWinsSAfterBeingPickedForIt()
    {
        var dir = SettingsTests.TempDir("ranking-slack-for-s");
        using (var events = new CoreEvents())
        using (var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = events.Add }))
        {
            core.AppsSync(_sixApps);
            // At or after the real time, so the next start's real-time prune keeps the rows.
            TestHooks.SetClock(core, DateTimeOffset.UtcNow.ToUnixTimeMilliseconds() + 60_000);
            Assert.Equal("Slack", FirstTitle(core, events, "s"));

            // Frecency works through the bridge: without it Slack could keep "s" on the tie-break alone.
            Pick(core, events, "safari", "Safari", 5);
            Assert.Equal("Safari", FirstTitle(core, events, "s"));

            Pick(core, events, "s", "Slack", 3);
            Assert.Equal("Slack", FirstTitle(core, events, "s"));
            core.Flush(TimeSpan.FromSeconds(5));
        }

        using var again = new CoreEvents();
        using var reopened = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = again.Add });
        reopened.AppsSync(_sixApps);
        // A fresh core ranks Slack above Safari for both queries. "a" has no picks, so Safari above
        // Slack there proves the frecency rows came back (commands whose words start with "a" may
        // lead that list); with frecency alone Safari (5 uses) would also take "s", so Slack there
        // proves the picks came back.
        var titles = CommandsTests.Rows(reopened, again, "a").Rows.Select(r => r.Title).ToList();
        Assert.True(titles.IndexOf("Safari") >= 0 && titles.IndexOf("Safari") < titles.IndexOf("Slack"), string.Join(", ", titles));
        Assert.Equal("Slack", FirstTitle(reopened, again, "s"));
    }

    [Fact]
    public void ForcedKindElevenIsDatabaseTooNew()
    {
        var error = Assert.Throws<FlashException>(() => TestHooks.ForceError(11));
        Assert.Equal(FlashErrorKind.DatabaseTooNew, error.Kind);
    }
}
