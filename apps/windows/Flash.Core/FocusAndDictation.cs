using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Event raised when Flash Focus session or category state changes.</summary>
public sealed record FocusChangedEvent() : FlashEvent;

/// <summary>Event raised when local offline Dictation history changes.</summary>
public sealed record DictationChangedEvent() : FlashEvent;

public sealed partial class Core
{
    /// <summary>Returns the current Flash Focus state as a UTF-8 JSON string.</summary>
    public unsafe string FocusStateJson()
    {
        var outJson = default(FlashStr);
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_focus_state_json(lease.Raw, &outJson, &error);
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

    /// <summary>Executes one JSON-encoded Flash Focus command and returns its JSON response.</summary>
    public unsafe string FocusCommandJson(string commandJson)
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
            status = NativeMethods.flash_focus_command_json(lease.Raw, rawCmd, &outJson, &error);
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

    /// <summary>Executes one JSON-encoded offline Dictation command and returns its JSON response.</summary>
    public unsafe string DictationCommandJson(string commandJson)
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
            status = NativeMethods.flash_dictation_command_json(lease.Raw, rawCmd, &outJson, &error);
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
