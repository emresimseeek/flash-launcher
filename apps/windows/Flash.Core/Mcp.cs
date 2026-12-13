using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Event raised when Flash MCP Hub gateway, servers, clients, ACL, or watch traffic changes.</summary>
public sealed record McpChangedEvent() : FlashEvent;

public sealed partial class Core
{
    /// <summary>Returns the current Flash MCP Hub state as a UTF-8 JSON string (never contains secrets).</summary>
    public unsafe string McpStateJson()
    {
        var outJson = default(FlashStr);
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_mcp_state_json(lease.Raw, &outJson, &error);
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

    /// <summary>Executes one JSON-encoded Flash MCP Hub command and returns its JSON response.</summary>
    public unsafe string McpCommandJson(string commandJson)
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
            status = NativeMethods.flash_mcp_command_json(lease.Raw, rawCmd, &outJson, &error);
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
