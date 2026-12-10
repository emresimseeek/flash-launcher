using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Whether a <see cref="ContactRecord"/> represents an email address or a phone number.</summary>
public enum ContactValueKind : uint
{
    /// <summary>An email address (<c>mailto:</c> / <c>facetime:</c>).</summary>
    Email = NativeMethods.FLASH_CONTACT_VALUE_EMAIL,

    /// <summary>A phone number (<c>tel:</c> / <c>facetime:</c>).</summary>
    Phone = NativeMethods.FLASH_CONTACT_VALUE_PHONE,
}

/// <summary>One contact value record handed to <see cref="Core.SetContacts"/>.</summary>
public sealed record ContactRecord(
    string Token,
    string Name,
    string Value,
    ContactValueKind ValueKind,
    string Organization = "",
    string Nickname = "",
    string Label = "");

/// <summary>One reminder record handed inside <see cref="ReminderFeed"/> to <see cref="Core.SetReminders"/>.</summary>
public sealed record ReminderRecord(
    string Token,
    string Title,
    string ListName,
    int? DueLocalDay = null,
    ushort? DueLocalMinute = null,
    bool IsCompleted = false);

/// <summary>Replacement reminders feed handed to <see cref="Core.SetReminders"/>.</summary>
public sealed record ReminderFeed(
    int TodayLocalDay,
    uint NowLocalMinute,
    string DefaultList,
    IReadOnlyList<ReminderRecord> Records)
{
    /// <summary>Empty feed used when clearing RAM on scope leave or panel hide.</summary>
    public static ReminderFeed Empty { get; } = new(0, 0, "", []);
}

/// <summary>One note record handed inside <see cref="AppNoteFeed"/> to <see cref="Core.SetAppNotes"/>.</summary>
public sealed record AppNoteRecord(
    string Token,
    string Title,
    string Folder = "",
    int? ModifiedLocalDay = null,
    ushort? ModifiedLocalMinute = null,
    bool IsLocked = false);

/// <summary>Replacement notes feed handed to <see cref="Core.SetAppNotes"/>.</summary>
public sealed record AppNoteFeed(
    int TodayLocalDay,
    uint NowLocalMinute,
    string DefaultFolder,
    IReadOnlyList<AppNoteRecord> Records)
{
    /// <summary>Empty feed used when clearing RAM on scope leave or panel hide.</summary>
    public static AppNoteFeed Empty { get; } = new(0, 0, "", []);
}

public sealed partial class Core
{
    /// <summary>Replaces the RAM-only contacts feed searched by <see cref="SearchScope.Contacts"/>.</summary>
    public unsafe void SetContacts(IReadOnlyList<ContactRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        if (records.Count == 0)
        {
            FlashError* error = null;
            FlashStatus status;
            using (var lease = Acquire())
            {
                status = NativeMethods.flash_contacts_set(
                    lease.Raw,
                    null,
                    0,
                    (nuint)sizeof(FlashContactRecord),
                    &error);
            }
            FlashException.Check(status, error);
            return;
        }
        var (buffer, native) = PackContacts(records);
        FlashError* err = null;
        FlashStatus callStatus;
        fixed (byte* bufPtr = buffer)
        fixed (FlashContactRecord* recPtr = native)
        {
            FillContactStrings(records, buffer, bufPtr, recPtr);
            using (var lease = Acquire())
            {
                callStatus = NativeMethods.flash_contacts_set(
                    lease.Raw,
                    recPtr,
                    (nuint)records.Count,
                    (nuint)sizeof(FlashContactRecord),
                    &err);
            }
        }
        FlashException.Check(callStatus, err);
    }

    private static (byte[] Buffer, FlashContactRecord[] Native) PackContacts(IReadOnlyList<ContactRecord> records)
    {
        var totalBytes = 0;
        for (var i = 0; i < records.Count; i++)
        {
            var r = records[i];
            totalBytes += Encoding.UTF8.GetByteCount(r.Token)
                + Encoding.UTF8.GetByteCount(r.Name)
                + Encoding.UTF8.GetByteCount(r.Organization)
                + Encoding.UTF8.GetByteCount(r.Nickname)
                + Encoding.UTF8.GetByteCount(r.Value)
                + Encoding.UTF8.GetByteCount(r.Label);
        }
        var buffer = totalBytes == 0 ? Array.Empty<byte>() : new byte[totalBytes];
        var native = new FlashContactRecord[records.Count];
        return (buffer, native);
    }

