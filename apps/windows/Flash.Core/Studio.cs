using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Event raised when Theme Studio, Root Search Widgets, Encrypted Backups, BYO-Folder Sync, or Cloud E2EE state changes.</summary>
public sealed record StudioChangedEvent() : FlashEvent;

public sealed partial class Core
{
    /// <summary>Returns the current redacted M7 Studio state snapshot as UTF-8 JSON (never contains passphrases or recovery keys).</summary>
    public unsafe string StudioStateJson()
    {
        var outJson = default(FlashStr);
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_studio_state_json(lease.Raw, &outJson, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return Strings.Read(outJson);
        }
        finally
        {
            NativeMethods.flash_string_free(outJson);
        }
    }

    /// <summary>Executes one JSON-encoded M7 Studio command and returns its UTF-8 JSON response.</summary>
    public unsafe string StudioCommandJson(string commandJson)
    {
        ArgumentNullException.ThrowIfNull(commandJson);
        var cmdBytes = Encoding.UTF8.GetBytes(commandJson);
        var outJson = default(FlashStr);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* cmdPtr = cmdBytes)
        {
            var rawCmd = new FlashStr
            {
                ptr = cmdBytes.Length > 0 ? cmdPtr : null,
                len = (nuint)cmdBytes.Length,
            };
            using var lease = Acquire();
            status = NativeMethods.flash_studio_command_json(lease.Raw, rawCmd, &outJson, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return Strings.Read(outJson);
        }
        finally
        {
            NativeMethods.flash_string_free(outJson);
        }
    }
}
