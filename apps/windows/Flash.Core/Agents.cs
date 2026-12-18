using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Event raised when Flash Sparks (Agents) state, runs, approvals, or remote peers change.</summary>
public sealed record AgentsChangedEvent() : FlashEvent;

public sealed partial class Core
{
    /// <summary>Returns the current redacted Flash Sparks state as UTF-8 JSON (never contains raw secrets or tokens).</summary>
    public unsafe string AgentsStateJson()
    {
        var outJson = default(FlashStr);
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_agents_state_json(lease.Raw, &outJson, &error);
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

    /// <summary>Executes one JSON-encoded Flash Sparks command and returns its JSON response.</summary>
    public unsafe string AgentsCommandJson(string commandJson)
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
            status = NativeMethods.flash_agents_command_json(lease.Raw, rawCmd, &outJson, &error);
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
