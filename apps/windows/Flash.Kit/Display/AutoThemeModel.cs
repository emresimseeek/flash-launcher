using System.Globalization;
using System.Text.Json;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Schedule mode for automatic day/night theme and wallpaper switching.</summary>
public enum AutoThemeScheduleMode
{
    /// <summary>Switch automatically using offline NOAA sunrise and sunset times.</summary>
    Solar = 0,

    /// <summary>Switch automatically at fixed local clock hours.</summary>
    Fixed = 1,

    /// <summary>Manual switching only (scheduler inactive).</summary>
    Manual = 2,
}

/// <summary>Target Windows system and app appearance.</summary>
public enum AutoThemeAppearance
{
    /// <summary>Daytime light appearance.</summary>
    Light = 0,

    /// <summary>Nighttime dark appearance.</summary>
    Dark = 1,
}

/// <summary>Next scheduled appearance transition.</summary>
/// <param name="At">Local transition timestamp.</param>
/// <param name="Target">Appearance to apply at <paramref name="At"/>.</param>
public readonly record struct AutoThemeTransition(DateTimeOffset At, AutoThemeAppearance Target);

/// <summary>Integer screen bounds in physical pixels.</summary>
/// <param name="X">Left edge in pixels.</param>
/// <param name="Y">Top edge in pixels.</param>
/// <param name="Width">Width in pixels.</param>
/// <param name="Height">Height in pixels.</param>
public readonly record struct AutoThemeBounds(int X, int Y, int Width, int Height);

/// <summary>Persisted configuration for Auto Theme &amp; Wallpaper Switcher.</summary>
public sealed record AutoThemeConfig(
    bool Enabled,
    AutoThemeScheduleMode Mode,
    string CityId,
    int FixedLightMinutes,
    int FixedDarkMinutes,
    string? LightWallpaperPath,
    string? DarkWallpaperPath)
{
    /// <summary>Default off configuration using Istanbul solar schedule and 07:00/19:00 fixed fallback.</summary>
    public static AutoThemeConfig Default { get; } = new(
        Enabled: false,
        Mode: AutoThemeScheduleMode.Solar,
        CityId: "istanbul",
        FixedLightMinutes: 7 * 60,
        FixedDarkMinutes: 19 * 60,
        LightWallpaperPath: null,
        DarkWallpaperPath: null);
}

/// <summary>Constants for Auto Theme HUD geometry and scheduling.</summary>
public static class AutoThemeMetrics
{
    /// <summary>Default HUD window width in DIPs.</summary>
    public const double WindowWidthDip = 440.0;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const double WindowHeightDip = 360.0;

    /// <summary>Screen edge margin in DIPs.</summary>
    public const double MarginDip = 16.0;

    /// <summary>Scheduler check interval in milliseconds when enabled (60s; 0 timers when disabled).</summary>
    public const int ScheduleTickIntervalMs = 60_000;
}

/// <summary>Reflection-free persistence seam for <see cref="AutoThemeConfig"/>.</summary>
public interface IAutoThemeStore
{
    /// <summary>Loads persisted configuration (falling back to defaults if absent or corrupt).</summary>
    AutoThemeConfig Load();

    /// <summary>Persists updated configuration.</summary>
    void Save(AutoThemeConfig config);
}

/// <summary>In-memory store used for headless unit tests and memory-store test runs.</summary>
public sealed class InMemoryAutoThemeStore : IAutoThemeStore
{
    private AutoThemeConfig _config = AutoThemeConfig.Default;

    /// <summary>Number of save operations performed.</summary>
    public int SaveCount { get; private set; }

    /// <inheritdoc />
    public AutoThemeConfig Load() => _config;

    /// <inheritdoc />
    public void Save(AutoThemeConfig config)
    {
        _config = config;
        SaveCount++;
    }
}

/// <summary>
/// NativeAOT reflection-free atomic JSON file store for <see cref="AutoThemeConfig"/>.
/// Writes via temp file + atomic move and preserves corrupt JSON files as <c>.corrupt</c>.
/// </summary>
public sealed class FileAutoThemeStore : IAutoThemeStore
{
    private readonly string _filePath;

