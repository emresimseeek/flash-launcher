using Flash.Kit.Files;
using Windows.Win32;

namespace Flash.App.Platform;

/// <summary>Short names to long ones through GetLongPathNameW: the verbatim prefix is added for a long
/// path and taken off the result, so what comes back is spelled like the path that went in.</summary>
internal sealed class LongNames : ILongNames
{
    public unsafe string? Expand(string path)
    {
        var asked = FilePaths.ForWin32(path);
        Span<char> small = stackalloc char[512];
        uint length;
        fixed (char* p = asked)
        fixed (char* b = small)
        {
            length = PInvoke.GetLongPathName(p, b, (uint)small.Length);
        }
        if (length == 0)
        {
            return null;
        }
        if (length < small.Length)
        {
            return FilePaths.WithoutAddedPrefix(path, new string(small[..(int)length]));
        }
        // Too small: the call said how many characters, terminator included.
        var big = new char[length];
        fixed (char* p = asked)
        fixed (char* b = big)
        {
            length = PInvoke.GetLongPathName(p, b, (uint)big.Length);
        }
        return length == 0 || length >= big.Length ? null : FilePaths.WithoutAddedPrefix(path, new string(big, 0, (int)length));
    }
}