    private static unsafe void FillContactStrings(
        IReadOnlyList<ContactRecord> records,
        byte[] buffer,
        byte* bufPtr,
        FlashContactRecord* recPtr)
    {
        var offset = 0;
        for (var i = 0; i < records.Count; i++)
        {
            var r = records[i];
            recPtr[i] = new FlashContactRecord
            {
                token = PackOptionalStr(r.Token, buffer, bufPtr, ref offset),
                name = PackOptionalStr(r.Name, buffer, bufPtr, ref offset),
                organization = PackOptionalStr(r.Organization, buffer, bufPtr, ref offset),
                nickname = PackOptionalStr(r.Nickname, buffer, bufPtr, ref offset),
                value = PackOptionalStr(r.Value, buffer, bufPtr, ref offset),
                label = PackOptionalStr(r.Label, buffer, bufPtr, ref offset),
                value_kind = (uint)r.ValueKind,
            };
        }
    }

    /// <summary>Replaces the RAM-only reminders feed searched by <see cref="SearchScope.Reminders"/> and <see cref="SearchScope.ReminderAdd"/>.</summary>
    public unsafe void SetReminders(ReminderFeed feed)
    {
        ArgumentNullException.ThrowIfNull(feed);
        ArgumentNullException.ThrowIfNull(feed.DefaultList);
        ArgumentNullException.ThrowIfNull(feed.Records);
        var (buffer, native) = PackReminders(feed);
        FlashError* err = null;
        FlashStatus callStatus;
        fixed (byte* bufPtr = buffer)
        fixed (FlashReminderRecord* recPtr = native)
        {
            var offset = 0;
            var defaultList = PackOptionalStr(feed.DefaultList, buffer, bufPtr, ref offset);
            FillReminderStrings(feed.Records, buffer, bufPtr, recPtr, ref offset);
            var rawFeed = new FlashReminderFeed
            {
                struct_size = (uint)sizeof(FlashReminderFeed),
                today_local_day = feed.TodayLocalDay,
                now_local_minute = feed.NowLocalMinute,
                default_list = defaultList,
                records = native.Length == 0 ? null : recPtr,
                count = (nuint)native.Length,
                record_size = (nuint)sizeof(FlashReminderRecord),
            };
            using (var lease = Acquire())
            {
                callStatus = NativeMethods.flash_reminders_set(lease.Raw, &rawFeed, &err);
            }
        }
        FlashException.Check(callStatus, err);
    }

    private static (byte[] Buffer, FlashReminderRecord[] Native) PackReminders(ReminderFeed feed)
    {
        var totalBytes = Encoding.UTF8.GetByteCount(feed.DefaultList);
        for (var i = 0; i < feed.Records.Count; i++)
        {
            var r = feed.Records[i];
            totalBytes += Encoding.UTF8.GetByteCount(r.Token)
                + Encoding.UTF8.GetByteCount(r.Title)
                + Encoding.UTF8.GetByteCount(r.ListName);
        }
        var buffer = totalBytes == 0 ? Array.Empty<byte>() : new byte[totalBytes];
        var native = feed.Records.Count == 0 ? Array.Empty<FlashReminderRecord>() : new FlashReminderRecord[feed.Records.Count];
        return (buffer, native);
    }

    private static unsafe void FillReminderStrings(
        IReadOnlyList<ReminderRecord> records,
        byte[] buffer,
        byte* bufPtr,
        FlashReminderRecord* recPtr,
        ref int offset)
    {
        for (var i = 0; i < records.Count; i++)
        {
            var r = records[i];
            recPtr[i] = new FlashReminderRecord
            {
                token = PackOptionalStr(r.Token, buffer, bufPtr, ref offset),
                title = PackOptionalStr(r.Title, buffer, bufPtr, ref offset),
                list_name = PackOptionalStr(r.ListName, buffer, bufPtr, ref offset),
                due_local_day = r.DueLocalDay ?? int.MinValue,
                due_local_minute = r.DueLocalMinute ?? checked((ushort)NativeMethods.FLASH_NO_LOCAL_MINUTE),
                flags = r.IsCompleted ? NativeMethods.FLASH_REMINDER_FLAG_COMPLETED : (ushort)0,
            };
        }
    }

