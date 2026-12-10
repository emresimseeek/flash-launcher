using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Calendar provider kind (<c>FlashCalendarProvider</c>).</summary>
public enum CalendarProvider : uint
{
    /// <summary>Google Calendar API v3.</summary>
    Google = (uint)FlashCalendarProvider.Google,
    /// <summary>Microsoft Graph Calendar API.</summary>
    Microsoft = (uint)FlashCalendarProvider.Microsoft,
    /// <summary>Apple iCloud CalDAV.</summary>
    Icloud = (uint)FlashCalendarProvider.Icloud,
}

/// <summary>Lifecycle state of a connected calendar account (<c>FlashCalendarAccountState</c>).</summary>
public enum CalendarAccountState : uint
{
    /// <summary>Connected and usable.</summary>
    Connected = (uint)FlashCalendarAccountState.Connected,
    /// <summary>Waiting for browser OAuth sign-in.</summary>
    Authorizing = (uint)FlashCalendarAccountState.Authorizing,
    /// <summary>Verifying iCloud CalDAV credentials.</summary>
    Checking = (uint)FlashCalendarAccountState.Checking,
    /// <summary>OAuth token expired or revoked; sign in again.</summary>
    NeedsSignIn = (uint)FlashCalendarAccountState.NeedsSignIn,
    /// <summary>iCloud app-specific password rejected or removed.</summary>
    NeedsPassword = (uint)FlashCalendarAccountState.NeedsPassword,
}

/// <summary>Last failure reason for a calendar account (<c>FlashCalendarReason</c>).</summary>
public enum CalendarReason : uint
{
    /// <summary>No error.</summary>
    None = (uint)FlashCalendarReason.None,
    /// <summary>Network unreachable or timed out.</summary>
    Offline = (uint)FlashCalendarReason.Offline,
    /// <summary>Proxy refused connection.</summary>
    Proxy = (uint)FlashCalendarReason.Proxy,
    /// <summary>Automatic proxy configuration is unsupported.</summary>
    ProxyAutoUnsupported = (uint)FlashCalendarReason.ProxyAutoUnsupported,
    /// <summary>TLS verification failed.</summary>
    Tls = (uint)FlashCalendarReason.Tls,
    /// <summary>User declined access in the browser.</summary>
    Declined = (uint)FlashCalendarReason.Declined,
    /// <summary>Authorization timed out.</summary>
    Timeout = (uint)FlashCalendarReason.Timeout,
    /// <summary>iCloud email or app-specific password rejected.</summary>
    WrongPassword = (uint)FlashCalendarReason.WrongPassword,
    /// <summary>Organization admin consent required.</summary>
    AdminConsent = (uint)FlashCalendarReason.AdminConsent,
    /// <summary>Provider rate-limited requests.</summary>
    RateLimited = (uint)FlashCalendarReason.RateLimited,
    /// <summary>Unexpected server error.</summary>
    Server = (uint)FlashCalendarReason.Server,
    /// <summary>OS secret store failed or denied access.</summary>
    SecretStore = (uint)FlashCalendarReason.SecretStore,
}

/// <summary>One-shot notice bits carried by <see cref="CalendarChangedEvent"/>.</summary>
[Flags]
public enum CalendarNotices : uint
{
    /// <summary>No notice due.</summary>
    None = 0,
    /// <summary>Open Settings &gt; Calendar once (enabled with no accounts).</summary>
    OpenSettings = NativeMethods.FLASH_CALENDAR_NOTICE_OPEN_SETTINGS,
}

/// <summary>Calendar visibility and capability flags (<c>FLASH_CALENDAR_FLAG_*</c>).</summary>
[Flags]
public enum CalendarFlags : uint
{
    /// <summary>Hidden from Flash.</summary>
    None = 0,
    /// <summary>Shown in Flash.</summary>
    Shown = NativeMethods.FLASH_CALENDAR_FLAG_SHOWN,
    /// <summary>Default calendar for newly created events.</summary>
    Default = NativeMethods.FLASH_CALENDAR_FLAG_DEFAULT,
    /// <summary>Calendar allows writing events (read-only capability bit).</summary>
    Writable = NativeMethods.FLASH_CALENDAR_FLAG_WRITABLE,
}

