using System.Collections.Concurrent;
using Flash.Core;

namespace Flash.Bridge.Tests;

/// <summary>Collects a core's events from the core thread and waits for the ones a test asks for.</summary>
internal sealed class CoreEvents : IDisposable
{
    private readonly BlockingCollection<FlashEvent> _queue = [];

    public void Add(FlashEvent e) => _queue.Add(e);

    /// <summary>The first event of type <typeparamref name="T"/> that <paramref name="match"/> accepts within
    /// <paramref name="wait"/>, or null; earlier events are dropped (blocks disposed).</summary>
    public T? Next<T>(TimeSpan wait, Func<T, bool>? match = null) where T : FlashEvent
    {
        var deadline = DateTime.UtcNow + wait;
        while (true)
        {
            var left = deadline - DateTime.UtcNow;
            if (left <= TimeSpan.Zero || !_queue.TryTake(out var e, left))
            {
                return null;
            }
            if (e is T hit && (match is null || match(hit)))
            {
                return hit;
            }
            (e as ResultsEvent)?.Block.Dispose();
        }
    }

    public ResultBlock Block(ulong queryNo) =>
        Next<ResultsEvent>(TimeSpan.FromSeconds(5), r => r.Block.QueryNo == queryNo)?.Block
        ?? throw new TimeoutException($"no block for query {queryNo} within 5 s");

    public void Dispose()
    {
        while (_queue.TryTake(out var e))
        {
            (e as ResultsEvent)?.Block.Dispose();
        }
        _queue.Dispose();
    }
}

public sealed class SettingsTests
{
    // Under bin/, which git ignores, so test runs never write outside the repo.
    internal static string TempDir(string name) =>
        Scratch.HeldDirectory(name);

    /// <summary>Replaces config.toml the way most editors save: write a sibling file, then rename it over.</summary>
    private static void SaveByRename(string dir, string text)
    {
        var temp = Path.Combine(dir, "config.toml.edit");
        File.WriteAllText(temp, text);
        File.Move(temp, Path.Combine(dir, "config.toml"), overwrite: true);
    }

    [Fact]
    public void SetSettingWritesTheFileAndNotifiesOnce()
    {
        var dir = TempDir("settings-set");
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = events.Add });
        Assert.Equal("false", core.GetSetting("core.developer_mode"));
        core.SetSetting("core.developer_mode", "true");
        Assert.Equal("true", core.GetSetting("core.developer_mode"));
        Assert.Contains("developer_mode = true", File.ReadAllText(Path.Combine(dir, "config.toml")));
        Assert.Equal(new SettingsChangedEvent("core"), events.Next<SettingsChangedEvent>(TimeSpan.FromSeconds(5)));
        Assert.Null(events.Next<SettingsChangedEvent>(TimeSpan.FromSeconds(1)));
    }

    [Fact]
    public void UnknownKeysAndWrongKindsAreRefused()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("settings-errors"), OnEvent = events.Add });
        Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => core.GetSetting("core.nope")).Kind);
        var wrong = Assert.Throws<FlashException>(() => core.SetSetting("core.developer_mode", "\"yes\""));
        Assert.Equal(FlashErrorKind.InvalidArgument, wrong.Kind);
    }

    [Fact]
    public void DescriptorsStartWithTheCoreSection()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("settings-descriptors"), OnEvent = events.Add });
        var first = core.SettingDescriptors()[0];
        Assert.Equal("core.developer_mode", first.Key);
        Assert.Equal(SettingKind.Bool, first.Kind);
        Assert.Equal("false", first.DefaultValue);
        Assert.NotEmpty(first.Doc);
    }

    [Fact]
    public void AHandEditRaisesSettingsChanged()
    {
        var dir = TempDir("settings-hand-edit");
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = events.Add });
        SaveByRename(dir, "[core]\ndeveloper_mode = true\n");
        Assert.Equal(new SettingsChangedEvent("core"), events.Next<SettingsChangedEvent>(TimeSpan.FromSeconds(5)));
        Assert.Equal("true", core.GetSetting("core.developer_mode"));
    }

    [Fact]
    public void ABrokenHandEditKeepsTheLastGoodValue()
    {
        var dir = TempDir("settings-broken");
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir, OnEvent = events.Add });
        SaveByRename(dir, "[core]\ndeveloper_mode = \n");
        var error = events.Next<BackgroundErrorEvent>(TimeSpan.FromSeconds(5));
        Assert.NotNull(error);
        Assert.Equal(FlashErrorKind.ConfigInvalid, error.Error.Kind);
        Assert.Contains("line", error.Error.Message);
        Assert.Equal("false", core.GetSetting("core.developer_mode"));
    }

    [Fact]
    public void FlushWaitsAndRefusesAZeroTimeout()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("settings-flush"), OnEvent = events.Add });
        core.Flush(TimeSpan.FromSeconds(5));
        Assert.Equal(FlashErrorKind.InvalidArgument, Assert.Throws<FlashException>(() => core.Flush(TimeSpan.Zero)).Kind);
    }
}
