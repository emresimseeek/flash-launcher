using Flash.Core;

namespace Flash.Kit.Support;

public partial interface ICoreClient
{
    /// <summary>Queues connecting a calendar account; Google opens a sign-in page, iCloud takes an app-specific password.</summary>
    void CalendarAccountAdd(CalendarProvider provider, string user = "", string password = "") =>
        throw new FlashException(FlashErrorKind.NotFound, "calendar accounts are not available", "");

    /// <summary>Disconnects a calendar account and drops its cached events and credentials.</summary>
    void CalendarAccountRemove(ulong accountId) =>
        throw new FlashException(FlashErrorKind.NotFound, "calendar accounts are not available", "");

    /// <summary>Shows or hides one calendar, and marks the default one.</summary>
    void CalendarSet(ulong accountId, ulong calendarId, CalendarFlags flags) =>
        throw new FlashException(FlashErrorKind.NotFound, "calendar accounts are not available", "");
}

public sealed partial class CoreClient
{
    /// <inheritdoc />
    public void CalendarAccountAdd(CalendarProvider provider, string user = "", string password = "") => LiveCore.CalendarAccountAdd(provider, user, password);

    /// <inheritdoc />
    public void CalendarAccountRemove(ulong accountId) => LiveCore.CalendarAccountRemove(accountId);

    /// <inheritdoc />
    public void CalendarSet(ulong accountId, ulong calendarId, CalendarFlags flags) => LiveCore.CalendarSet(accountId, calendarId, flags);
}
