using Flash.Kit.Display;

namespace Flash.Kit.Calendar;

/// <summary>A second time zone the gutter can show next to the local one.</summary>
/// <param name="Id">The IANA id, the key saved and the one the Mac saves.</param>
/// <param name="WindowsId">The Windows id, for a system without the IANA mapping.</param>
/// <param name="ShortCode">The gutter's label.</param>
/// <param name="Label">The city name in the picker.</param>
public sealed record CalendarZonePreset(string Id, string WindowsId, string ShortCode, string Label);

/// <summary>The quick-pick second time zones and how a saved pick resolves.</summary>
public static class CalendarTimeZones
{
    /// <summary>The ui-state key the second zone's IANA id is saved under; empty means one zone.</summary>
    public const string SecondaryZoneKey = "calendar.secondary_timezone";

    /// <summary>The picker's zones, in the Mac's order.</summary>
    public static IReadOnlyList<CalendarZonePreset> Presets { get; } = new CalendarZonePreset[]
    {
        new("UTC", "UTC", "UTC", "UTC"),
        new("America/New_York", "Eastern Standard Time", "NYC", "New York"),
        new("America/Los_Angeles", "Pacific Standard Time", "SFO", "San Francisco"),
        new("Europe/London", "GMT Standard Time", "LON", "London"),
        new("Europe/Berlin", "W. Europe Standard Time", "BER", "Berlin"),
        new("Europe/Istanbul", "Turkey Standard Time", "IST", "Istanbul"),
        new("Asia/Dubai", "Arabian Standard Time", "DXB", "Dubai"),
        new("Asia/Tokyo", "Tokyo Standard Time", "TYO", "Tokyo"),
    };

    /// <summary>The preset saved under <paramref name="id"/>, or null for one zone or an unknown id.</summary>
    public static CalendarZonePreset? Preset(string id) => Presets.FirstOrDefault(p => p.Id == id);

    /// <summary>The zone a preset stands for, through the world clock's one resolver.</summary>
    public static TimeZoneInfo Resolve(CalendarZonePreset preset) =>
        WorldClockModel.ResolveTimeZone(preset.Id, preset.WindowsId);
}