    /// <summary>Creates a store backed by <paramref name="filePath"/>.</summary>
    public FileAutoThemeStore(string filePath)
    {
        _filePath = filePath;
    }

    /// <summary>True when the most recent <see cref="Load"/> detected and preserved a corrupt JSON file.</summary>
    public bool CorruptRecovered { get; private set; }

    /// <inheritdoc />
    public AutoThemeConfig Load()
    {
        CorruptRecovered = false;
        if (!File.Exists(_filePath))
        {
            return AutoThemeConfig.Default;
        }
        try
        {
            var bytes = File.ReadAllBytes(_filePath);
            using var doc = JsonDocument.Parse(bytes);
            if (doc.RootElement.ValueKind != JsonValueKind.Object)
            {
                PreserveCorruptFile();
                return AutoThemeConfig.Default;
            }
            var root = doc.RootElement;
            var enabled = root.TryGetProperty("enabled", out var en) && en.ValueKind == JsonValueKind.True;
            var modeStr = root.TryGetProperty("mode", out var md) && md.ValueKind == JsonValueKind.String ? md.GetString() : "Solar";
            var mode = Enum.TryParse<AutoThemeScheduleMode>(modeStr, ignoreCase: true, out var parsedMode)
                ? parsedMode
                : AutoThemeScheduleMode.Solar;
            var cityId = root.TryGetProperty("cityId", out var ct) && ct.ValueKind == JsonValueKind.String
                ? SolarCalculator.FindCity(ct.GetString()).Id
                : AutoThemeConfig.Default.CityId;
            var lightMin = root.TryGetProperty("fixedLightMinutes", out var lm) && lm.TryGetInt32(out var lVal)
                ? AutoThemeModel.ClampMinutesOfDay(lVal)
                : AutoThemeConfig.Default.FixedLightMinutes;
            var darkMin = root.TryGetProperty("fixedDarkMinutes", out var dm) && dm.TryGetInt32(out var dVal)
                ? AutoThemeModel.ClampMinutesOfDay(dVal)
                : AutoThemeConfig.Default.FixedDarkMinutes;
            var lightWall = root.TryGetProperty("lightWallpaperPath", out var lw) && lw.ValueKind == JsonValueKind.String
                ? lw.GetString()
                : null;
            var darkWall = root.TryGetProperty("darkWallpaperPath", out var dw) && dw.ValueKind == JsonValueKind.String
                ? dw.GetString()
                : null;

            return new AutoThemeConfig(
                Enabled: enabled,
                Mode: mode,
                CityId: cityId,
                FixedLightMinutes: lightMin,
                FixedDarkMinutes: darkMin,
                LightWallpaperPath: string.IsNullOrWhiteSpace(lightWall) ? null : lightWall,
                DarkWallpaperPath: string.IsNullOrWhiteSpace(darkWall) ? null : darkWall);
        }
        catch (JsonException)
        {
            PreserveCorruptFile();
            return AutoThemeConfig.Default;
        }
        catch (IOException)
        {
            return AutoThemeConfig.Default;
        }
    }

    /// <inheritdoc />
    public void Save(AutoThemeConfig config)
    {
        var dir = Path.GetDirectoryName(_filePath);
        if (!string.IsNullOrEmpty(dir))
        {
            Directory.CreateDirectory(dir);
        }
        var tmpPath = $"{_filePath}.tmp.{Guid.NewGuid():N}";
        try
        {
            using (var stream = new FileStream(tmpPath, FileMode.Create, FileAccess.Write, FileShare.None))
            using (var writer = new Utf8JsonWriter(stream, new JsonWriterOptions { Indented = true }))
            {
                writer.WriteStartObject();
                writer.WriteBoolean("enabled", config.Enabled);
                writer.WriteString("mode", config.Mode.ToString());
                writer.WriteString("cityId", config.CityId);
                writer.WriteNumber("fixedLightMinutes", config.FixedLightMinutes);
                writer.WriteNumber("fixedDarkMinutes", config.FixedDarkMinutes);
                if (!string.IsNullOrWhiteSpace(config.LightWallpaperPath))
                {
                    writer.WriteString("lightWallpaperPath", config.LightWallpaperPath);
                }
                if (!string.IsNullOrWhiteSpace(config.DarkWallpaperPath))
                {
                    writer.WriteString("darkWallpaperPath", config.DarkWallpaperPath);
                }
                writer.WriteEndObject();
                writer.Flush();
            }
            File.Move(tmpPath, _filePath, overwrite: true);
        }
        finally
        {
            if (File.Exists(tmpPath))
            {
                try
                {
                    File.Delete(tmpPath);
                }
                catch (IOException)
                {
                }
            }
        }
    }

