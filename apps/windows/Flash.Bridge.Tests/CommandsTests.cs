using Flash.Core;

namespace Flash.Bridge.Tests;

public sealed class CommandsTests
{
    /// <summary>The six named corpus apps of the 0.3 bridge tests, each revealing its own launch path.</summary>
    internal static readonly AppRecord[] SixApps =
    [
        new("com.apple.Safari", "Safari", [], "/Applications/Safari.app", "", 0, "/Applications/Safari.app"),
        new("com.tinyspeck.slackmacgap", "Slack", [], "/Applications/Slack.app", "", 0, "/Applications/Slack.app"),
        new("com.spotify.client", "Spotify", [], "/Applications/Spotify.app", "", 0, "/Applications/Spotify.app"),
        new("com.apple.systempreferences", "System Settings", [], "/System/Applications/System Settings.app", "", 0, "/System/Applications/System Settings.app"),
        new("com.apple.Notes", "Notes", [], "/System/Applications/Notes.app", "", 0, "/System/Applications/Notes.app"),
        new("com.apple.calculator", "Calculator", [], "/System/Applications/Calculator.app", "", 0, "/System/Applications/Calculator.app"),
    ];

    private const ushort CalcKind = 5;
    private const ushort CommandKind = 2;
    private const ushort QuicklinkKind = 6;

    internal static Core.Core NewCore(string name, CoreEvents events, DecimalSeparator separator = DecimalSeparator.Dot)
    {
        var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir(name), OnEvent = events.Add, DecimalSeparator = separator });
        core.AppsSync(SixApps);
        return core;
    }

    /// <summary>The rows of the block for <paramref name="query"/>, with its query number.</summary>
    internal static ((ulong QueryNo, ulong BlockNo) Shown, List<ResultRecord> Rows) Rows(Core.Core core, CoreEvents events, string query)
    {
        var n = core.Search(query);
        using var block = events.Block(n);
        return ((n, block.BlockNo), Enumerable.Range(0, block.Count).Select(block.Record).ToList());
    }

    [Fact]
    public void TheCalculatorShowsAndCopiesItsResult()
    {
        using var events = new CoreEvents();
        using var core = NewCore("commands-calc", events);
        var (n, rows) = Rows(core, events, "5/2");
        Assert.Equal(CalcKind, rows[0].Kind);
        Assert.Equal("2.5", rows[0].Title);
        Assert.Equal(new FlashAction(FlashActionKind.CopyText, "2.5"), core.Activate(n.QueryNo, n.BlockNo, 0));
        var (m, grouped) = Rows(core, events, "1234567*10");
        Assert.Equal("12,345,670", grouped[0].Title);
        Assert.Equal(new FlashAction(FlashActionKind.CopyText, "12345670"), core.Activate(m.QueryNo, m.BlockNo, 0));
        Assert.DoesNotContain(Rows(core, events, "7-zip").Rows, r => r.Kind == CalcKind);
    }

    [Fact]
    public void ACommaCoreReadsAndWritesCommas()
    {
        using var events = new CoreEvents();
        using var core = NewCore("commands-comma", events, DecimalSeparator.Comma);
        var (n, rows) = Rows(core, events, "3,5+1");
        Assert.Equal("4,5", rows[0].Title);
        Assert.Equal(new FlashAction(FlashActionKind.CopyText, "4,5"), core.Activate(n.QueryNo, n.BlockNo, 0));
        Assert.Equal("2.469", Rows(core, events, "1234,5*2").Rows[0].Title);
        Assert.DoesNotContain(Rows(core, events, "1.5+1").Rows, r => r.Kind == CalcKind);
    }

    [Fact]
    public void LockIsASystemCommand()
    {
        using var events = new CoreEvents();
        using var core = NewCore("commands-lock", events);
        var (n, rows) = Rows(core, events, "lock");
        Assert.Equal(CommandKind, rows[0].Kind);
        // The core uses each OS's own words.
        Assert.Equal(OperatingSystem.IsWindows() ? "Lock" : "Lock Screen", rows[0].Title);
        Assert.Equal(new FlashAction(FlashActionKind.System, "lock"), core.Activate(n.QueryNo, n.BlockNo, 0));
    }

    [Fact]
    public void AQuicklinkLivesItsWholeLife()
    {
        using var events = new CoreEvents();
        using var core = NewCore("commands-quicklink", events);
        var id = core.AddQuicklink("gh", "https://github.com/search?q={query}");
        Assert.True(id >= 1);
        Assert.Equal(["gh"], core.Quicklinks().Select(q => q.Name));
        var (n, rows) = Rows(core, events, "gh rust lang");
        Assert.Equal(QuicklinkKind, rows[0].Kind);
        Assert.Equal("rust lang", rows[0].Accessory);
        Assert.Equal(new FlashAction(FlashActionKind.OpenUrl, "https://github.com/search?q=rust%20lang"), core.Activate(n.QueryNo, n.BlockNo, 0));
        core.UpdateQuicklink(id, "github", "https://github.com/search?q={query}");
        Assert.Equal(["github"], core.Quicklinks().Select(q => q.Name));
        core.RemoveQuicklink(id);
        Assert.Empty(core.Quicklinks());
        Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => core.RemoveQuicklink(id)).Kind);
        Assert.Equal(
            FlashErrorKind.InvalidArgument,
            Assert.Throws<FlashException>(() => core.AddQuicklink("gh", "github.com")).Kind);
    }

    [Fact]
    public void QuicklinksPersistAndIdsAreNeverReused()
    {
        var dir = SettingsTests.TempDir("commands-quicklink-persist");
        long removed;
        using (var events = new CoreEvents())
        using (var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = events.Add }))
        {
            core.AddQuicklink("gh", "https://github.com/search?q={query}");
            removed = core.AddQuicklink("wiki", "https://en.wikipedia.org/?q={query}");
            core.RemoveQuicklink(removed);
        }
        using var again = new CoreEvents();
        using var reopened = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = again.Add });
        Assert.Equal(["gh"], reopened.Quicklinks().Select(q => q.Name));
        Assert.True(reopened.AddQuicklink("docs", "https://docs.rs/{query}") > removed);
    }
}
