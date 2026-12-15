using System.Text.Json;
using Flash.Kit.DesktopShell;
using Flash.Kit.Look;
using Flash.Kit.Settings.Pages;

namespace Flash.Kit.Tests;

/// <summary>The top bar chips Flash.exe feeds (weather, AI, timer) and the theme picker's click rule.</summary>
public sealed class ShellChipsTests
{
    [Fact]
    public void ThemeTilesSwitchBackAndForthThroughSystem()
    {
        var core = new SettingsCore();
        var general = new GeneralPageModel(core, new SettingsServices());
        general.Reload();

        // Space Black was chosen when the tiles were drawn; after System it must still switch back.
        Assert.True(general.PickTheme("system"));
        Assert.Equal("\"system\"", core.Values[ThemeCatalog.ThemeKey]);
        Assert.True(general.PickTheme("default"));
        Assert.Equal("\"default\"", core.Values[ThemeCatalog.ThemeKey]);
        Assert.True(general.PickTheme("system"));
        Assert.Equal("\"system\"", core.Values[ThemeCatalog.ThemeKey]);
        Assert.Equal("system", general.Theme);
    }

    [Fact]
    public void APickIsDecidedAgainstTheStoreNotTheLastReload()
    {
        var core = new SettingsCore();
        var general = new GeneralPageModel(core, new SettingsServices());
        general.Reload();
        // Another window changed the theme; the page has not reloaded yet.
        core.Values[ThemeCatalog.ThemeKey] = "\"nord\"";
        Assert.Equal("default", general.Theme);

        Assert.True(general.PickTheme("default"));
        Assert.Equal("\"default\"", core.Values[ThemeCatalog.ThemeKey]);
        Assert.False(general.PickTheme("default"));
        Assert.True(general.PickAccent("blue"));
        Assert.False(general.PickAccent("blue"));
        Assert.Equal("\"blue\"", core.Values[ThemeCatalog.AccentKey]);
    }

    [Fact]
    public void ThePlaceAndTheForecastAreRead()
    {
        var place = ShellWeatherReader.ParsePlace(
            """{"results":[{"id":745044,"name":"Istanbul","latitude":41.01384,"longitude":28.94966,"country":"Türkiye"}],"generationtime_ms":0.16}""");
        Assert.Equal((41.01384, 28.94966, "Istanbul"), place);
        Assert.Null(ShellWeatherReader.ParsePlace("""{"generationtime_ms":0.1}"""));
        Assert.Null(ShellWeatherReader.ParsePlace("not json"));

        var w = ShellWeatherReader.ParseForecast(
            """{"current":{"time":"2026-12-15T15:30","temperature_2m":8.8,"weather_code":2},"daily":{"time":["2026-12-15"],"temperature_2m_max":[9.0],"temperature_2m_min":[0.8]}}""",
            "Istanbul");
        Assert.Equal(new ShellWeather(8.8, "Partly cloudy", "Istanbul", 9.0, 0.8), w);
        Assert.Null(ShellWeatherReader.ParseForecast("""{"current":{}}""", "X"));
    }

    [Fact]
    public void TheRequestsCarryOnlyTheCityOrThePlace()
    {
        Assert.Equal(
            "https://geocoding-api.open-meteo.com/v1/search?count=1&language=en&format=json&name=New%20York",
            ShellWeatherReader.GeocodeUri("  New York ").AbsoluteUri);
        var forecast = ShellWeatherReader.ForecastUri(41.01384, 28.94966).AbsoluteUri;
        Assert.Contains("latitude=41.0138&longitude=28.9497", forecast, StringComparison.Ordinal);
        Assert.Equal("Thunderstorm", ShellWeatherReader.Condition(95));
        Assert.Equal("", ShellWeatherReader.Condition(7));
    }

    [Fact]
    public void TheWeatherReachesTheHelperWithItsCity()
    {
        var json = ShellActivityJson.Full(ShellDictationPhase.Idle, 0, ShellTimer.None, ShellMedia.None, null, null,
            new ShellWeather(8.8, "Partly cloudy", "Istanbul", 9.0, 0.8));
        Assert.EndsWith(
            "\"weather\":{\"temp_c\":8.8,\"condition\":\"Partly cloudy\",\"city\":\"Istanbul\",\"high_c\":9,\"low_c\":0.8}}",
            json, StringComparison.Ordinal);
    }

    [Fact]
    public void TheCityIsSavedTrimmedAndTheChipsReachTheHelper()
    {
        var store = new InMemoryDesktopShellStore();
        var shell = new DesktopShellSession(store);
        shell.SetWeatherCity("  Istanbul  ");
        Assert.Equal("Istanbul", store.Settings.WeatherCity);
        var back = FileDesktopShellStore.Parse(FileDesktopShellStore.Serialize(store.Settings));
        Assert.Equal("Istanbul", back.WeatherCity);
        Assert.Equal(new string('a', 80), DesktopShellSession.CleanCity(new string('a', 120)));

        using var doc = JsonDocument.Parse(ShellHelperProtocol.Settings(
            DesktopShellSettings.Default with { ShowAiChip = true, ShowTimerChip = false }, dark: true, icons: null));
        var chips = doc.RootElement.GetProperty("top_bar").GetProperty("chips");
        Assert.True(chips.GetProperty("ai").GetBoolean());
        Assert.False(chips.GetProperty("timer").GetBoolean());
    }
}
