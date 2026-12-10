using System.Globalization;
using System.Text;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Built-in team timezone presets for the Floating World Clock Strip HUD.</summary>
public enum WorldClockPreset
{
    /// <summary>Global remote team: Istanbul, London, New York, San Francisco.</summary>
    GlobalRemote = 0,

    /// <summary>Europe and US East: Istanbul, Berlin, London, New York.</summary>
    EuropeUS = 1,

    /// <summary>Istanbul and APAC: Istanbul, Singapore, Tokyo, Sydney.</summary>
    IstanbulAPAC = 2,
}

/// <summary>Pinned city timezone specification with both IANA and Windows timezone IDs.</summary>
/// <param name="Code">3-letter city code (e.g. <c>"IST"</c>, <c>"NYC"</c>).</param>
/// <param name="Name">Human-readable city name.</param>
/// <param name="IanaId">IANA timezone identifier (e.g. <c>"Europe/Istanbul"</c>).</param>
/// <param name="WindowsId">Windows timezone identifier fallback (e.g. <c>"Turkey Standard Time"</c>).</param>
public sealed record WorldClockCity(string Code, string Name, string IanaId, string WindowsId);

/// <summary>Evaluated local time snapshot for one pinned city.</summary>
/// <param name="Code">3-letter city code.</param>
/// <param name="Name">City name.</param>
/// <param name="LocalTime">Converted local time with exact DST-aware UTC offset.</param>
/// <param name="FormattedTime">Formatted time string (<c>24h</c> or <c>12h</c>).</param>
/// <param name="DayDeltaBadge">Day offset badge relative to the first pinned city (<c>"+1d"</c>, <c>"-1d"</c>, or <c>""</c>).</param>
/// <param name="UtcOffsetLabel">Compact UTC offset label (e.g. <c>"UTC+3"</c>, <c>"UTC-4"</c>).</param>
/// <param name="IsWorkingHours">True when local hour is within <c>09:00..18:00</c>.</param>
public sealed record WorldClockCitySnapshot(
    string Code,
    string Name,
    DateTimeOffset LocalTime,
    string FormattedTime,
    string DayDeltaBadge,
    string UtcOffsetLabel,
    bool IsWorkingHours);

/// <summary>Complete evaluated snapshot across all pinned cities.</summary>
/// <param name="ReferenceTimeUtc">Effective UTC instant (<c>utcNow + ScrubOffsetMinutes</c>).</param>
/// <param name="ScrubOffsetMinutes">Active scrubber offset in minutes (<c>-720..=+720</c>).</param>
/// <param name="Use24Hour">True for 24-hour formatting, false for 12-hour AM/PM.</param>
/// <param name="Preset">Active team preset.</param>
/// <param name="Cities">Evaluated city snapshots.</param>
/// <param name="AllInWorkingHours">True when every pinned city is within <c>09:00..18:00</c>.</param>
public sealed record WorldClockSnapshot(
    DateTimeOffset ReferenceTimeUtc,
    int ScrubOffsetMinutes,
    bool Use24Hour,
    WorldClockPreset Preset,
    IReadOnlyList<WorldClockCitySnapshot> Cities,
    bool AllInWorkingHours);

/// <summary>Integer screen bounds in physical pixels.</summary>
/// <param name="X">Left edge in pixels.</param>
/// <param name="Y">Top edge in pixels.</param>
/// <param name="Width">Width in pixels.</param>
/// <param name="Height">Height in pixels.</param>
public readonly record struct WorldClockBounds(int X, int Y, int Width, int Height);

/// <summary>Constants, limits, and built-in city catalog for the World Clock Strip HUD.</summary>
public static class WorldClockMetrics
{
    /// <summary>Maximum number of pinned cities on the strip.</summary>
    public const int MaxCities = 6;

    /// <summary>Minimum scrubber offset in minutes (-12 hours).</summary>
    public const int MinScrubMinutes = -720;

    /// <summary>Maximum scrubber offset in minutes (+12 hours).</summary>
    public const int MaxScrubMinutes = 720;

    /// <summary>Scrubber step increment in minutes.</summary>
    public const int ScrubStepMinutes = 15;

    /// <summary>Start of local working hours (inclusive, 09:00).</summary>
    public const int WorkStartHour = 9;

