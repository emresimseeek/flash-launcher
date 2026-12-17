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

        var withHourly = ShellWeatherReader.ParseForecast(
            """{"current":{"time":"2026-12-15T15:30","temperature_2m":12.4,"weather_code":0},"hourly":{"time":["2026-12-15T16:00","2026-12-15T17:00","2026-12-15T18:00","2026-12-15T19:00","2026-12-15T20:00"],"temperature_2m":[13.1,12.5,11.0,10.2,9.4],"weather_code":[0,1,2,3,61]},"daily":{"time":["2026-12-15"],"temperature_2m_max":[14.0],"temperature_2m_min":[6.0]}}""",
            "Istanbul");
        Assert.NotNull(withHourly?.Hourly);
        Assert.Equal(4, withHourly!.Hourly!.Count);
        Assert.Equal(new ShellWeatherHour("16:00", 13.1, "Clear"), withHourly.Hourly[0]);
        Assert.Equal(new ShellWeatherHour("19:00", 10.2, "Overcast"), withHourly.Hourly[3]);
    }

    [Fact]
    public void TheRequestsCarryOnlyTheCityOrThePlace()
    {
        Assert.Equal(
            "https://geocoding-api.open-meteo.com/v1/search?count=1&language=en&format=json&name=New%20York",
            ShellWeatherReader.GeocodeUri("  New York ").AbsoluteUri);
        var forecast = ShellWeatherReader.ForecastUri(41.01384, 28.94966).AbsoluteUri;
        Assert.Contains("latitude=41.0138&longitude=28.9497", forecast, StringComparison.Ordinal);
        Assert.Contains("hourly=temperature_2m,weather_code", forecast, StringComparison.Ordinal);
        Assert.Contains("forecast_hours=4", forecast, StringComparison.Ordinal);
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
        Assert.True(chips.GetProperty("tray").GetBoolean());
        Assert.False(chips.GetProperty("timer").GetBoolean());
    }

    [Fact]
    public void TrayChipAndCornerPeekDefaultsAndRoundTrip()
    {
        Assert.True(DesktopShellSettings.Default.ShowTrayChip);
        Assert.False(DesktopShellSettings.Default.Dock.TrayPeek);

        var store = new InMemoryDesktopShellStore();
        var shell = new DesktopShellSession(store);
        shell.SetTrayChip(false);
        shell.UpdateDock(d => d with { TrayPeek = true });

        var roundTripped = FileDesktopShellStore.Parse(FileDesktopShellStore.Serialize(store.Settings));
        Assert.False(roundTripped.ShowTrayChip);
        Assert.True(roundTripped.Dock.TrayPeek);

        using var doc = JsonDocument.Parse(ShellHelperProtocol.Settings(roundTripped, dark: true, icons: null));
        Assert.False(doc.RootElement.GetProperty("top_bar").GetProperty("chips").GetProperty("tray").GetBoolean());
        Assert.True(doc.RootElement.GetProperty("dock").GetProperty("tray_peek").GetBoolean());
    }
}
