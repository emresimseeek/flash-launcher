using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Flags describing one file-selection item (<c>FLASH_FILE_SELECTION_FLAG_*</c>).</summary>
[Flags]
public enum FileSelectionFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>The item is a folder.</summary>
    Dir = NativeMethods.FLASH_FILE_SELECTION_FLAG_DIR,
    /// <summary>macOS: a bundle the file manager shows as one item.</summary>
    Package = NativeMethods.FLASH_FILE_SELECTION_FLAG_PACKAGE,
    /// <summary>Nothing was selected; this sole record is the window's current folder.</summary>
    CurrentFolder = NativeMethods.FLASH_FILE_SELECTION_FLAG_CURRENT_FOLDER,
}

/// <summary>One selected file or folder passed to <see cref="Core.SetFileSelection"/>.</summary>
public sealed record FileSelectionRecord(
    string Path,
    FileSelectionFlags Flags = FileSelectionFlags.None);

/// <summary>Flags describing the active browser tab (<c>FLASH_TAB_FLAG_*</c>).</summary>
[Flags]
public enum TabFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>The tab's browser has a reading list Flash can add to.</summary>
    CanReadingList = NativeMethods.FLASH_TAB_FLAG_CAN_READING_LIST,
}

/// <summary>Active browser tab passed to <see cref="Core.SetFrontTab"/>.</summary>
public sealed record TabRecord(
    string Title,
    string Url,
    string IconKey = "",
    TabFlags Flags = TabFlags.None);

/// <summary>Flags describing one now-playing track (<c>FLASH_TRACK_FLAG_*</c>).</summary>
[Flags]
public enum TrackFlags : uint
{
    /// <summary>No flags set (paused, cannot favorite).</summary>
    None = 0,
    /// <summary>Playing now; clear means paused.</summary>
    Playing = NativeMethods.FLASH_TRACK_FLAG_PLAYING,
    /// <summary>The player can mark the track as a favorite.</summary>
    CanFavorite = NativeMethods.FLASH_TRACK_FLAG_CAN_FAVORITE,
    /// <summary>The track is currently marked as a favorite.</summary>
    Favorited = NativeMethods.FLASH_TRACK_FLAG_FAVORITED,
}

/// <summary>One playing or paused track passed to <see cref="Core.SetNowPlaying"/>.</summary>
public sealed record TrackRecord(
    string Token,
    string Title,
    string Artist = "",
    string Album = "",
    string AppName = "",
    string IconKey = "",
    TrackFlags Flags = TrackFlags.None);

public sealed partial class Core
{
    /// <summary>Reports the frontmost application's OS identifier to the core (RAM only, never logged).
    /// Passing an empty string clears the held kind.</summary>
    public unsafe void SetFrontApp(string appId)
    {
        ArgumentNullException.ThrowIfNull(appId);
        if (appId.Length == 0)
        {
            FlashError* err = null;
            FlashStatus st;
            using (var lease = Acquire())
            {
                st = NativeMethods.flash_front_app_set(lease.Raw, null, 0, &err);
            }
            FlashException.Check(st, err);
            return;
        }
        var bytes = Encoding.UTF8.GetBytes(appId);
        fixed (byte* ptr = bytes)
        {
            FlashError* err = null;
            FlashStatus st;
            using (var lease = Acquire())
            {
                st = NativeMethods.flash_front_app_set(lease.Raw, ptr, (nuint)bytes.Length, &err);
            }
            FlashException.Check(st, err);
        }
    }

    /// <summary>Replaces the RAM-only file-selection snapshot; an empty list clears it.</summary>
    public unsafe void SetFileSelection(IReadOnlyList<FileSelectionRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        if (records.Count == 0)
        {
            FlashError* err = null;
            FlashStatus st;
            using (var lease = Acquire())
            {
                st = NativeMethods.flash_file_selection_set(
                    lease.Raw, null, 0, (nuint)sizeof(FlashFileSelectionRecord), &err);
            }
            FlashException.Check(st, err);
            return;
        }
        var pins = new List<GCHandle>(records.Count);
        try
        {
            var native = new FlashFileSelectionRecord[records.Count];
            for (var i = 0; i < records.Count; i++)
            {
                var r = records[i];
                var pathBytes = Encoding.UTF8.GetBytes(r.Path);
                var pathPin = GCHandle.Alloc(pathBytes, GCHandleType.Pinned);
                pins.Add(pathPin);
                native[i] = new FlashFileSelectionRecord
                {
                    path = new FlashStr
                    {
                        ptr = pathBytes.Length == 0 ? null : (byte*)pathPin.AddrOfPinnedObject(),
                        len = (nuint)pathBytes.Length,
                    },
                    flags = (uint)r.Flags,
                };
            }
            fixed (FlashFileSelectionRecord* ptr = native)
            {
                FlashError* err = null;
                FlashStatus st;
                using (var lease = Acquire())
                {
                    st = NativeMethods.flash_file_selection_set(
                        lease.Raw, ptr, (nuint)native.Length, (nuint)sizeof(FlashFileSelectionRecord), &err);
                }
                FlashException.Check(st, err);
            }
        }
        finally
        {
            foreach (var pin in pins)
            {
                pin.Free();
            }
        }
    }