    /// <summary>End of local working hours (exclusive, 18:00).</summary>
    public const int WorkEndHour = 18;

    /// <summary>Default strip window width in DIPs.</summary>
    public const double WindowWidthDip = 680.0;

    /// <summary>Default strip window height in DIPs.</summary>
    public const double WindowHeightDip = 176.0;

    /// <summary>Top margin in DIPs.</summary>
    public const double MarginDip = 16.0;

    /// <summary>Lightweight refresh interval in milliseconds while visible (0 timers when hidden).</summary>
    public const int RefreshIntervalMs = 15_000;

    /// <summary>Istanbul city specification.</summary>
    public static readonly WorldClockCity Istanbul = new("IST", "Istanbul", "Europe/Istanbul", "Turkey Standard Time");

    /// <summary>London city specification.</summary>
    public static readonly WorldClockCity London = new("LON", "London", "Europe/London", "GMT Standard Time");

    /// <summary>New York city specification.</summary>
    public static readonly WorldClockCity NewYork = new("NYC", "New York", "America/New_York", "Eastern Standard Time");

    /// <summary>San Francisco city specification.</summary>
    public static readonly WorldClockCity SanFrancisco = new("SFO", "San Francisco", "America/Los_Angeles", "Pacific Standard Time");

    /// <summary>Berlin city specification.</summary>
    public static readonly WorldClockCity Berlin = new("BER", "Berlin", "Europe/Berlin", "W. Europe Standard Time");

    /// <summary>Singapore city specification.</summary>
    public static readonly WorldClockCity Singapore = new("SIN", "Singapore", "Asia/Singapore", "Singapore Standard Time");

    /// <summary>Tokyo city specification.</summary>
    public static readonly WorldClockCity Tokyo = new("TYO", "Tokyo", "Asia/Tokyo", "Tokyo Standard Time");

    /// <summary>Sydney city specification.</summary>
    public static readonly WorldClockCity Sydney = new("SYD", "Sydney", "Australia/Sydney", "AUS Eastern Standard Time");
}

/// <summary>Actions exposed in the Flash Actions Panel for the World Clock Strip.</summary>
public enum WorldClockActionKind
{
    /// <summary>Show or hide the Floating World Clock Strip HUD.</summary>
    ToggleStrip = 0,

    /// <summary>Copy the current multi-city team time summary to the clipboard.</summary>
    CopyTimes = 1,
}

/// <summary>Row actions and shortcut definitions for the World Clock Strip HUD.</summary>
public static class WorldClockAction
{
    private const string ToggleIcon = "flash.world_clock.toggle";
    private const string CopyIcon = "flash.world_clock.copy";

    /// <summary>Creates the synthetic actions-panel entries for the World Clock Strip.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('G', Primary: true, Shift: false, Alt: true),
                Title: "World Clock Strip",
                Footer: "World Clock",
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Copy World Clock Times",
                Footer: "Copy Times",
                NamesFrontApp: false,
                Icon: CopyIcon),
        };

    /// <summary>Matches a <see cref="RowAction"/> to its <see cref="WorldClockActionKind"/>.</summary>
    public static WorldClockActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon => WorldClockActionKind.ToggleStrip,
            CopyIcon => WorldClockActionKind.CopyTimes,
            _ => null,
        };
}

/// <summary>Platform driver seam for headless World Clock tests and the WinUI 3 strip controller.</summary>
public interface IWorldClockDriver
{
    /// <summary>Shows the floating strip window.</summary>
    void ShowHud();

    /// <summary>Refreshes the strip window with updated city times and controls.</summary>
    void UpdateHud();

    /// <summary>Hides the floating strip window.</summary>
    void HideHud();

    /// <summary>Enables or disables the refresh timer (must be false whenever hidden).</summary>
    void SetRefreshing(bool active);
}

/// <summary>
/// Pure headless engine for the Floating World Clock &amp; Team Timezone Scrubber Strip HUD.
/// Uses real DST-aware <see cref="TimeZoneInfo"/> conversions, supports 3 team presets (up to 6 cities),
/// -12h..+12h 15-minute scrubbing, working-hours overlap detection, and clean clipboard export.
/// </summary>
public sealed class WorldClockModel
{
    private readonly List<WorldClockCity> _cities = [];

