using System.Text.Json;
using Flash.Design;
using Flash.Kit.DesktopShell;

namespace Flash.Kit.Tests;

/// <summary>The dock's shell buttons, surface, icon effects and genie switch: their defaults, how an older settings
/// file reads, the lines the shell helper receives in <c>config</c>, and the presets the settings page offers.</summary>
public sealed class DockWaveTwoSettingsTests
{
    private static DockSettings Read(string json)
    {
        using var doc = JsonDocument.Parse(json);
        return DockSettingsJson.Read(doc.RootElement);
    }

    private static JsonElement Written(DockSettings settings, out JsonDocument doc)
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartObject();
            DockSettingsJson.Write(writer, "dock", settings);
            writer.WriteEndObject();
        }
        doc = JsonDocument.Parse(stream.ToArray());
        return doc.RootElement.GetProperty("dock");
    }

    [Fact]
    public void AnOlderFileKeepsTheNewDefaults()
    {
        var d = Read("""{"enabled":true,"edge":"Left"}""");

        Assert.True(d.Enabled);
        Assert.False(d.ShowStartButton);
        Assert.False(d.ShowFileExplorerButton);
        Assert.False(d.ShowSearchButton);
        Assert.False(d.ShowTaskViewButton);
        Assert.False(d.ShowDesktopButton);
        Assert.Equal(DockSearchTarget.Flash, d.SearchOpens);
        Assert.Equal(DockIconAnimation.Subtle, d.IconAnimation);
        Assert.False(d.GenieMinimize);
        Assert.Equal(FlashTokens.Dock.GlassTint, d.GlassOpacity);
    }

    [Fact]
    public void TheNewFieldsRoundTrip()
    {
        var d = DockSettings.Default with
        {
            ShowStartButton = true,
            ShowFileExplorerButton = true,
            ShowTaskViewButton = true,
            ShowDesktopButton = true,
            SearchOpens = DockSearchTarget.Windows,
            IconAnimation = DockIconAnimation.Playful,
            GenieMinimize = true,
            Glass = DockGlassMode.Solid,
            GlassOpacity = FlashTokens.Dock.GlassTintFrosted,
        };

        var dock = Written(d, out var doc);
        using (doc)
        {
            Assert.True(dock.GetProperty("start_button").GetBoolean());
            Assert.True(dock.GetProperty("file_explorer_button").GetBoolean());
            Assert.False(dock.GetProperty("search_button").GetBoolean());
            Assert.True(dock.GetProperty("task_view_button").GetBoolean());
            Assert.True(dock.GetProperty("show_desktop_button").GetBoolean());
            Assert.Equal("Windows", dock.GetProperty("search_opens").GetString());
            Assert.Equal("Playful", dock.GetProperty("icon_animation").GetString());
            Assert.True(dock.GetProperty("genie").GetBoolean());
            Assert.Equal(d, DockSettingsJson.Read(dock));
        }
    }

    [Fact]
    public void EveryNewFieldTakesPartInEquality()
    {
        var a = DockSettings.Default;
        DockSettings[] changed =
        [
            a with { ShowStartButton = true },
            a with { ShowFileExplorerButton = true },
            a with { ShowSearchButton = true },
            a with { ShowTaskViewButton = true },
            a with { ShowDesktopButton = true },
            a with { SearchOpens = DockSearchTarget.Windows },
            a with { IconAnimation = DockIconAnimation.Off },
            a with { GenieMinimize = true },
        ];
        foreach (var c in changed)
        {
            Assert.NotEqual(a, c);
        }
        Assert.Equal(a with { GenieMinimize = true }, a with { GenieMinimize = true });
        Assert.Equal((a with { GenieMinimize = true }).GetHashCode(), (a with { GenieMinimize = true }).GetHashCode());
    }

    [Fact]
    public void MistypedValuesKeepTheirDefaults()
    {
        var d = Read("""{"start_button":"yes","file_explorer_button":1,"search_opens":"Bing","icon_animation":3,"genie":1}""");

        Assert.False(d.ShowStartButton);
        Assert.False(d.ShowFileExplorerButton);
        Assert.Equal(DockSearchTarget.Flash, d.SearchOpens);
        Assert.Equal(DockIconAnimation.Subtle, d.IconAnimation);
        Assert.False(d.GenieMinimize);
    }

    [Fact]
    public void ThePagePresetsComeFromTokensAndCoverEveryChoice()
    {
        Assert.Equal(
            [FlashTokens.Dock.GlassTintClear, FlashTokens.Dock.GlassTint, FlashTokens.Dock.GlassTintFrosted],
            DockPresets.GlassTints.Select(p => p.Value));
        Assert.Equal(1, DockPresets.Nearest(DockPresets.GlassTints, DockSettings.Default.GlassOpacity));
        Assert.Equal(Enum.GetValues<DockGlassMode>(), DockPresets.GlassModes.Select(p => p.Value));
        Assert.Equal(Enum.GetValues<DockIconAnimation>(), DockPresets.IconAnimations.Select(p => p.Value));
        Assert.Equal(Enum.GetValues<DockSearchTarget>(), DockPresets.SearchTargets.Select(p => p.Value));
    }

    [Fact]
    public void LogFieldsNameNoPinOrPath()
    {
        var d = DockSettings.Default with { Pins = [new DockPin(@"C:\Secret\app.exe", @"c:\secret\app.exe", "Secret")], GenieMinimize = true };

        var line = d.LogFields();

        Assert.DoesNotContain("Secret", line, StringComparison.OrdinalIgnoreCase);
        Assert.Contains("genie=True", line, StringComparison.Ordinal);
    }
}
