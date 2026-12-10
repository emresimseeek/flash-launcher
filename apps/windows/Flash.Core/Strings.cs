using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

internal static class Strings
{
    public static unsafe string Read(FlashStr slice) =>
        slice.len == 0 ? "" : Encoding.UTF8.GetString(slice.ptr, checked((int)slice.len));
}