    /// <summary>Creates a model initialized to the <see cref="WorldClockPreset.GlobalRemote"/> preset.</summary>
    public WorldClockModel()
    {
        ApplyPresetCities(WorldClockPreset.GlobalRemote);
    }

    /// <summary>Active team preset.</summary>
    public WorldClockPreset Preset { get; private set; } = WorldClockPreset.GlobalRemote;

    /// <summary>Pinned cities currently shown on the strip (at most 6).</summary>
    public IReadOnlyList<WorldClockCity> Cities => _cities;

    /// <summary>Active meeting scrubber offset in minutes (<c>-720..=+720</c>).</summary>
    public int ScrubOffsetMinutes { get; private set; }

    /// <summary>True for 24-hour clock format; false for 12-hour AM/PM format.</summary>
    public bool Use24Hour { get; private set; } = true;

    /// <summary>True while the strip HUD is visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Clamps scrub offset minutes into <c>-720..=+720</c>.</summary>
    public static int ClampScrubMinutes(int minutes) =>
        Math.Clamp(minutes, WorldClockMetrics.MinScrubMinutes, WorldClockMetrics.MaxScrubMinutes);

    /// <summary>Snaps scrub minutes to the nearest 15-minute step inside <c>-720..=+720</c>.</summary>
    public static int SnapScrubMinutes(int minutes)
    {
        var clamped = ClampScrubMinutes(minutes);
        var step = WorldClockMetrics.ScrubStepMinutes;
        var snapped = (int)Math.Round((double)clamped / step) * step;
        return ClampScrubMinutes(snapped);
    }

    /// <summary>Returns the display title for a built-in team preset.</summary>
    public static string PresetLabel(WorldClockPreset preset) =>
        preset switch
        {
            WorldClockPreset.GlobalRemote => "Global Remote",
            WorldClockPreset.EuropeUS => "Europe + US",
            WorldClockPreset.IstanbulAPAC => "Istanbul + APAC",
            _ => "Global Remote",
        };

    /// <summary>Resolves a real <see cref="TimeZoneInfo"/> trying IANA ID first, then Windows ID, then UTC.</summary>
    public static TimeZoneInfo ResolveTimeZone(string ianaId, string windowsId)
    {
        if (!string.IsNullOrWhiteSpace(ianaId))
        {
            try
            {
                return TimeZoneInfo.FindSystemTimeZoneById(ianaId);
            }
            catch (TimeZoneNotFoundException)
            {
            }
            catch (InvalidTimeZoneException)
            {
            }
        }
        if (!string.IsNullOrWhiteSpace(windowsId))
        {
            try
            {
                return TimeZoneInfo.FindSystemTimeZoneById(windowsId);
            }
            catch (TimeZoneNotFoundException)
            {
            }
            catch (InvalidTimeZoneException)
            {
            }
        }
        return TimeZoneInfo.Utc;
    }

    /// <summary>Applies one of the 3 built-in team presets.</summary>
    public void ApplyPreset(WorldClockPreset preset, IWorldClockDriver? driver = null)
    {
        ApplyPresetCities(preset);
        driver?.UpdateHud();
    }

    /// <summary>Cycles through the 3 built-in team presets.</summary>
    public WorldClockPreset CyclePreset(IWorldClockDriver? driver = null)
    {
        var next = Preset switch
        {
            WorldClockPreset.GlobalRemote => WorldClockPreset.EuropeUS,
            WorldClockPreset.EuropeUS => WorldClockPreset.IstanbulAPAC,
            _ => WorldClockPreset.GlobalRemote,
        };
        ApplyPreset(next, driver);
        return next;
    }

    /// <summary>Replaces pinned cities with up to 6 entries.</summary>
    public void SetCities(IEnumerable<WorldClockCity> cities, IWorldClockDriver? driver = null)
    {
        _cities.Clear();
        foreach (var city in cities)
        {
            if (_cities.Count >= WorldClockMetrics.MaxCities)
            {
                break;
            }
            _cities.Add(city);
        }
        driver?.UpdateHud();
    }

    /// <summary>Sets the meeting time scrubber offset in minutes (snapped to 15-minute increments, clamped to -720..+720).</summary>
    public int SetScrubOffsetMinutes(int minutes, IWorldClockDriver? driver = null)
    {
        ScrubOffsetMinutes = SnapScrubMinutes(minutes);
        driver?.UpdateHud();
        return ScrubOffsetMinutes;
    }

