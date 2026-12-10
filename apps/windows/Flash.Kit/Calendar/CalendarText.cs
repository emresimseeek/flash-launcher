using System.Globalization;
using System.Text;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Calendar;

/// <summary>A meeting note made from an event: the note's title and its Markdown body.</summary>
/// <param name="Title">The note's title, which also finds an earlier note for the same meeting.</param>
/// <param name="Body">The Markdown body.</param>
public sealed record CalendarMeetingNote(string Title, string Body);

/// <summary>
/// The words the window, the inspector and the tray build from an event: time ranges, durations, the
/// live countdown badge, the copied details and the meeting note template.
/// </summary>
public static class CalendarText
{
    private const long SecondsPerMinute = 60;

    // A minute that has started counts as a whole one, so "In 1m" shows until the event starts.
    private const long MinuteRoundUp = 59;

    /// <summary>An event's start and end as wall-clock times in a zone, <c>09:00 – 09:30</c>.</summary>
    public static string TimeRange(CalendarEventRecord ev, TimeZoneInfo zone) =>
        $"{CalendarTime.ClockText(ev.StartSeconds, zone)} – {CalendarTime.ClockText(ev.EndSeconds, zone)}";

    /// <summary>A length in minutes as <c>45m</c>, <c>1h</c> or <c>1h 30m</c>.</summary>
    public static string Duration(int minutes)
    {
        if (minutes < CalendarTime.MinutesPerHour)
        {
            return $"{Math.Max(1, minutes)}m";
        }
        var hours = minutes / CalendarTime.MinutesPerHour;
        var rest = minutes % CalendarTime.MinutesPerHour;
        return rest == 0 ? $"{hours}h" : $"{hours}h {rest}m";
    }

    /// <summary>The countdown badge: <c>In 5m</c> before the start, <c>Now · 12m left</c> once it runs.</summary>
    public static string TimingBadge(CalendarEventRecord ev, long nowSeconds)
    {
        var remaining = ev.StartSeconds - nowSeconds;
        if (remaining <= 0)
        {
            var left = Math.Max(1, (ev.EndSeconds - nowSeconds + MinuteRoundUp) / SecondsPerMinute);
            return $"Now · {left}m left";
        }
        return $"In {Math.Max(1, (remaining + MinuteRoundUp) / SecondsPerMinute)}m";
    }

    /// <summary>The inspector's schedule line: <c>Thu, Dec 10 · 09:00 – 09:30 · 30m</c>, or
    /// <c>All day · 2026-12-10</c>.</summary>
    public static string ScheduleLine(CalendarEventRecord ev, TimeZoneInfo zone, CultureInfo culture)
    {
        if (ev.IsAllDay())
        {
            return $"All day · {ev.StartDate}";
        }
        var start = TimeZoneInfo.ConvertTime(DateTimeOffset.FromUnixTimeSeconds(ev.StartSeconds), zone);
        var day = start.ToString("ddd, MMM d", culture);
        var minutes = (int)Math.Max(0, (ev.EndSeconds - ev.StartSeconds) / SecondsPerMinute);
        return $"{day} · {TimeRange(ev, zone)} · {Duration(minutes)}";
    }

    /// <summary>The inspector's second-zone line: <c>06:00 – 06:30 (NYC)</c>.</summary>
    public static string ZoneLine(CalendarEventRecord ev, TimeZoneInfo zone, string code) =>
        $"{TimeRange(ev, zone)} ({code})";

    /// <summary>The second zone's label for an hour row of <paramref name="day"/>: the wall time there at the
    /// instant the local row starts.</summary>
    public static string SecondaryHourLabel(int hour, DateOnly day, TimeZoneInfo local, TimeZoneInfo secondary) =>
        CalendarTime.ClockText(CalendarTime.AtMinute(day, hour * CalendarTime.MinutesPerHour, local), secondary);

    /// <summary>The plain text Copy Details puts on the clipboard.</summary>
    public static string Details(CalendarEventRecord ev, TimeZoneInfo zone, CultureInfo culture)
    {
        var text = new StringBuilder(ev.DisplayTitle()).Append('\n').Append(ScheduleLine(ev, zone, culture));
        if (ev.CalendarName.Length > 0)
        {
            text.Append("\nCalendar: ").Append(ev.CalendarName);
        }
        if (ev.Location.Length > 0)
        {
            text.Append("\nLocation: ").Append(ev.Location);
        }
        if (ev.JoinUrl.Length > 0)
        {
            text.Append("\nMeeting link: ").Append(ev.JoinUrl);
        }
        if (ev.Notes.Length > 0)
        {
            text.Append("\n\n").Append(ev.Notes);
        }
        return text.ToString();
    }

    /// <summary>The meeting note for an event: its title carries the date, so the same meeting finds the
    /// note it already has, and its body holds the details with an agenda and action items to fill in.</summary>
    public static CalendarMeetingNote MeetingNote(CalendarEventRecord ev, TimeZoneInfo zone, CultureInfo culture)
    {
        var baseTitle = ev.Title.Length == 0 ? "Meeting Notes" : ev.Title;
        var date = ev.IsAllDay() ? ev.StartDate : CalendarTime.Ymd(CalendarTime.DayOf(ev.StartSeconds, zone));
        var body = new StringBuilder()
            .Append("# ").Append(baseTitle).Append("\n\n")
            .Append("- **When:** ").Append(ScheduleLine(ev, zone, culture)).Append('\n');
        if (ev.CalendarName.Length > 0)
        {
            body.Append("- **Calendar:** ").Append(ev.CalendarName).Append('\n');
        }
        if (ev.Location.Length > 0)
        {
            body.Append("- **Location:** ").Append(ev.Location).Append('\n');
        }
        if (ev.HasJoinUrl())
        {
            body.Append("- **Link:** [").Append(CalendarEventTraits.JoinTitle(CalendarEventTraits.Classify(ev.JoinUrl)))
                .Append("](").Append(ev.JoinUrl).Append(")\n");
        }
        if (ev.Notes.Length > 0)
        {
            body.Append("\n## Details\n").Append(ev.Notes).Append('\n');
        }
        body.Append("\n## Agenda\n- \n\n## Action Items\n- [ ] ");
        return new CalendarMeetingNote($"{baseTitle} ({date})", body.ToString());
    }
}

/// <summary>Opens a meeting's note the way the Mac does: one note per meeting and day, found by its title.</summary>
public static class CalendarMeetingNotes
{
    /// <summary>Saves <paramref name="note"/> unless a note with its title exists; true when it saved one.
    /// A refused read or save reaches the caller as the core's error.</summary>
    public static bool Ensure(ICoreClient core, CalendarMeetingNote note)
    {
        if (core.NotesList().Any(n => n.Title == note.Title))
        {
            return false;
        }
        _ = core.NotesSave(note.Title, note.Body);
        return true;
    }
}
