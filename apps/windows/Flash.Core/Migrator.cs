using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

public sealed partial class Core
{
    /// <summary>Executes one JSON-encoded 30-Second Full Migrator command (<c>formats</c>, <c>preview</c>, or <c>apply</c>) and returns its UTF-8 JSON response.</summary>
    public unsafe string MigratorCommandJson(string commandJson)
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
            status = NativeMethods.flash_migrator_command_json(lease.Raw, rawCmd, &outJson, &error);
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
