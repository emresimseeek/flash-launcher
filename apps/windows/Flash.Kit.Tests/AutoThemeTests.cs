using Flash.Core;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class AutoThemeTests
{
    private sealed class RecordingAutoThemeDriver : IAutoThemeDriver
    {
        public List<(AutoThemeAppearance Target, string? Wallpaper)> Applied { get; } = [];
        public bool ScheduleTicking { get; private set; }
        public int HudUpdates { get; private set; }

        public bool ApplyAppearance(AutoThemeAppearance target, string? wallpaperPath)
        {
            Applied.Add((target, wallpaperPath));
            return true;
        }

        public void SetScheduleTicking(bool active) => ScheduleTicking = active;

        public void UpdateHud() => HudUpdates++;
    }

    [Fact]
    public void SolarCalculator_ComputesAccurateWinterAndSummerSunTimesForIstanbulLondonTokyo()
    {
        Assert.Equal(8, SolarCalculator.Cities.Count);

        var istanbul = SolarCalculator.FindCity("istanbul");
        var istTz = SolarCalculator.ResolveTimeZone(istanbul);
        var istWinter = SolarCalculator.ComputeSunTimes(new DateOnly(2026, 1, 15), istanbul.Latitude, istanbul.Longitude, istTz);
        var istSummer = SolarCalculator.ComputeSunTimes(new DateOnly(2026, 6, 21), istanbul.Latitude, istanbul.Longitude, istTz);
        Assert.InRange(istWinter.Sunrise.Hour, 7, 9);
        Assert.InRange(istWinter.Sunset.Hour, 17, 18);
        Assert.InRange(istSummer.Sunrise.Hour, 5, 6);
        Assert.InRange(istSummer.Sunset.Hour, 20, 21);

        var london = SolarCalculator.FindCity("london");
        var lonTz = SolarCalculator.ResolveTimeZone(london);
        var lonWinter = SolarCalculator.ComputeSunTimes(new DateOnly(2026, 1, 15), london.Latitude, london.Longitude, lonTz);
        var lonSummer = SolarCalculator.ComputeSunTimes(new DateOnly(2026, 6, 21), london.Latitude, london.Longitude, lonTz);
        Assert.InRange(lonWinter.Sunrise.Hour, 7, 8);
        Assert.InRange(lonWinter.Sunset.Hour, 15, 17);
        Assert.InRange(lonSummer.Sunrise.Hour, 4, 5);
        Assert.InRange(lonSummer.Sunset.Hour, 20, 22);

        var tokyo = SolarCalculator.FindCity("tokyo");
        var tyoTz = SolarCalculator.ResolveTimeZone(tokyo);
        var tyoWinter = SolarCalculator.ComputeSunTimes(new DateOnly(2026, 1, 15), tokyo.Latitude, tokyo.Longitude, tyoTz);
        var tyoSummer = SolarCalculator.ComputeSunTimes(new DateOnly(2026, 6, 21), tokyo.Latitude, tokyo.Longitude, tyoTz);
        Assert.InRange(tyoWinter.Sunrise.Hour, 6, 7);
        Assert.InRange(tyoWinter.Sunset.Hour, 16, 17);
        Assert.InRange(tyoSummer.Sunrise.Hour, 4, 5);
        Assert.InRange(tyoSummer.Sunset.Hour, 18, 19);
    }

    [Fact]
    public void DesiredAppearanceAndNextTransition_HandleSolarFixedAndMidnightCrossing()
    {
        var model = new AutoThemeModel(new InMemoryAutoThemeStore());
        var driver = new RecordingAutoThemeDriver();

        // Istanbul summer midday (12:00 UTC = 15:00 TRT) -> Light, next transition = Sunset -> Dark.
        var middayUtc = new DateTimeOffset(2026, 6, 21, 12, 0, 0, TimeSpan.Zero);
        Assert.Equal(AutoThemeAppearance.Light, model.DesiredAppearance(middayUtc));
        var nextFromMidday = model.NextTransition(middayUtc);
        Assert.NotNull(nextFromMidday);
        Assert.Equal(AutoThemeAppearance.Dark, nextFromMidday.Value.Target);

        // Late night (22:00 UTC = 01:00 TRT) -> Dark, next transition = today's Sunrise -> Light.
        var lateNightUtc = new DateTimeOffset(2026, 6, 21, 22, 0, 0, TimeSpan.Zero);
        Assert.Equal(AutoThemeAppearance.Dark, model.DesiredAppearance(lateNightUtc));

        // Midnight-crossing fixed schedule: Light 21:00 -> Dark 06:00 (UTC).
        model.SetMode(AutoThemeScheduleMode.Fixed, driver);
        model.SetFixedHours(lightMinutes: 21 * 60, darkMinutes: 6 * 60, driver);
        Assert.Equal(AutoThemeAppearance.Light, model.DesiredAppearance(new DateTimeOffset(2026, 6, 21, 23, 0, 0, TimeSpan.Zero), TimeZoneInfo.Utc));
        Assert.Equal(AutoThemeAppearance.Light, model.DesiredAppearance(new DateTimeOffset(2026, 6, 22, 2, 0, 0, TimeSpan.Zero), TimeZoneInfo.Utc));
        Assert.Equal(AutoThemeAppearance.Dark, model.DesiredAppearance(new DateTimeOffset(2026, 6, 22, 12, 0, 0, TimeSpan.Zero), TimeZoneInfo.Utc));

        var nextFixed = model.NextTransition(new DateTimeOffset(2026, 6, 21, 23, 0, 0, TimeSpan.Zero), TimeZoneInfo.Utc);
        Assert.NotNull(nextFixed);
        Assert.Equal(AutoThemeAppearance.Dark, nextFixed.Value.Target);
        Assert.Equal(6, nextFixed.Value.At.Hour);
    }

    [Fact]
    public void WallpaperValidationPersistenceAndPrivacyLog_EnforceSafetyAndZeroPathLeakage()
    {
        var dir = Path.Combine(Path.GetTempPath(), $"flash-autotheme-test-{Guid.NewGuid():N}");
        Directory.CreateDirectory(dir);
        try
        {
            var wallPath = Path.Combine(dir, "secret-family-photo.png");
            File.WriteAllBytes(wallPath, [0x89, 0x50, 0x4E, 0x47]);

            Assert.True(AutoThemeModel.ValidateWallpaperPath(wallPath, checkExists: true));
            Assert.False(AutoThemeModel.ValidateWallpaperPath("../escape.png", checkExists: false));
            Assert.False(AutoThemeModel.ValidateWallpaperPath(Path.Combine(dir, "script.exe"), checkExists: false));

            var configPath = Path.Combine(dir, "auto-theme.json");
            var store = new FileAutoThemeStore(configPath);
            var model = new AutoThemeModel(store);
            var driver = new RecordingAutoThemeDriver();

            Assert.True(model.SetWallpaper(AutoThemeAppearance.Light, wallPath, driver, checkExists: true));
            model.SetCity("tokyo", driver);

            // Privacy rule: log line NEVER contains wallpaper file paths.
            var log = model.FormatLogLine(DateTimeOffset.UtcNow);
            Assert.Contains("auto_theme enabled=0 mode=Solar", log);
            Assert.Contains("hasWallpapers=1", log);
            Assert.DoesNotContain("secret-family-photo", log, StringComparison.OrdinalIgnoreCase);

            // Reload from disk.
            var reloaded = new AutoThemeModel(new FileAutoThemeStore(configPath));
            Assert.Equal("tokyo", reloaded.Config.CityId);
            Assert.Equal(wallPath, reloaded.Config.LightWallpaperPath);

            // Corrupt JSON preserved as .corrupt.
            File.WriteAllText(configPath, "{broken!!!");
            var corruptStore = new FileAutoThemeStore(configPath);
            var fallback = corruptStore.Load();
            Assert.False(fallback.Enabled);
            Assert.True(corruptStore.CorruptRecovered);
            Assert.True(File.Exists($"{configPath}.corrupt"));
        }
        finally
        {
            if (Directory.Exists(dir))
            {
                Directory.Delete(dir, recursive: true);
            }
        }
    }

    [Fact]
    public void DisabledScheduleHasZeroTimer_ActionsAndShutdownCleanUp()
    {
        var actions = AutoThemeAction.CreateRowActions();
        Assert.Equal(4, actions.Count);
        Assert.Equal(new Shortcut('Y', Primary: true, Shift: false, Alt: true), actions[0].Shortcut);
        Assert.Equal(AutoThemeActionKind.OpenHud, AutoThemeAction.Match(actions[0]));
        Assert.Equal(AutoThemeActionKind.ToggleSchedule, AutoThemeAction.Match(actions[1]));
        Assert.Equal(AutoThemeActionKind.ApplyLight, AutoThemeAction.Match(actions[2]));
        Assert.Equal(AutoThemeActionKind.ApplyDark, AutoThemeAction.Match(actions[3]));

        var model = new AutoThemeModel(new InMemoryAutoThemeStore());
        var driver = new RecordingAutoThemeDriver();

        // Disabled by default -> 0 timer, EvaluateAndApply does nothing.
        Assert.False(model.Config.Enabled);
        Assert.False(model.EvaluateAndApply(DateTimeOffset.UtcNow, driver));
        Assert.False(driver.ScheduleTicking);
        Assert.Empty(driver.Applied);

        model.SetEnabled(true, driver);
        Assert.True(driver.ScheduleTicking);

        model.Shutdown(driver);
        Assert.False(driver.ScheduleTicking);
    }
}