    /// <summary>Resets the meeting scrubber back to the current live time (<c>0</c>).</summary>
    public void ResetScrub(IWorldClockDriver? driver = null)
    {
        ScrubOffsetMinutes = 0;
        driver?.UpdateHud();
    }

    /// <summary>Toggles between 24-hour and 12-hour clock formats.</summary>
    public bool Toggle24Hour(IWorldClockDriver? driver = null)
    {
        Use24Hour = !Use24Hour;
        driver?.UpdateHud();
        return Use24Hour;
    }

    /// <summary>Shows the strip and starts lightweight refresh ticking.</summary>
    public void Show(IWorldClockDriver driver)
    {
        IsVisible = true;
        driver.ShowHud();
        driver.SetRefreshing(true);
    }

    /// <summary>Hides the strip and stops refresh ticking (0 timers / 0 CPU when hidden).</summary>
    public void Hide(IWorldClockDriver driver)
    {
        IsVisible = false;
        driver.SetRefreshing(false);
        driver.HideHud();
    }

    /// <summary>Toggles strip visibility.</summary>
    public bool Toggle(IWorldClockDriver driver)
    {
        if (IsVisible)
        {
            Hide(driver);
            return false;
        }
        Show(driver);
        return true;
    }

    /// <summary>Forces timer stop and window teardown during application shutdown.</summary>
    public void Shutdown(IWorldClockDriver? driver)
    {
        IsVisible = false;
        driver?.SetRefreshing(false);
        driver?.HideHud();
    }

    /// <summary>Evaluates DST-accurate local times, day-delta badges, and working-hours overlap for <paramref name="utcNow"/>.</summary>
    public WorldClockSnapshot Evaluate(DateTimeOffset utcNow)
    {
        var effectiveUtc = utcNow.ToUniversalTime().AddMinutes(ScrubOffsetMinutes);
        var snapshots = new List<WorldClockCitySnapshot>(_cities.Count);
        DateOnly? referenceDate = null;

        foreach (var city in _cities)
        {
            var tz = ResolveTimeZone(city.IanaId, city.WindowsId);
            var local = TimeZoneInfo.ConvertTime(effectiveUtc, tz);
            var cityDate = DateOnly.FromDateTime(local.DateTime);
            referenceDate ??= cityDate;

            var dayDiff = cityDate.DayNumber - referenceDate.Value.DayNumber;
            var dayBadge = dayDiff switch
            {
                > 0 => $"+{dayDiff}d",
                < 0 => $"{dayDiff}d",
                _ => "",
            };

            var formatted = Use24Hour
                ? local.ToString("HH:mm", CultureInfo.InvariantCulture)
                : local.ToString("h:mm tt", CultureInfo.InvariantCulture);

            var working = local.Hour >= WorldClockMetrics.WorkStartHour
                && local.Hour < WorldClockMetrics.WorkEndHour;

            snapshots.Add(new WorldClockCitySnapshot(
                Code: city.Code,
                Name: city.Name,
                LocalTime: local,
                FormattedTime: formatted,
                DayDeltaBadge: dayBadge,
                UtcOffsetLabel: FormatUtcOffset(local.Offset),
                IsWorkingHours: working));
        }

        var allWorking = snapshots.Count > 0 && snapshots.All(c => c.IsWorkingHours);
        return new WorldClockSnapshot(
            ReferenceTimeUtc: effectiveUtc,
            ScrubOffsetMinutes: ScrubOffsetMinutes,
            Use24Hour: Use24Hour,
            Preset: Preset,
            Cities: snapshots,
            AllInWorkingHours: allWorking);
    }

    /// <summary>Formats the active scrub offset as a compact badge (e.g. <c>"Now"</c>, <c>"+2h 30m"</c>, <c>"-1h"</c>).</summary>
    public string FormatScrubBadge()
    {
        if (ScrubOffsetMinutes == 0)
        {
            return "Now";
        }
        var sign = ScrubOffsetMinutes > 0 ? "+" : "-";
        var abs = Math.Abs(ScrubOffsetMinutes);
        var hrs = abs / 60;
        var mins = abs % 60;
        if (hrs > 0 && mins > 0)
        {
            return $"{sign}{hrs}h {mins}m";
        }
        if (hrs > 0)
        {
            return $"{sign}{hrs}h";
        }
        return $"{sign}{mins}m";
    }