    private static unsafe FlashStr PackOptionalStr(string text, byte[] buffer, byte* bufPtr, ref int offset) =>
        text.Length == 0
            ? new FlashStr { ptr = null, len = 0 }
            : PackStr(text, buffer, bufPtr, ref offset);

    /// <summary>Replaces the RAM-only notes feed searched by <see cref="SearchScope.AppNotes"/> and <see cref="SearchScope.AppNoteCreate"/>.</summary>
    public unsafe void SetAppNotes(AppNoteFeed feed)
    {
        ArgumentNullException.ThrowIfNull(feed);
        ArgumentNullException.ThrowIfNull(feed.DefaultFolder);
        ArgumentNullException.ThrowIfNull(feed.Records);
        var (buffer, native) = PackAppNotes(feed);
        FlashError* err = null;
        FlashStatus callStatus;
        fixed (byte* bufPtr = buffer)
        fixed (FlashAppNoteRecord* recPtr = native)
        {
            var offset = 0;
            var defaultFolder = PackOptionalStr(feed.DefaultFolder, buffer, bufPtr, ref offset);
            FillAppNoteStrings(feed.Records, buffer, bufPtr, recPtr, ref offset);
            var rawFeed = new FlashAppNoteFeed
            {
                struct_size = (uint)sizeof(FlashAppNoteFeed),
                today_local_day = feed.TodayLocalDay,
                now_local_minute = feed.NowLocalMinute,
                default_folder = defaultFolder,
                records = native.Length == 0 ? null : recPtr,
                count = (nuint)native.Length,
                record_size = (nuint)sizeof(FlashAppNoteRecord),
            };
            using (var lease = Acquire())
            {
                callStatus = NativeMethods.flash_app_notes_set(lease.Raw, &rawFeed, &err);
            }
        }
        FlashException.Check(callStatus, err);
    }

    private static (byte[] Buffer, FlashAppNoteRecord[] Native) PackAppNotes(AppNoteFeed feed)
    {
        var totalBytes = Encoding.UTF8.GetByteCount(feed.DefaultFolder);
        for (var i = 0; i < feed.Records.Count; i++)
        {
            var r = feed.Records[i];
            totalBytes += Encoding.UTF8.GetByteCount(r.Token)
                + Encoding.UTF8.GetByteCount(r.Title)
                + Encoding.UTF8.GetByteCount(r.Folder);
        }
        var buffer = totalBytes == 0 ? Array.Empty<byte>() : new byte[totalBytes];
        var native = feed.Records.Count == 0 ? Array.Empty<FlashAppNoteRecord>() : new FlashAppNoteRecord[feed.Records.Count];
        return (buffer, native);
    }

    private static unsafe void FillAppNoteStrings(
        IReadOnlyList<AppNoteRecord> records,
        byte[] buffer,
        byte* bufPtr,
        FlashAppNoteRecord* recPtr,
        ref int offset)
    {
        for (var i = 0; i < records.Count; i++)
        {
            var r = records[i];
            recPtr[i] = new FlashAppNoteRecord
            {
                token = PackOptionalStr(r.Token, buffer, bufPtr, ref offset),
                title = PackOptionalStr(r.Title, buffer, bufPtr, ref offset),
                folder = PackOptionalStr(r.Folder, buffer, bufPtr, ref offset),
                modified_local_day = r.ModifiedLocalDay ?? int.MinValue,
                modified_local_minute = r.ModifiedLocalMinute ?? checked((ushort)NativeMethods.FLASH_NO_LOCAL_MINUTE),
                flags = r.IsLocked ? NativeMethods.FLASH_APP_NOTE_FLAG_LOCKED : (ushort)0,
            };
        }
    }
}
