namespace Flash.Bridge.Tests;

/// <summary>Every bridge-playable scenario (no fault step), one theory case each.</summary>
public sealed class ScenarioTests
{
    public static TheoryData<string> Scenarios()
    {
        var data = new TheoryData<string>();
        foreach (var area in Loader.Areas)
        {
            foreach (var s in Loader.LoadArea(area).Scenarios.Where(s => !s.RustOnly))
            {
                data.Add($"{area}/{s.Name}");
            }
        }

        return data;
    }

    [Theory]
    [MemberData(nameof(Scenarios))]
    public void Scenario(string id)
    {
        var area = id[..id.IndexOf('/', StringComparison.Ordinal)];
        var name = id[(area.Length + 1)..];
        var scenario = Loader.LoadArea(area).Scenarios.Single(s => s.Name == name);
        using var player = new ScenarioPlayer(scenario);
        player.Play();
    }

    /// <summary>The cases are exactly the scenarios without a fault step: at least the 161 the name list pins.</summary>
    [Fact]
    public void PlaysEveryBridgeScenario()
    {
        var count = Loader.Areas.Sum(a => Loader.LoadArea(a).Scenarios.Count(s => !s.RustOnly));
        Assert.Equal(count, Scenarios().Count);
        Assert.True(count >= 161, $"{count} three-language scenarios");
    }

    /// <summary>An older query's block queued behind the newer query's first block is caught.</summary>
    [Fact]
    public void AnOlderBlockAfterTheNewerFirstBlockIsCaught()
    {
        static RBlock Block(ulong q, ulong seq) => new(q, 1, []) { Seq = seq };
        Assert.Equal(3UL, RecorderBlocks.LateOlderBlock([Block(1, 1), Block(1, 3)], 2, 2)?.Seq);
        Assert.Null(RecorderBlocks.LateOlderBlock([Block(1, 1), Block(2, 4), Block(3, 5)], 2, 2));
    }

    /// <summary>The shared negative fixtures fail the load.</summary>
    [Fact]
    public void BadFixturesFailTheLoad()
    {
        var files = Directory.GetFiles(Path.Combine(Loader.Directory, "fixtures"), "bad-*.json");
        Assert.True(files.Length >= 4);
        foreach (var f in files)
        {
            Assert.ThrowsAny<Exception>(() => Loader.Load(File.ReadAllBytes(f), Path.GetFileName(f)));
        }
    }
}