/// <summary>Flags on a cached calendar event (<c>FLASH_CALENDAR_EVENT_FLAG_*</c>).</summary>
[Flags]
public enum CalendarEventFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>All-day event.</summary>
    AllDay = NativeMethods.FLASH_CALENDAR_EVENT_FLAG_ALL_DAY,
    /// <summary>Recurring event instance.</summary>
    Recurring = NativeMethods.FLASH_CALENDAR_EVENT_FLAG_RECURRING,
    /// <summary>Connected account is the organizer.</summary>
    Organizer = NativeMethods.FLASH_CALENDAR_EVENT_FLAG_ORGANIZER,
    /// <summary>Read-only calendar or immutable birthday.</summary>
    ReadOnly = NativeMethods.FLASH_CALENDAR_EVENT_FLAG_READ_ONLY,
    /// <summary>Invitation needs a response.</summary>
    NeedsResponse = NativeMethods.FLASH_CALENDAR_EVENT_FLAG_NEEDS_RESPONSE,
    /// <summary>Current user declined the event.</summary>
    Declined = NativeMethods.FLASH_CALENDAR_EVENT_FLAG_DECLINED,
    /// <summary>Event includes at least one attendee other than the account owner.</summary>
    HasAttendees = NativeMethods.FLASH_CALENDAR_EVENT_FLAG_HAS_ATTENDEES,
    /// <summary>Event is a received invitation from another organizer.</summary>
    Invitation = NativeMethods.FLASH_CALENDAR_EVENT_FLAG_INVITATION,
    /// <summary>Invited guest is explicitly permitted to modify the event.</summary>
    GuestCanModify = NativeMethods.FLASH_CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY,
}

/// <summary>Calendar accounts, calendars, or cached events changed.</summary>
public sealed record CalendarChangedEvent(CalendarNotices Notices) : FlashEvent;

/// <summary>One connected calendar account returned by <see cref="Core.CalendarAccounts"/>.</summary>
public sealed record CalendarAccountRecord(
    ulong AccountId,
    CalendarProvider Provider,
    CalendarAccountState State,
    CalendarReason Reason,
    int HostStatus,
    long SyncedAt,
    string Address,
    string AuthorizeUrl,
    string StatusLine)
{
    internal static CalendarAccountRecord FromNative(ReadOnlySpan<byte> record, ReadOnlySpan<byte> block, uint textOffset)
    {
        var rawProvider = MemoryMarshal.Read<uint>(record[8..]);
        var rawState = MemoryMarshal.Read<uint>(record[12..]);
        var rawReason = MemoryMarshal.Read<uint>(record[16..]);
        var provider = Enum.IsDefined((CalendarProvider)rawProvider)
            ? (CalendarProvider)rawProvider
            : CalendarProvider.Google;
        var state = Enum.IsDefined((CalendarAccountState)rawState)
            ? (CalendarAccountState)rawState
            : CalendarAccountState.NeedsSignIn;
        var reason = Enum.IsDefined((CalendarReason)rawReason)
            ? (CalendarReason)rawReason
            : CalendarReason.Server;
        return new CalendarAccountRecord(
            AccountId: MemoryMarshal.Read<ulong>(record[0..]),
            Provider: provider,
            State: state,
            Reason: reason,
            HostStatus: MemoryMarshal.Read<int>(record[20..]),
            SyncedAt: MemoryMarshal.Read<long>(record[24..]),
            Address: ListBlock.Text(record, 32, block, textOffset),
            AuthorizeUrl: ListBlock.Text(record, 40, block, textOffset),
            StatusLine: ListBlock.Text(record, 48, block, textOffset));
    }
}

/// <summary>One calendar returned by <see cref="Core.CalendarList"/>.</summary>
public sealed record CalendarRecord(
    ulong AccountId,
    ulong CalendarId,
    CalendarFlags Flags,
    string Name,
    string ColorHex)
{
    internal static CalendarRecord FromNative(ReadOnlySpan<byte> record, ReadOnlySpan<byte> block, uint textOffset) =>
        new(
            AccountId: MemoryMarshal.Read<ulong>(record[0..]),
            CalendarId: MemoryMarshal.Read<ulong>(record[8..]),
            Flags: (CalendarFlags)MemoryMarshal.Read<uint>(record[16..]),
            Name: ListBlock.Text(record, 24, block, textOffset),
            ColorHex: ListBlock.Text(record, 32, block, textOffset));
}