    private void PreserveCorruptFile()
    {
        CorruptRecovered = true;
        var backupPath = $"{_filePath}.corrupt";
        try
        {
            if (!File.Exists(backupPath))
            {
                File.Move(_filePath, backupPath, overwrite: false);
            }
        }
        catch (IOException)
        {
        }
    }
}

/// <summary>Actions exposed in the Flash Actions Panel for Auto Theme.</summary>
public enum AutoThemeActionKind
{
    /// <summary>Open or hide the Auto Theme &amp; Wallpaper HUD.</summary>
    OpenHud = 0,

    /// <summary>Toggle automatic scheduled theme switching on or off.</summary>
    ToggleSchedule = 1,

    /// <summary>Apply Light theme and optional Light wallpaper immediately.</summary>
    ApplyLight = 2,

    /// <summary>Apply Dark theme and optional Dark wallpaper immediately.</summary>
    ApplyDark = 3,
}

/// <summary>Row actions and shortcut definitions for Auto Theme.</summary>
public static class AutoThemeAction
{
    private const string OpenIcon = "flash.auto_theme.open";
    private const string ToggleIcon = "flash.auto_theme.toggle";
    private const string LightIcon = "flash.auto_theme.light";
    private const string DarkIcon = "flash.auto_theme.dark";

    /// <summary>Creates the synthetic actions-panel entries for Auto Theme.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('Y', Primary: true, Shift: false, Alt: true),
                Title: "Auto Theme",
                Footer: "Auto Theme",
                NamesFrontApp: false,
                Icon: OpenIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Auto Theme: Toggle Schedule",
                Footer: "Toggle",
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Auto Theme: Apply Light",
                Footer: "Light",
                NamesFrontApp: false,
                Icon: LightIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Auto Theme: Apply Dark",
                Footer: "Dark",
                NamesFrontApp: false,
                Icon: DarkIcon),
        };

    /// <summary>Matches a <see cref="RowAction"/> to its <see cref="AutoThemeActionKind"/>.</summary>
    public static AutoThemeActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            OpenIcon => AutoThemeActionKind.OpenHud,
            ToggleIcon => AutoThemeActionKind.ToggleSchedule,
            LightIcon => AutoThemeActionKind.ApplyLight,
            DarkIcon => AutoThemeActionKind.ApplyDark,
            _ => null,
        };
}

/// <summary>Platform driver seam for headless Auto Theme tests and the Windows registry/wallpaper driver.</summary>
public interface IAutoThemeDriver
{
    /// <summary>Applies the requested appearance and optional validated wallpaper path.</summary>
    bool ApplyAppearance(AutoThemeAppearance target, string? wallpaperPath);

    /// <summary>Enables or disables the periodic schedule timer (must be false when disabled).</summary>
    void SetScheduleTicking(bool active);

    /// <summary>Refreshes the HUD window if visible.</summary>
    void UpdateHud();
}

/// <summary>
/// Pure headless model for Automatic Solar/Scheduled Day-Night Theme &amp; Wallpaper Switcher.
/// Computes desired appearance, next transitions across midnight, validates wallpaper paths,
/// and never logs file paths.
/// </summary>
public sealed class AutoThemeModel
{
    private static readonly string[] _allowedExtensions = [".png", ".jpg", ".jpeg", ".bmp", ".webp"];
    private readonly IAutoThemeStore _store;

    /// <summary>Creates a model loaded from <paramref name="store"/>.</summary>
    public AutoThemeModel(IAutoThemeStore store)
    {
        _store = store;
        Config = store.Load();
    }

    /// <summary>Current persisted configuration.</summary>
    public AutoThemeConfig Config { get; private set; }

    /// <summary>Most recently applied appearance, if any.</summary>
    public AutoThemeAppearance? LastApplied { get; private set; }