    /// <summary>Replaces the RAM-only active browser tab snapshot; passing <c>null</c> clears it.</summary>
    public unsafe void SetFrontTab(TabRecord? tab)
    {
        if (tab is null)
        {
            FlashError* err = null;
            FlashStatus st;
            using (var lease = Acquire())
            {
                st = NativeMethods.flash_front_tab_set(
                    lease.Raw, null, (nuint)sizeof(FlashTabRecord), &err);
            }
            FlashException.Check(st, err);
            return;
        }
        ArgumentNullException.ThrowIfNull(tab.Title);
        ArgumentNullException.ThrowIfNull(tab.Url);
        ArgumentNullException.ThrowIfNull(tab.IconKey);
        var titleBytes = Encoding.UTF8.GetBytes(tab.Title);
        var urlBytes = Encoding.UTF8.GetBytes(tab.Url);
        var iconBytes = Encoding.UTF8.GetBytes(tab.IconKey);
        fixed (byte* titlePtr = titleBytes)
        fixed (byte* urlPtr = urlBytes)
        fixed (byte* iconPtr = iconBytes)
        {
            var native = new FlashTabRecord
            {
                title = new FlashStr
                {
                    ptr = titleBytes.Length == 0 ? null : titlePtr,
                    len = (nuint)titleBytes.Length,
                },
                url = new FlashStr
                {
                    ptr = urlBytes.Length == 0 ? null : urlPtr,
                    len = (nuint)urlBytes.Length,
                },
                icon_key = new FlashStr
                {
                    ptr = iconBytes.Length == 0 ? null : iconPtr,
                    len = (nuint)iconBytes.Length,
                },
                flags = (uint)tab.Flags,
            };
            FlashError* err = null;
            FlashStatus st;
            using (var lease = Acquire())
            {
                st = NativeMethods.flash_front_tab_set(
                    lease.Raw, &native, (nuint)sizeof(FlashTabRecord), &err);
            }
            FlashException.Check(st, err);
        }
    }

    /// <summary>Replaces the RAM-only now-playing tracks snapshot; an empty list clears it.</summary>
    public unsafe void SetNowPlaying(IReadOnlyList<TrackRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        if (records.Count == 0)
        {
            FlashError* err = null;
            FlashStatus st;
            using (var lease = Acquire())
            {
                st = NativeMethods.flash_now_playing_set(
                    lease.Raw, null, 0, (nuint)sizeof(FlashTrackRecord), &err);
            }
            FlashException.Check(st, err);
            return;
        }
        var pins = new List<GCHandle>(records.Count * 6);
        static FlashStr PinUtf8(string value, List<GCHandle> list)
        {
            var bytes = Encoding.UTF8.GetBytes(value);
            if (bytes.Length == 0)
            {
                return new FlashStr { ptr = null, len = 0 };
            }
            var pin = GCHandle.Alloc(bytes, GCHandleType.Pinned);
            list.Add(pin);
            return new FlashStr
            {
                ptr = (byte*)pin.AddrOfPinnedObject(),
                len = (nuint)bytes.Length,
            };
        }
        try
        {
            var native = new FlashTrackRecord[records.Count];
            for (var i = 0; i < records.Count; i++)
            {
                var r = records[i];
                ArgumentNullException.ThrowIfNull(r.Token);
                ArgumentNullException.ThrowIfNull(r.Title);
                ArgumentNullException.ThrowIfNull(r.Artist);
                ArgumentNullException.ThrowIfNull(r.Album);
                ArgumentNullException.ThrowIfNull(r.AppName);
                ArgumentNullException.ThrowIfNull(r.IconKey);
                native[i] = new FlashTrackRecord
                {
                    token = PinUtf8(r.Token, pins),
                    title = PinUtf8(r.Title, pins),
                    artist = PinUtf8(r.Artist, pins),
                    album = PinUtf8(r.Album, pins),
                    app_name = PinUtf8(r.AppName, pins),
                    icon_key = PinUtf8(r.IconKey, pins),
                    flags = (uint)r.Flags,
                };
            }
            fixed (FlashTrackRecord* ptr = native)
            {
                FlashError* err = null;
                FlashStatus st;
                using (var lease = Acquire())
                {
                    st = NativeMethods.flash_now_playing_set(
                        lease.Raw, ptr, (nuint)native.Length, (nuint)sizeof(FlashTrackRecord), &err);
                }
                FlashException.Check(st, err);
            }
        }
        finally
        {
            foreach (var pin in pins)
            {
                pin.Free();
            }
        }
    }
}
