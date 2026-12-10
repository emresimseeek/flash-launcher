using System.Text;

namespace Flash.Kit.Files;

/// <summary>The one way a path under a root is built for the core, and how long paths reach the OS.</summary>
public static class FilePaths
{
    /// <summary>The core's longest path in one change record, in UTF-8 bytes.</summary>
    public const int MaxRecordBytes = 4096;

    /// <summary>From this length on a path goes to a Win32 call with the verbatim prefix, as the core's
    /// standard library does for its own calls.</summary>
    public const int VerbatimFrom = 248;

    private const string Verbatim = @"\\?\";
    private const string VerbatimUnc = @"\\?\UNC\";

    /// <summary>The folder and a name below it with exactly one separator between: a drive root already
    /// ends with one, and a doubled separator is an empty component, which makes the core refuse the
    /// whole batch.</summary>
    public static string Join(string folder, string relative)
    {
        var name = relative.TrimStart('\\');
        if (name.Length == 0)
        {
            return folder;
        }
        return folder.EndsWith('\\') ? folder + name : folder + "\\" + name;
    }

    /// <summary>The folder a path sits in, or null for a path with no separator left.</summary>
    public static string? Parent(string path)
    {
        var at = path.LastIndexOf('\\');
        if (at < 0)
        {
            return null;
        }
        // "C:\x" has the drive root as its parent, and a drive root keeps its separator.
        return at > 0 && path[at - 1] == ':' ? path[..(at + 1)] : path[..at];
    }

    /// <summary>The path's length in UTF-8 bytes, the unit of the core's limit.</summary>
    public static int Utf8Bytes(string path) => Encoding.UTF8.GetByteCount(path);

    /// <summary>The spelling a Win32 call gets: long paths take the verbatim prefix (the UNC form for a
    /// share); a path that has a prefix already keeps it.</summary>
    public static string ForWin32(string path)
    {
        if (path.Length < VerbatimFrom || path.StartsWith(Verbatim, StringComparison.Ordinal) || path.StartsWith(@"\\.\", StringComparison.Ordinal))
        {
            return path;
        }
        return path.StartsWith(@"\\", StringComparison.Ordinal) ? VerbatimUnc + path[2..] : Verbatim + path;
    }

    /// <summary>A Win32 result with the prefix <see cref="ForWin32"/> added taken off again, so it can be
    /// compared with or joined to the core's spelling of <paramref name="asked"/>.</summary>
    public static string WithoutAddedPrefix(string asked, string result)
    {
        if (asked.StartsWith(Verbatim, StringComparison.Ordinal))
        {
            return result;
        }
        if (result.StartsWith(VerbatimUnc, StringComparison.Ordinal))
        {
            return @"\\" + result[VerbatimUnc.Length..];
        }
        return result.StartsWith(Verbatim, StringComparison.Ordinal) ? result[Verbatim.Length..] : result;
    }
}