    /// <summary>Formats a clean clipboard-ready summary of all pinned cities.</summary>
    public string FormatClipboardSummary(DateTimeOffset utcNow)
    {
        var snap = Evaluate(utcNow);
        var sb = new StringBuilder();
        sb.Append("World Clock (").Append(PresetLabel(snap.Preset));
        if (snap.ScrubOffsetMinutes != 0)
        {
            sb.Append(", ").Append(FormatScrubBadge());
        }
        sb.Append(')');
        if (snap.AllInWorkingHours)
        {
            sb.Append(" [All in Working Hours]");
        }
        sb.AppendLine();

        foreach (var city in snap.Cities)
        {
            sb.Append(city.Code).Append(" (").Append(city.Name).Append("): ").Append(city.FormattedTime);
            if (city.DayDeltaBadge.Length > 0)
            {
                sb.Append(' ').Append(city.DayDeltaBadge);
            }
            sb.Append(" (").Append(city.UtcOffsetLabel).Append(')');
            if (city.IsWorkingHours)
            {
                sb.Append(" [Work]");
            }
            sb.AppendLine();
        }
        return sb.ToString().TrimEnd();
    }

    /// <summary>Formats a concise single-line status bar summary.</summary>
    public string FormatStatus(DateTimeOffset utcNow)
    {
        var snap = Evaluate(utcNow);
        var parts = snap.Cities.Select(c => $"{c.Code} {c.FormattedTime}");
        var overlap = snap.AllInWorkingHours ? " \u00B7 Overlap" : "";
        return $"World Clock \u00B7 {string.Join("  ", parts)}{overlap}";
    }

    /// <summary>Computes top-center strip bounds inside <paramref name="workArea"/>.</summary>
    public static WorldClockBounds TopCenterBounds(WorldClockBounds workArea, double scale)
    {
        var safeScale = scale > 0.0 && !double.IsNaN(scale) && !double.IsInfinity(scale) ? scale : 1.0;
        var margin = (int)Math.Round(WorldClockMetrics.MarginDip * safeScale);
        var w = Math.Min((int)Math.Round(WorldClockMetrics.WindowWidthDip * safeScale), Math.Max(360, workArea.Width - (margin * 2)));
        var h = Math.Min((int)Math.Round(WorldClockMetrics.WindowHeightDip * safeScale), Math.Max(140, workArea.Height - (margin * 2)));
        var x = workArea.X + ((workArea.Width - w) / 2);
        var y = workArea.Y + margin;
        return new WorldClockBounds(x, y, w, h);
    }

    private static string FormatUtcOffset(TimeSpan offset)
    {
        if (offset == TimeSpan.Zero)
        {
            return "UTC";
        }
        var sign = offset >= TimeSpan.Zero ? "+" : "-";
        var abs = offset.Duration();
        return abs.Minutes == 0
            ? $"UTC{sign}{abs.Hours}"
            : $"UTC{sign}{abs.Hours}:{abs.Minutes:00}";
    }

    private void ApplyPresetCities(WorldClockPreset preset)
    {
        Preset = preset;
        _cities.Clear();
        switch (preset)
        {
            case WorldClockPreset.GlobalRemote:
                _cities.Add(WorldClockMetrics.Istanbul);
                _cities.Add(WorldClockMetrics.London);
                _cities.Add(WorldClockMetrics.NewYork);
                _cities.Add(WorldClockMetrics.SanFrancisco);
                break;
            case WorldClockPreset.EuropeUS:
                _cities.Add(WorldClockMetrics.Istanbul);
                _cities.Add(WorldClockMetrics.Berlin);
                _cities.Add(WorldClockMetrics.London);
                _cities.Add(WorldClockMetrics.NewYork);
                break;
            case WorldClockPreset.IstanbulAPAC:
                _cities.Add(WorldClockMetrics.Istanbul);
                _cities.Add(WorldClockMetrics.Singapore);
                _cities.Add(WorldClockMetrics.Tokyo);
                _cities.Add(WorldClockMetrics.Sydney);
                break;
        }
    }
}