/// <summary>One cached event returned by <see cref="Core.CalendarEvents"/>.</summary>
public sealed record CalendarEventRecord(
    ulong AccountId,
    ulong CalendarId,
    long StartSeconds,
    long EndSeconds,
    CalendarEventFlags Flags,
    uint Response,
    string ItemKey,
    string Title,
    string CalendarName,
    string ColorHex,
    string Location,
    string Notes,
    string JoinUrl,
    string WebUrl,
    string StartDate,
    string EndDate)
{
    internal static CalendarEventRecord FromNative(ReadOnlySpan<byte> record, ReadOnlySpan<byte> block, uint textOffset) =>
        new(
            AccountId: MemoryMarshal.Read<ulong>(record[0..]),
            CalendarId: MemoryMarshal.Read<ulong>(record[8..]),
            StartSeconds: MemoryMarshal.Read<long>(record[16..]),
            EndSeconds: MemoryMarshal.Read<long>(record[24..]),
            Flags: (CalendarEventFlags)MemoryMarshal.Read<uint>(record[32..]),
            Response: MemoryMarshal.Read<uint>(record[36..]),
            ItemKey: ListBlock.Text(record, 40, block, textOffset),
            Title: ListBlock.Text(record, 48, block, textOffset),
            CalendarName: ListBlock.Text(record, 56, block, textOffset),
            ColorHex: ListBlock.Text(record, 64, block, textOffset),
            Location: ListBlock.Text(record, 72, block, textOffset),
            Notes: ListBlock.Text(record, 80, block, textOffset),
            JoinUrl: ListBlock.Text(record, 88, block, textOffset),
            WebUrl: ListBlock.Text(record, 96, block, textOffset),
            StartDate: ListBlock.Text(record, 104, block, textOffset),
            EndDate: ListBlock.Text(record, 112, block, textOffset));
}

public sealed partial class Core
{
    /// <summary>Notifies the core that the launcher panel finished drawing its first frame.</summary>
    public unsafe void PanelShown()
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_panel_shown(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Reads connected calendar accounts from RAM.</summary>
    public unsafe List<CalendarAccountRecord> CalendarAccounts()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_calendar_accounts(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(block, FlashListKind.CalendarAccounts, sizeof(FlashCalendarAccountRecord), CalendarAccountRecord.FromNative);
    }

    /// <summary>Reads calendars for <paramref name="accountId"/> (<c>0</c> = all accounts) from RAM.</summary>
    public unsafe List<CalendarRecord> CalendarList(ulong accountId = 0)
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_calendar_list(lease.Raw, accountId, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(block, FlashListKind.Calendars, sizeof(FlashCalendarRecord), CalendarRecord.FromNative);
    }

    /// <summary>Reads cached events across shown calendars from RAM.</summary>
    public unsafe List<CalendarEventRecord> CalendarEvents()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_calendar_events(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(block, FlashListKind.CalendarEvents, sizeof(FlashCalendarEventRecord), CalendarEventRecord.FromNative);
    }

    /// <summary>Queues connecting a calendar account.</summary>
    public unsafe void CalendarAccountAdd(CalendarProvider provider, string user = "", string password = "")
    {
        ArgumentNullException.ThrowIfNull(user);
        ArgumentNullException.ThrowIfNull(password);
        var userBytes = Encoding.UTF8.GetBytes(user);
        var passBytes = Encoding.UTF8.GetBytes(password);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* uPtr = userBytes)
        fixed (byte* pPtr = passBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_calendar_account_add(
                lease.Raw,
                (uint)provider,
                userBytes.Length > 0 ? uPtr : null,
                (nuint)userBytes.Length,
                passBytes.Length > 0 ? pPtr : null,
                (nuint)passBytes.Length,
                &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Removes a connected calendar account, clearing cached events and credentials.</summary>
    public unsafe void CalendarAccountRemove(ulong accountId)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_calendar_account_remove(lease.Raw, accountId, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Updates visibility flags for one calendar.</summary>
    public unsafe void CalendarSet(ulong accountId, ulong calendarId, CalendarFlags flags)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_calendar_set(lease.Raw, accountId, calendarId, (uint)flags, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Queues a calendar sync (or loads account rows when disabled).</summary>
    public unsafe void CalendarRefresh()
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_calendar_refresh(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Runs a calendar event write action (<paramref name="op"/>: create, edit, edit-all, delete, delete-all, delete-confirmed, delete-all-confirmed, accept, tentative, decline).</summary>
    public unsafe void CalendarEventAction(string itemKey, string op)
    {
        ArgumentNullException.ThrowIfNull(itemKey);
        ArgumentNullException.ThrowIfNull(op);
        var keyBytes = Encoding.UTF8.GetBytes(itemKey);
        var opBytes = Encoding.UTF8.GetBytes(op);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* kPtr = keyBytes)
        fixed (byte* oPtr = opBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_calendar_event_action(
                lease.Raw,
                keyBytes.Length > 0 ? kPtr : null,
                (nuint)keyBytes.Length,
                opBytes.Length > 0 ? oPtr : null,
                (nuint)opBytes.Length,
                &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Test hook: redirects calendar requests to an offline fixture folder (empty resets).</summary>
    public unsafe void TestSetCalendarSource(string folder)
    {
        ArgumentNullException.ThrowIfNull(folder);
        var bytes = Encoding.UTF8.GetBytes(folder);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_test_set_calendar_source(
                lease.Raw,
                bytes.Length > 0 ? ptr : null,
                (nuint)bytes.Length,
                &error);
        }
        FlashException.Check(status, error);
    }
}
