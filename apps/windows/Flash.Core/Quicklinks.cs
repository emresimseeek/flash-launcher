using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>A named URL template; <c>{query}</c> is filled with the text typed after the name.</summary>
/// <param name="Id">Never reused, even after the quicklink is removed.</param>
/// <param name="Name">What the user calls it.</param>
/// <param name="UrlTemplate">The URL or path template.</param>
/// <param name="OpenWith">Stable id of the Open With app; empty for default.</param>
/// <param name="Tags">LF-joined normalized tags; empty when none.</param>
/// <param name="IsAppMissing">True when OpenWith names no currently installed app.</param>
/// <param name="OpensInFlash">True when this web quicklink opens in Flash's web panel by default.</param>
/// <param name="PreferExistingTab">True when opening this URL quicklink prefers focusing an existing matching browser tab.</param>
public sealed record Quicklink(
    long Id,
    string Name,
    string UrlTemplate,
    string OpenWith = "",
    string Tags = "",
    bool IsAppMissing = false,
    bool OpensInFlash = false,
    bool PreferExistingTab = false);

public sealed partial class Core
{
    /// <summary>Adds a quicklink and returns its id once it is on disk.</summary>
    public unsafe long AddQuicklink(string name, string urlTemplate)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(urlTemplate);
        var nameBytes = Encoding.UTF8.GetBytes(name);
        var urlBytes = Encoding.UTF8.GetBytes(urlTemplate);
        long id = 0;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* n = nameBytes)
        fixed (byte* u = urlBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_quicklink_add(
                lease.Raw, n, (nuint)nameBytes.Length, u, (nuint)urlBytes.Length, &id, &error);
        }
        FlashException.Check(status, error);
        return id;
    }

    /// <summary>Renames or retargets quicklink <paramref name="id"/>.</summary>
    public unsafe void UpdateQuicklink(long id, string name, string urlTemplate)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(urlTemplate);
        var nameBytes = Encoding.UTF8.GetBytes(name);
        var urlBytes = Encoding.UTF8.GetBytes(urlTemplate);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* n = nameBytes)
        fixed (byte* u = urlBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_quicklink_update(
                lease.Raw, id, n, (nuint)nameBytes.Length, u, (nuint)urlBytes.Length, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Removes quicklink <paramref name="id"/>; an unknown id throws NotFound.</summary>
    public unsafe void RemoveQuicklink(long id)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_quicklink_remove(lease.Raw, id, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Every quicklink in id order.</summary>
    public unsafe IReadOnlyList<Quicklink> Quicklinks()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_quicklink_list(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.Quicklinks,
            sizeof(FlashQuicklinkRecord),
            static (record, bytes, textOffset) => new Quicklink(
                MemoryMarshal.Read<long>(record),
                ListBlock.Text(record, 8, bytes, textOffset),
                ListBlock.Text(record, 16, bytes, textOffset),
                record.Length >= sizeof(FlashQuicklinkRecordV2) ? ListBlock.Text(record, 24, bytes, textOffset) : "",
                record.Length >= sizeof(FlashQuicklinkRecordV2) ? ListBlock.Text(record, 32, bytes, textOffset) : "",
                record.Length >= sizeof(FlashQuicklinkRecordV2)
                    && (MemoryMarshal.Read<uint>(record[40..]) & NativeMethods.FLASH_QUICKLINK_FLAG_APP_MISSING) != 0,
                record.Length >= sizeof(FlashQuicklinkRecordV2)
                    && (MemoryMarshal.Read<uint>(record[40..]) & NativeMethods.FLASH_QUICKLINK_FLAG_OPENS_IN_FLASH) != 0,
                record.Length >= sizeof(FlashQuicklinkRecordV2)
                    && (MemoryMarshal.Read<uint>(record[40..]) & NativeMethods.FLASH_QUICKLINK_FLAG_PREFER_EXISTING_TAB) != 0));
    }
}