    /// <summary>Active built-in city for NOAA solar calculations.</summary>
    public SolarCity City => SolarCalculator.FindCity(Config.CityId);

    /// <summary>Clamps minutes-of-day into <c>0..=1439</c>.</summary>
    public static int ClampMinutesOfDay(int minutes) => Math.Clamp(minutes, 0, (24 * 60) - 1);

    /// <summary>
    /// Validates a wallpaper file path, rejecting <c>..</c> traversal, unsupported extensions,
    /// and (when <paramref name="checkExists"/> is true) missing files.
    /// </summary>
    public static bool ValidateWallpaperPath(string? path, bool checkExists = true)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            return false;
        }
        var trimmed = path.Trim();
        if (trimmed.Contains("..", StringComparison.Ordinal))
        {
            return false;
        }
        var ext = Path.GetExtension(trimmed);
        if (string.IsNullOrEmpty(ext)
            || !_allowedExtensions.Any(e => string.Equals(e, ext, StringComparison.OrdinalIgnoreCase)))
        {
            return false;
        }
        return !checkExists || File.Exists(trimmed);
    }

    /// <summary>Computes today's NOAA sunrise and sunset for the selected city.</summary>
    public SunTimes TodaySunTimes(DateTimeOffset utcNow, TimeZoneInfo? tzOverride = null)
    {
        var city = City;
        var tz = tzOverride ?? SolarCalculator.ResolveTimeZone(city);
        var local = TimeZoneInfo.ConvertTime(utcNow.ToUniversalTime(), tz);
        return SolarCalculator.ComputeSunTimes(DateOnly.FromDateTime(local.DateTime), city.Latitude, city.Longitude, tz);
    }

    /// <summary>Determines the desired Light/Dark appearance at <paramref name="utcNow"/>.</summary>
    public AutoThemeAppearance DesiredAppearance(DateTimeOffset utcNow, TimeZoneInfo? tzOverride = null)
    {
        if (Config.Mode == AutoThemeScheduleMode.Manual)
        {
            return LastApplied ?? AutoThemeAppearance.Dark;
        }

        var city = City;
        var tz = tzOverride ?? SolarCalculator.ResolveTimeZone(city);
        var local = TimeZoneInfo.ConvertTime(utcNow.ToUniversalTime(), tz);

        if (Config.Mode == AutoThemeScheduleMode.Solar)
        {
            var sun = SolarCalculator.ComputeSunTimes(DateOnly.FromDateTime(local.DateTime), city.Latitude, city.Longitude, tz);
            return local >= sun.Sunrise && local < sun.Sunset
                ? AutoThemeAppearance.Light
                : AutoThemeAppearance.Dark;
        }

        var nowMin = (local.Hour * 60) + local.Minute;
        var lightMin = ClampMinutesOfDay(Config.FixedLightMinutes);
        var darkMin = ClampMinutesOfDay(Config.FixedDarkMinutes);

        if (lightMin == darkMin)
        {
            return AutoThemeAppearance.Dark;
        }
        if (lightMin < darkMin)
        {
            return nowMin >= lightMin && nowMin < darkMin
                ? AutoThemeAppearance.Light
                : AutoThemeAppearance.Dark;
        }
        // Midnight-crossing schedule (e.g. Light 20:00 -> Dark 06:00).
        return nowMin >= lightMin || nowMin < darkMin
            ? AutoThemeAppearance.Light
            : AutoThemeAppearance.Dark;
    }

    /// <summary>Computes the next scheduled appearance transition after <paramref name="utcNow"/> (midnight-safe).</summary>
    public AutoThemeTransition? NextTransition(DateTimeOffset utcNow, TimeZoneInfo? tzOverride = null)
    {
        if (Config.Mode == AutoThemeScheduleMode.Manual)
        {
            return null;
        }

        var city = City;
        var tz = tzOverride ?? SolarCalculator.ResolveTimeZone(city);
        var local = TimeZoneInfo.ConvertTime(utcNow.ToUniversalTime(), tz);
        var today = DateOnly.FromDateTime(local.DateTime);
        var tomorrow = today.AddDays(1);

        if (Config.Mode == AutoThemeScheduleMode.Solar)
        {
            var sunToday = SolarCalculator.ComputeSunTimes(today, city.Latitude, city.Longitude, tz);
            if (local < sunToday.Sunrise)
            {
                return new AutoThemeTransition(sunToday.Sunrise, AutoThemeAppearance.Light);
            }
            if (local < sunToday.Sunset)
            {
                return new AutoThemeTransition(sunToday.Sunset, AutoThemeAppearance.Dark);
            }
            var sunTomorrow = SolarCalculator.ComputeSunTimes(tomorrow, city.Latitude, city.Longitude, tz);
            return new AutoThemeTransition(sunTomorrow.Sunrise, AutoThemeAppearance.Light);
        }

        var lightToday = LocalDateAtMinutes(today, ClampMinutesOfDay(Config.FixedLightMinutes), tz);
        var darkToday = LocalDateAtMinutes(today, ClampMinutesOfDay(Config.FixedDarkMinutes), tz);
        var lightTomorrow = LocalDateAtMinutes(tomorrow, ClampMinutesOfDay(Config.FixedLightMinutes), tz);
        var darkTomorrow = LocalDateAtMinutes(tomorrow, ClampMinutesOfDay(Config.FixedDarkMinutes), tz);

        var candidates = new[]
        {
            new AutoThemeTransition(lightToday, AutoThemeAppearance.Light),
            new AutoThemeTransition(darkToday, AutoThemeAppearance.Dark),
            new AutoThemeTransition(lightTomorrow, AutoThemeAppearance.Light),
            new AutoThemeTransition(darkTomorrow, AutoThemeAppearance.Dark),
        };
        return candidates.Where(c => c.At > local).OrderBy(c => c.At).First();
    }

    /// <summary>Enables or disables scheduled theme switching (0 timers when disabled).</summary>
    public void SetEnabled(bool enabled, IAutoThemeDriver driver)
    {
        Config = Config with { Enabled = enabled };
        _store.Save(Config);
        driver.SetScheduleTicking(enabled && Config.Mode != AutoThemeScheduleMode.Manual);
        driver.UpdateHud();
    }

    /// <summary>Updates the schedule mode and synchronizes timer state.</summary>
    public void SetMode(AutoThemeScheduleMode mode, IAutoThemeDriver driver)
    {
        var enabled = mode != AutoThemeScheduleMode.Manual && Config.Enabled;
        Config = Config with { Mode = mode, Enabled = mode != AutoThemeScheduleMode.Manual && (Config.Enabled || mode != AutoThemeScheduleMode.Manual) };
        if (mode == AutoThemeScheduleMode.Manual)
        {
            Config = Config with { Enabled = false };
        }
        _store.Save(Config);
        driver.SetScheduleTicking(Config.Enabled && Config.Mode != AutoThemeScheduleMode.Manual);
        driver.UpdateHud();
    }

    /// <summary>Updates the selected solar city.</summary>
    public void SetCity(string cityId, IAutoThemeDriver? driver = null)
    {
        Config = Config with { CityId = SolarCalculator.FindCity(cityId).Id };
        _store.Save(Config);
        driver?.UpdateHud();
    }

    /// <summary>Updates fixed schedule light/dark minutes-of-day.</summary>
    public void SetFixedHours(int lightMinutes, int darkMinutes, IAutoThemeDriver? driver = null)
    {
        Config = Config with
        {
            FixedLightMinutes = ClampMinutesOfDay(lightMinutes),
            FixedDarkMinutes = ClampMinutesOfDay(darkMinutes),
        };
        _store.Save(Config);
        driver?.UpdateHud();
    }

    /// <summary>Sets or clears a validated Light or Dark wallpaper path.</summary>
    public bool SetWallpaper(AutoThemeAppearance target, string? path, IAutoThemeDriver? driver = null, bool checkExists = true)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            Config = target == AutoThemeAppearance.Light
                ? Config with { LightWallpaperPath = null }
                : Config with { DarkWallpaperPath = null };
            _store.Save(Config);
            driver?.UpdateHud();
            return true;
        }
        if (!ValidateWallpaperPath(path, checkExists))
        {
            return false;
        }
        Config = target == AutoThemeAppearance.Light
            ? Config with { LightWallpaperPath = path.Trim() }
            : Config with { DarkWallpaperPath = path.Trim() };
        _store.Save(Config);
        driver?.UpdateHud();
        return true;
    }

    /// <summary>Applies <paramref name="target"/> appearance and optional validated wallpaper immediately.</summary>
    public bool ApplyNow(AutoThemeAppearance target, IAutoThemeDriver driver, bool checkWallpaperExists = true)
    {
        var rawWall = target == AutoThemeAppearance.Light
            ? Config.LightWallpaperPath
            : Config.DarkWallpaperPath;
        var validWall = ValidateWallpaperPath(rawWall, checkWallpaperExists) ? rawWall : null;
        if (!driver.ApplyAppearance(target, validWall))
        {
            return false;
        }
        LastApplied = target;
        driver.UpdateHud();
        return true;
    }

    /// <summary>Evaluates the schedule and applies the appearance when it differs from <see cref="LastApplied"/>.</summary>
    public bool EvaluateAndApply(DateTimeOffset utcNow, IAutoThemeDriver driver, TimeZoneInfo? tzOverride = null)
    {
        if (!Config.Enabled || Config.Mode == AutoThemeScheduleMode.Manual)
        {
            driver.SetScheduleTicking(false);
            return false;
        }
        var desired = DesiredAppearance(utcNow, tzOverride);
        if (LastApplied == desired)
        {
            return false;
        }
        return ApplyNow(desired, driver);
    }

    /// <summary>Stops the scheduler timer on application shutdown.</summary>
    public void Shutdown(IAutoThemeDriver? driver) => driver?.SetScheduleTicking(false);

    /// <summary>Formats a privacy-safe diagnostic log line (NEVER includes any file paths).</summary>
    public string FormatLogLine(DateTimeOffset utcNow)
    {
        var target = LastApplied ?? DesiredAppearance(utcNow);
        var hasWalls = (!string.IsNullOrWhiteSpace(Config.LightWallpaperPath) ? 1 : 0)
            + (!string.IsNullOrWhiteSpace(Config.DarkWallpaperPath) ? 1 : 0);
        return $"auto_theme enabled={(Config.Enabled ? 1 : 0)} mode={Config.Mode} target={target} hasWallpapers={hasWalls}";
    }

    /// <summary>Formats a concise UI status summary.</summary>
    public string FormatSummary(DateTimeOffset utcNow)
    {
        var target = LastApplied ?? DesiredAppearance(utcNow);
        var modeLabel = Config.Enabled ? Config.Mode.ToString() : "Off";
        return $"Auto Theme \u00B7 {modeLabel} \u00B7 {target}";
    }

    /// <summary>Formats a local timestamp as <c>HH:mm</c>.</summary>
    public static string FormatClock(DateTimeOffset time) =>
        time.ToString("HH:mm", CultureInfo.InvariantCulture);

    /// <summary>Computes top-right HUD window bounds inside <paramref name="workArea"/>.</summary>
    public static AutoThemeBounds TopRightBounds(AutoThemeBounds workArea, double scale)
    {
        var safeScale = scale > 0.0 && !double.IsNaN(scale) && !double.IsInfinity(scale) ? scale : 1.0;
        var margin = (int)Math.Round(AutoThemeMetrics.MarginDip * safeScale);
        var w = Math.Min((int)Math.Round(AutoThemeMetrics.WindowWidthDip * safeScale), Math.Max(320, workArea.Width - (margin * 2)));
        var h = Math.Min((int)Math.Round(AutoThemeMetrics.WindowHeightDip * safeScale), Math.Max(260, workArea.Height - (margin * 2)));
        var x = workArea.X + workArea.Width - w - margin;
        var y = workArea.Y + margin;
        return new AutoThemeBounds(x, y, w, h);
    }

    private static DateTimeOffset LocalDateAtMinutes(DateOnly date, int minutes, TimeZoneInfo tz)
    {
        var dt = new DateTime(date.Year, date.Month, date.Day, minutes / 60, minutes % 60, 0, DateTimeKind.Unspecified);
        return new DateTimeOffset(dt, tz.GetUtcOffset(dt));
    }
}
