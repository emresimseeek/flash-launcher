using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Event raised when the Flash Browser Extension bridge status, connected browsers, or Focus rules change.</summary>
public sealed record BrowserBridgeChangedEvent() : FlashEvent;

public sealed partial class Core
{
    /// <summary>Returns the current redacted Flash Browser Extension bridge state as UTF-8 JSON (never contains tokens or URLs).</summary>
    public unsafe string BrowserStateJson()
    {
        var outJson = default(FlashStr);
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_browser_state_json(lease.Raw, &outJson, &error);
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

    /// <summary>Executes one JSON-encoded Flash Browser Extension command and returns its UTF-8 JSON response.</summary>
    public unsafe string BrowserCommandJson(string commandJson)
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
            status = NativeMethods.flash_browser_command_json(lease.Raw, rawCmd, &outJson, &error);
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
