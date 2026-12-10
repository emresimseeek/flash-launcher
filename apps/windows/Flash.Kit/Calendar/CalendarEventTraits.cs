using Flash.Core;

namespace Flash.Kit.Calendar;

/// <summary>The signed-in attendee's answer to an event (<c>FlashCalendarEventRecord.response</c>).</summary>
public enum CalendarResponse : uint
{
    /// <summary>Going.</summary>
    Accepted = 0,
    /// <summary>Maybe.</summary>
    Tentative = 1,
    /// <summary>Not going.</summary>
    Declined = 2,
    /// <summary>Not answered yet.</summary>
    NeedsAction = 3,
}

/// <summary>The video service a join link belongs to, read from the link's host.</summary>
public enum CalendarMeetingService
{
    /// <summary>meet.google.com.</summary>
    GoogleMeet,
    /// <summary>zoom.us and its subdomains.</summary>
    Zoom,
    /// <summary>Microsoft Teams.</summary>
    Teams,
    /// <summary>webex.com and its subdomains.</summary>
    Webex,
    /// <summary>Any other https link.</summary>
    Generic,
}

/// <summary>
/// What the window may offer for one cached event: the write and answer rights the flags give, the RSVP
/// state, and the join link. The rules mirror the Mac wrapper's so both apps show the same buttons.
/// </summary>
public static class CalendarEventTraits
{
    /// <summary>Whether the event spans whole days.</summary>
    public static bool IsAllDay(this CalendarEventRecord ev) => ev.Flags.HasFlag(CalendarEventFlags.AllDay);

    /// <summary>Whether the event is one instance of a series.</summary>
    public static bool IsRecurring(this CalendarEventRecord ev) => ev.Flags.HasFlag(CalendarEventFlags.Recurring);

    /// <summary>Whether the signed-in attendee declined the event.</summary>
    public static bool IsDeclined(this CalendarEventRecord ev) => ev.Flags.HasFlag(CalendarEventFlags.Declined);

    /// <summary>Whether the event may be edited: a writable calendar, and an invitation only when the
    /// organizer lets guests change it.</summary>
    public static bool CanEdit(this CalendarEventRecord ev) =>
        !ev.Flags.HasFlag(CalendarEventFlags.ReadOnly)
        && (!ev.Flags.HasFlag(CalendarEventFlags.Invitation) || ev.Flags.HasFlag(CalendarEventFlags.GuestCanModify));

    /// <summary>Whether the event may be deleted: a writable calendar, and the organizer or an event that is
    /// not someone else's invitation.</summary>
    public static bool CanDelete(this CalendarEventRecord ev) =>
        !ev.Flags.HasFlag(CalendarEventFlags.ReadOnly)
        && (ev.Flags.HasFlag(CalendarEventFlags.Organizer) || !ev.Flags.HasFlag(CalendarEventFlags.Invitation));

    /// <summary>Whether deleting cancels a meeting others are invited to, which mails each of them, so the
    /// window asks first.</summary>
    public static bool DeleteRequiresConfirmation(this CalendarEventRecord ev) =>
        ev.CanDelete() && ev.Flags.HasFlag(CalendarEventFlags.Organizer) && ev.Flags.HasFlag(CalendarEventFlags.HasAttendees);

    /// <summary>Whether the event is an invitation the user can answer.</summary>
    public static bool CanRespond(this CalendarEventRecord ev) =>
        !ev.Flags.HasFlag(CalendarEventFlags.ReadOnly) && ev.Flags.HasFlag(CalendarEventFlags.Invitation);

    /// <summary>The current answer; a value the app does not know reads as accepted, as the Mac reads it.</summary>
    public static CalendarResponse Response(this CalendarEventRecord ev) =>
        Enum.IsDefined((CalendarResponse)ev.Response) ? (CalendarResponse)ev.Response : CalendarResponse.Accepted;

    /// <summary>The core's write op for an answer, or empty for <see cref="CalendarResponse.NeedsAction"/>.</summary>
    public static string RespondOp(CalendarResponse response) => response switch
    {
        CalendarResponse.Accepted => "accept",
        CalendarResponse.Tentative => "tentative",
        CalendarResponse.Declined => "decline",
        _ => "",
    };

    /// <summary>The core's delete op: <paramref name="isConfirmed"/> skips the core's own confirmation form,
    /// for a window that already asked.</summary>
    public static string DeleteOp(bool isWholeSeries, bool isConfirmed) => (isWholeSeries, isConfirmed) switch
    {
        (true, true) => "delete-all-confirmed",
        (false, true) => "delete-confirmed",
        (true, false) => "delete-all",
        _ => "delete",
    };

    /// <summary>Whether the event carries a join link the app may open.</summary>
    public static bool HasJoinUrl(this CalendarEventRecord ev) => SafeHttps(ev.JoinUrl) is not null;

    /// <summary>The link as an absolute https URL, or null: only https is opened, as the core only
    /// writes https join links and anything else would hand an unknown scheme to the shell.</summary>
    public static Uri? SafeHttps(string text) =>
        Uri.TryCreate(text, UriKind.Absolute, out var url) && url.Scheme == Uri.UriSchemeHttps ? url : null;

    /// <summary>The service a join link belongs to, from its host.</summary>
    public static CalendarMeetingService Classify(string joinUrl)
    {
        if (SafeHttps(joinUrl) is not { } url)
        {
            return CalendarMeetingService.Generic;
        }
        var host = url.Host.ToLowerInvariant();
        if (host == "meet.google.com")
        {
            return CalendarMeetingService.GoogleMeet;
        }
        if (host == "zoom.us" || host.EndsWith(".zoom.us", StringComparison.Ordinal))
        {
            return CalendarMeetingService.Zoom;
        }
        if (host is "teams.microsoft.com" or "teams.live.com")
        {
            return CalendarMeetingService.Teams;
        }
        return host == "webex.com" || host.EndsWith(".webex.com", StringComparison.Ordinal)
            ? CalendarMeetingService.Webex
            : CalendarMeetingService.Generic;
    }

    /// <summary>The join button's words for a service.</summary>
    public static string JoinTitle(CalendarMeetingService service) => service switch
    {
        CalendarMeetingService.GoogleMeet => "Join Google Meet",
        CalendarMeetingService.Zoom => "Join Zoom",
        CalendarMeetingService.Teams => "Join Teams",
        CalendarMeetingService.Webex => "Join Webex",
        _ => "Join Meeting",
    };

    /// <summary>The title shown for an event, with the placeholder an untitled one gets.</summary>
    public static string DisplayTitle(this CalendarEventRecord ev) => ev.Title.Length == 0 ? "(No title)" : ev.Title;
}
