using Flash.Kit.Files;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Storage.FileSystem;

namespace Flash.App.Platform;

/// <summary>
/// The file system as the watch plan sees it: one listing per root (names and the listing's own
/// attributes and reparse tags, no open of any entry), existence checks after a watch stops, and the
/// volume kind of a root. Long paths take the verbatim prefix here, and it never leaves this class.
/// </summary>
internal sealed class VolumeInfo : IFolderSystem
{
    private const uint DriveNoRootDir = 1;
    private const uint DriveRemovable = 2;
    private const uint DriveRemote = 4;
    private const uint DriveCdRom = 5;

    public unsafe IReadOnlyList<FolderEntry>? Folders(string folder, out int error)
    {
        error = 0;
        var entries = new List<FolderEntry>();
        var pattern = FilePaths.ForWin32(FilePaths.Join(folder, "*"));
        WIN32_FIND_DATAW data;
        HANDLE find;
        fixed (char* p = pattern)
        {
            // The basic level skips the short names, which the plan never needs.
            find = PInvoke.FindFirstFileEx(p, FINDEX_INFO_LEVELS.FindExInfoBasic, &data, FINDEX_SEARCH_OPS.FindExSearchLimitToDirectories, null, FIND_FIRST_EX_FLAGS.FIND_FIRST_EX_LARGE_FETCH);
        }
        if ((nint)find.Value == -1)
        {
            error = System.Runtime.InteropServices.Marshal.GetLastPInvokeError();
            return null;
        }
        try
        {
            do
            {
                var entry = Entry(in data);
                // The search op is only a hint, so files are filtered here.
                if (entry.IsDirectory && entry.Name is not "." and not "..")
                {
                    entries.Add(entry);
                }
            }
            while (PInvoke.FindNextFile(find, &data));
        }
        finally
        {
            _ = PInvoke.FindClose(find);
        }
        return entries;
    }

    public unsafe FolderEntry? Entry(string path)
    {
        var spelled = FilePaths.ForWin32(path);
        WIN32_FIND_DATAW data;
        HANDLE find;
        fixed (char* p = spelled)
        {
            find = PInvoke.FindFirstFileEx(p, FINDEX_INFO_LEVELS.FindExInfoBasic, &data, FINDEX_SEARCH_OPS.FindExSearchNameMatch, null, 0);
        }
        if ((nint)find.Value == -1)
        {
            return null;
        }
        _ = PInvoke.FindClose(find);
        return Entry(in data);
    }

    public Reach Reach(string folder)
    {
        if (Directory.Exists(folder))
        {
            return Kit.Files.Reach.Present;
        }
        if (VolumeOf(folder) is not { } volume || DriveType(volume) == DriveNoRootDir)
        {
            return Kit.Files.Reach.Unreachable;
        }
        return Directory.Exists(volume) ? Kit.Files.Reach.Gone : Kit.Files.Reach.Unreachable;
    }

    public VolumeKind Volume(string folder)
    {
        if (folder.StartsWith(@"\\", StringComparison.Ordinal) && !folder.StartsWith(@"\\?\", StringComparison.Ordinal) && !folder.StartsWith(@"\\.\", StringComparison.Ordinal))
        {
            return VolumeKind.Network;
        }
        if (VolumeOf(folder) is not { } volume)
        {
            return VolumeKind.Fixed;
        }
        return DriveType(volume) switch
        {
            DriveRemovable or DriveCdRom => VolumeKind.Removable,
            DriveRemote => VolumeKind.Network,
            _ => VolumeKind.Fixed,
        };
    }

    private static unsafe FolderEntry Entry(in WIN32_FIND_DATAW data)
    {
        var name = data.cFileName.ToString();
        // The tag field means something only for a reparse point.
        var tag = (data.dwFileAttributes & FolderEntry.ReparsePointBit) != 0 ? data.dwReserved0 : 0;
        return new FolderEntry(name, data.dwFileAttributes, tag);
    }

    private static unsafe string? VolumeOf(string folder)
    {
        var asked = FilePaths.ForWin32(folder);
        // The volume path is never longer than the path it came from, plus its trailing separator.
        var buffer = new char[asked.Length + 2];
        fixed (char* p = asked)
        fixed (char* b = buffer)
        {
            if (!PInvoke.GetVolumePathName(p, b, (uint)buffer.Length))
            {
                return null;
            }
        }
        var end = Array.IndexOf(buffer, '\0');
        var volume = new string(buffer, 0, end < 0 ? buffer.Length : end);
        return volume.EndsWith('\\') ? volume : volume + "\\";
    }

    private static unsafe uint DriveType(string volume)
    {
        fixed (char* p = volume)
        {
            return PInvoke.GetDriveType(p);
        }
    }
}
