using Flash.Core;

namespace Flash.Kit.Calendar;

/// <summary>One timed event placed in a day column: its minutes on the grid and its overlap column.</summary>
/// <param name="Event">The cached event.</param>
/// <param name="StartMinutes">Minutes from the day's start to the block's top.</param>
/// <param name="DurationMinutes">The block's drawn length in minutes, at least the minimum.</param>
/// <param name="ColumnIndex">The block's column within its overlap cluster.</param>
/// <param name="ColumnCount">How many columns its overlap cluster splits the day into.</param>
public sealed record CalendarPositionedEvent(
    CalendarEventRecord Event,
    double StartMinutes,
    double DurationMinutes,
    int ColumnIndex,
    int ColumnCount);

/// <summary>How much of an event a block has room for.</summary>
public enum CalendarBlockShape
{
    /// <summary>One line: the title and the start time.</summary>
    Compact,
    /// <summary>The title over the time range.</summary>
    Standard,
    /// <summary>The title, the time range and the location.</summary>
    Tall,
}

/// <summary>
/// The day grid's geometry: overlapping events side by side, all-day events per date, and the 15-minute
/// snapping of drags. Pure, so the window and the tests place blocks the same way.
/// </summary>
public static class CalendarLayout
{
    /// <summary>Drags and resizes land on quarter hours, as the Mac grid snaps them.</summary>
    public const int SnapMinutes = 15;

    /// <summary>A block never draws shorter than this, so a five-minute event still shows its title.</summary>
    public const double MinDisplayDurationMinutes = 20;

    /// <summary>An event without a length takes one quarter hour when columns are assigned.</summary>
    private const long DefaultBlockSeconds = 900;

    private const long SecondsPerMinute = 60;

    /// <summary>Places the timed events that overlap <paramref name="day"/> into columns: each cluster of
    /// overlapping events shares the width, and an event takes the first column free at its start. Events are
    /// picked by their instants but drawn at their wall-clock minutes, so a DST day still fills 24 hour rows
    /// and a 23:30 event sits in the 23:00 row.</summary>
    public static IReadOnlyList<CalendarPositionedEvent> TimedEvents(
        IEnumerable<CalendarEventRecord> events,
        DateOnly day,
        TimeZoneInfo zone)
    {
        var startSec = CalendarTime.StartOfDay(day, zone).ToUnixTimeSeconds();
        var endSec = CalendarTime.StartOfDay(day.AddDays(1), zone).ToUnixTimeSeconds();
        var matching = events
            .Where(ev => !ev.IsAllDay()
                && ev.StartSeconds < endSec
                && Math.Max(ev.EndSeconds, ev.StartSeconds + SecondsPerMinute) > startSec)
            .Select(ev =>
            {
                var clippedStart = Math.Max(ev.StartSeconds, startSec);
                var clippedEnd = Math.Min(Math.Max(ev.EndSeconds, ev.StartSeconds + DefaultBlockSeconds), endSec);
                var startMin = WallMinutes(day, clippedStart, zone);
                return (Event: ev, Start: startMin, End: Math.Max(WallMinutes(day, clippedEnd, zone), startMin + MinDisplayDurationMinutes));
            })
            .OrderBy(item => item.Start)
            .ThenByDescending(item => item.End)
            .ThenBy(item => item.Event.ItemKey, StringComparer.Ordinal)
            .ToList();
        var placed = new List<CalendarPositionedEvent>();
        var cluster = new List<(CalendarEventRecord Event, double Start, double End, int Column)>();
        var columnEnds = new List<double>();
        foreach (var (ev, startMin, endMin) in matching)
        {
            if (columnEnds.Count > 0 && startMin >= columnEnds.Max())
            {
                Flush(cluster, columnEnds, placed);
            }
            var free = columnEnds.FindIndex(end => end <= startMin);
            if (free < 0)
            {
                free = columnEnds.Count;
                columnEnds.Add(endMin);
            }
            else
            {
                columnEnds[free] = endMin;
            }
            cluster.Add((ev, startMin, endMin, free));
        }
        Flush(cluster, columnEnds, placed);
        return placed;
    }

    private static double WallMinutes(DateOnly day, long epochSeconds, TimeZoneInfo zone) =>
        CalendarTime.MinutesInto(day, DateTimeOffset.FromUnixTimeSeconds(epochSeconds), zone);

