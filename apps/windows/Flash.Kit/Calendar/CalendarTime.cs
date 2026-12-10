using System.Globalization;

namespace Flash.Kit.Calendar;

/// <summary>
/// Civil days in a time zone: where a day starts and ends as instants, and how an instant reads on the
/// grid. Everything takes the zone, so tests can pin one (a DST day included) instead of the machine's.
/// </summary>
public static class CalendarTime
{
    /// <summary>Minutes in a civil day on the grid; a DST day still draws 24 hour rows.</summary>
    public const int MinutesPerDay = 1440;

    /// <summary>Hour rows on the grid.</summary>
    public const int HoursPerDay = 24;

    /// <summary>Minutes in an hour row.</summary>
    public const int MinutesPerHour = 60;

    /// <summary>The first instant of <paramref name="day"/> in <paramref name="zone"/>. Where the clocks skip
    /// midnight (a DST jump at 00:00), the day starts where midnight lands after the jump.</summary>
    public static DateTimeOffset StartOfDay(DateOnly day, TimeZoneInfo zone) => FromWallClock(day, TimeOnly.MinValue, zone);

    /// <summary>The instant a wall-clock time names in a zone. A time the clocks skip is read with the offset
    /// before the jump, so it moves on by the jump's length (02:30 on a one-hour spring day is 03:30); a
    /// repeated time takes its earlier occurrence, the one still in daylight time.</summary>
    public static DateTimeOffset FromWallClock(DateOnly day, TimeOnly time, TimeZoneInfo zone)
    {
        var local = day.ToDateTime(time, DateTimeKind.Unspecified);
        if (zone.IsInvalidTime(local))
        {
            // Jumps are not all whole hours or quarter hours, so walk back to the last valid minute and take
            // the offset in force there.
            var before = local;
            for (var i = 0; i < MinutesPerDay * 2 && zone.IsInvalidTime(before); i++)
            {
                before = before.AddMinutes(-1);
            }
            var utc = new DateTimeOffset(DateTime.SpecifyKind(local - zone.GetUtcOffset(before), DateTimeKind.Utc));
            return TimeZoneInfo.ConvertTime(utc, zone);
        }
        var offset = zone.IsAmbiguousTime(local) ? zone.GetAmbiguousTimeOffsets(local).Max() : zone.GetUtcOffset(local);
        return new DateTimeOffset(local, offset);
    }

    /// <summary>How long until the next minute starts, when the grid's "now" line next moves.</summary>
    public static TimeSpan UntilNextMinute(DateTimeOffset now) =>
        TimeSpan.FromMinutes(1) - TimeSpan.FromTicks(now.Ticks % TimeSpan.TicksPerMinute);

    /// <summary>The civil date of an instant in a zone.</summary>
    public static DateOnly DayOf(DateTimeOffset instant, TimeZoneInfo zone) =>
        DateOnly.FromDateTime(TimeZoneInfo.ConvertTime(instant, zone).DateTime);

    /// <summary>The civil date of epoch seconds in a zone.</summary>
    public static DateOnly DayOf(long epochSeconds, TimeZoneInfo zone) =>
        DayOf(DateTimeOffset.FromUnixTimeSeconds(epochSeconds), zone);

    /// <summary>The instant a grid minute of <paramref name="day"/> names. The grid is drawn by the wall
    /// clock (24 hour rows even on a DST day), so a minute goes through <see cref="FromWallClock"/>; 1440
    /// and past it is the next day's start.</summary>
    public static DateTimeOffset AtMinute(DateOnly day, int minutes, TimeZoneInfo zone) =>
        minutes >= MinutesPerDay
            ? StartOfDay(day.AddDays(1), zone)
            : FromWallClock(day, TimeOnly.FromTimeSpan(TimeSpan.FromMinutes(Math.Max(minutes, 0))), zone);

    /// <summary>A dragged span of grid minutes as instants. The end always follows the start: a span that
    /// starts inside a skipped hour could otherwise land both ends on the same instant.</summary>
    public static (DateTimeOffset Start, DateTimeOffset End) Interval(DateOnly day, int startMinutes, int endMinutes, TimeZoneInfo zone)
    {
        var start = AtMinute(day, startMinutes, zone);
        var end = AtMinute(day, endMinutes, zone);
        return (start, end > start ? end : start.AddMinutes(CalendarLayout.SnapMinutes));
    }

    /// <summary>Where <paramref name="instant"/> sits on <paramref name="day"/>'s grid: its wall-clock minute
    /// there, 0 before the day and 1440 after it.</summary>
    public static double MinutesInto(DateOnly day, DateTimeOffset instant, TimeZoneInfo zone)
    {
        var local = TimeZoneInfo.ConvertTime(instant, zone).DateTime;
        var localDay = DateOnly.FromDateTime(local);
        return localDay < day ? 0 : localDay > day ? MinutesPerDay : local.TimeOfDay.TotalMinutes;
    }

    /// <summary>The day as <c>YYYY-MM-DD</c>, the form all-day events carry.</summary>
    public static string Ymd(DateOnly day) => day.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);

    /// <summary>An instant as wall time in a zone, <c>HH:mm</c>.</summary>
    public static string ClockText(DateTimeOffset instant, TimeZoneInfo zone) =>
        TimeZoneInfo.ConvertTime(instant, zone).ToString("HH:mm", CultureInfo.InvariantCulture);

    /// <summary>An instant as a wall-clock range start in a zone, <c>HH:mm</c>, from epoch seconds.</summary>
    public static string ClockText(long epochSeconds, TimeZoneInfo zone) =>
        ClockText(DateTimeOffset.FromUnixTimeSeconds(epochSeconds), zone);

    /// <summary>An instant as RFC 3339 with the zone's offset at that instant, the form the core's date
    /// fields read (<c>Z</c> when the offset is zero, as the core writes it).</summary>
    public static string Rfc3339(DateTimeOffset instant, TimeZoneInfo zone)
    {
        var local = TimeZoneInfo.ConvertTime(instant, zone);
        var stamp = local.ToString("yyyy-MM-dd'T'HH:mm:ss", CultureInfo.InvariantCulture);
        if (local.Offset == TimeSpan.Zero)
        {
            return stamp + "Z";
        }
        var sign = local.Offset < TimeSpan.Zero ? '-' : '+';
        var abs = local.Offset.Duration();
        return string.Create(CultureInfo.InvariantCulture, $"{stamp}{sign}{abs.Hours:00}:{abs.Minutes:00}");
    }

    /// <summary>An RFC 3339 instant from a date field, or null when it does not parse.</summary>
    public static DateTimeOffset? ParseRfc3339(string text) =>
        DateTimeOffset.TryParse(text.Trim(), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var parsed) ? parsed : null;

    /// <summary>A short name for a zone that has no abbreviation on Windows: its offset from UTC at the
    /// instant, as <c>UTC</c>, <c>UTC+3</c> or <c>UTC+5:30</c>.</summary>
    public static string OffsetCode(TimeZoneInfo zone, DateTimeOffset at)
    {
        var offset = zone.GetUtcOffset(at);
        if (offset == TimeSpan.Zero)
        {
            return "UTC";
        }
        var sign = offset < TimeSpan.Zero ? '-' : '+';
        var abs = offset.Duration();
        return abs.Minutes == 0
            ? string.Create(CultureInfo.InvariantCulture, $"UTC{sign}{abs.Hours}")
            : string.Create(CultureInfo.InvariantCulture, $"UTC{sign}{abs.Hours}:{abs.Minutes:00}");
    }
}
