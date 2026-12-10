using Flash.Core;

namespace Flash.Kit.Calendar;

/// <summary>One line of the tray's Up Next section that opens the window at an event.</summary>
/// <param name="Text">The line's words.</param>
/// <param name="ItemKey">The event the line opens.</param>
public sealed record CalendarTrayLine(string Text, string ItemKey);

/// <summary>What the tray menu shows for the calendar: the meeting up next, its join link, and the rest
/// of today. Built fresh each time the menu opens, so its countdown is current without a timer.</summary>
/// <param name="Next">The meeting running now or starting soonest within the window.</param>
/// <param name="JoinTitle">The join entry's words, or null when the meeting has no join link.</param>
/// <param name="JoinUrl">The join link, or empty.</param>
/// <param name="Later">Today's other remaining timed events.</param>
public sealed record CalendarTrayUpNext(CalendarTrayLine Next, string? JoinTitle, string JoinUrl, IReadOnlyList<CalendarTrayLine> Later);

/// <summary>
/// Picks the meeting the tray shows: the soonest timed event that is running or starts within the
/// upcoming window. A running meeting stays until it ends rather than vanishing mid-call.
/// </summary>
public static class CalendarUpNext
{
    /// <summary>The setting that turns the calendar on, which the core reads too.</summary>
    public const string EnabledSetting = "calendar.enabled";

    /// <summary>The setting holding how many minutes ahead a meeting shows in Up Next.</summary>
    public const string UpcomingMinutesSetting = "calendar.upcoming_minutes";

    /// <summary>The core's default for <see cref="UpcomingMinutesSetting"/>.</summary>
    public const int DefaultUpcomingMinutes = 10;

    /// <summary>The tray title is clipped here so the menu stays narrow.</summary>
    public const int MaxTitleLength = 24;

    private const long SecondsPerMinute = 60;

    /// <summary>The meeting to show, or null.</summary>
    public static CalendarEventRecord? Select(IEnumerable<CalendarEventRecord> events, long nowSeconds, long windowSeconds) =>
        Timed(events, nowSeconds).FirstOrDefault(ev => ev.StartSeconds <= nowSeconds + windowSeconds);

    /// <summary>Today's timed events that have not ended, soonest first.</summary>
    public static IReadOnlyList<CalendarEventRecord> Today(IEnumerable<CalendarEventRecord> events, long nowSeconds, long dayEndSeconds) =>
        Timed(events, nowSeconds).Where(ev => ev.StartSeconds < dayEndSeconds).ToList();

    private static IEnumerable<CalendarEventRecord> Timed(IEnumerable<CalendarEventRecord> events, long nowSeconds) =>
        events
            .Where(ev => !ev.IsAllDay() && !ev.IsDeclined() && (ev.EndSeconds > nowSeconds || ev.EndSeconds <= ev.StartSeconds))
            .OrderBy(ev => ev.StartSeconds)
            .ThenBy(ev => ev.ItemKey, StringComparer.Ordinal);

    /// <summary>The Up Next line: the clipped title and <c>Now</c> or <c>In 5m</c>.</summary>
    public static string Title(CalendarEventRecord ev, long nowSeconds)
    {
        var title = ev.Title.Length == 0 ? "Meeting" : ev.Title;
        if (title.Length > MaxTitleLength)
        {
            title = string.Concat(title.AsSpan(0, MaxTitleLength - 1), "…");
        }
        var timing = ev.StartSeconds <= nowSeconds ? "Now" : CalendarText.TimingBadge(ev, nowSeconds);
        return $"{title} · {timing}";
    }

    /// <summary>The tray's section, or null when calendar is off or nothing is up next.</summary>
    /// <param name="events">The cached events.</param>
    /// <param name="now">The current instant.</param>
    /// <param name="zone">The zone today is counted in.</param>
    /// <param name="upcomingMinutes">How far ahead a meeting shows; zero or less turns Up Next off.</param>
    public static CalendarTrayUpNext? Section(IReadOnlyList<CalendarEventRecord> events, DateTimeOffset now, TimeZoneInfo zone, int upcomingMinutes)
    {
        if (upcomingMinutes <= 0)
        {
            return null;
        }
        var nowSeconds = now.ToUnixTimeSeconds();
        if (Select(events, nowSeconds, upcomingMinutes * SecondsPerMinute) is not { } next)
        {
            return null;
        }
        var dayEnd = CalendarTime.StartOfDay(CalendarTime.DayOf(now, zone).AddDays(1), zone).ToUnixTimeSeconds();
        var later = Today(events, nowSeconds, dayEnd)
            .Where(ev => ev.ItemKey != next.ItemKey)
            .Select(ev => new CalendarTrayLine($"{CalendarText.TimeRange(ev, zone)}  {ev.DisplayTitle()}", ev.ItemKey))
            .ToList();
        var join = next.HasJoinUrl() ? CalendarEventTraits.JoinTitle(CalendarEventTraits.Classify(next.JoinUrl)) : null;
        return new CalendarTrayUpNext(new CalendarTrayLine(Title(next, nowSeconds), next.ItemKey), join, join is null ? "" : next.JoinUrl, later);
    }

    /// <summary>The upcoming window from its setting text; unreadable text gives the core's default.</summary>
    public static int UpcomingMinutes(string settingText) =>
        int.TryParse(settingText.Trim(), out var minutes) ? minutes : DefaultUpcomingMinutes;
}