    private static void Flush(
        List<(CalendarEventRecord Event, double Start, double End, int Column)> cluster,
        List<double> columnEnds,
        List<CalendarPositionedEvent> placed)
    {
        var columns = Math.Max(columnEnds.Count, 1);
        foreach (var item in cluster)
        {
            var duration = Math.Max(item.End - item.Start, MinDisplayDurationMinutes);
            placed.Add(new CalendarPositionedEvent(
                item.Event,
                item.Start,
                Math.Min(duration, CalendarTime.MinutesPerDay - item.Start),
                item.Column,
                columns));
        }
        cluster.Clear();
        columnEnds.Clear();
    }

    /// <summary>The all-day events covering <paramref name="ymd"/>; the end date is exclusive, and an event
    /// whose end equals its start covers its one day.</summary>
    public static IReadOnlyList<CalendarEventRecord> AllDayEvents(IEnumerable<CalendarEventRecord> events, string ymd) =>
        events.Where(ev =>
        {
            if (!ev.IsAllDay() || ev.StartDate.Length == 0)
            {
                return false;
            }
            var end = ev.EndDate.Length == 0 ? ev.StartDate : ev.EndDate;
            return string.CompareOrdinal(ev.StartDate, ymd) <= 0
                && (string.CompareOrdinal(ymd, end) < 0 || (end == ev.StartDate && ymd == ev.StartDate));
        }).ToList();

    /// <summary>A pointer offset inside a day column as minutes, snapped to the nearest quarter hour.</summary>
    public static int SnappedMinutes(double y, double hourHeight)
    {
        if (hourHeight <= 0)
        {
            return 0;
        }
        var raw = y / hourHeight * CalendarTime.MinutesPerHour;
        var snapped = (int)Math.Round(raw / SnapMinutes, MidpointRounding.AwayFromZero) * SnapMinutes;
        return Math.Clamp(snapped, 0, CalendarTime.MinutesPerDay);
    }

    /// <summary>A dragged interval in either direction, at least one quarter hour long and inside the day.</summary>
    public static (int StartMinutes, int EndMinutes) DragInterval(int anchorMinutes, int currentMinutes)
    {
        var lo = Math.Clamp(Math.Min(anchorMinutes, currentMinutes), 0, CalendarTime.MinutesPerDay - SnapMinutes);
        var hi = Math.Min(Math.Max(lo + SnapMinutes, Math.Max(anchorMinutes, currentMinutes)), CalendarTime.MinutesPerDay);
        return (lo, hi);
    }

    /// <summary>The end minute while a block's bottom edge is dragged to <paramref name="pointerY"/> in its
    /// day column: snapped to quarter hours, at least one quarter hour after the start, never past midnight.
    /// Measured in the column, so scrolling the grid mid-drag keeps the edge under the pointer.</summary>
    public static int ResizedEndMinutes(double pointerY, double hourHeight, int startMinutes)
    {
        var end = SnappedMinutes(pointerY, hourHeight);
        return Math.Min(CalendarTime.MinutesPerDay, Math.Max(startMinutes + SnapMinutes, end));
    }

    /// <summary>The grid opens scrolled to this hour, as the Mac's does, so a working day is in view.</summary>
    public const int FirstVisibleHour = 8;

    /// <summary>Blocks up to this long draw on one line, as the Mac's compact blocks do.</summary>
    public const int CompactEventMaxMinutes = 38;

    /// <summary>Blocks at least this long also show the location.</summary>
    public const int TallEventMinMinutes = 70;

    /// <summary>The block shape for a drawn length.</summary>
    public static CalendarBlockShape Shape(double durationMinutes) => durationMinutes switch
    {
        <= CompactEventMaxMinutes => CalendarBlockShape.Compact,
        >= TallEventMinMinutes => CalendarBlockShape.Tall,
        _ => CalendarBlockShape.Standard,
    };

    /// <summary>A minute of the day as <c>HH:mm</c>; 1440 reads as <c>00:00</c>.</summary>
    public static string MinuteOfDay(int minute)
    {
        var clamped = Math.Clamp(minute, 0, CalendarTime.MinutesPerDay);
        var hours = clamped / CalendarTime.MinutesPerHour % CalendarTime.HoursPerDay;
        return $"{hours:00}:{clamped % CalendarTime.MinutesPerHour:00}";
    }

    /// <summary>The top of a centred pill <paramref name="height"/> tall at <paramref name="minutes"/>.</summary>
    public static double CentredTop(double minutes, double hourHeight, double height) =>
        (minutes / CalendarTime.MinutesPerHour * hourHeight) - (height / 2);

    /// <summary>The pixel top of a minute on the grid.</summary>
    public static double TopOf(double minutes, double hourHeight) => minutes / CalendarTime.MinutesPerHour * hourHeight;
}
