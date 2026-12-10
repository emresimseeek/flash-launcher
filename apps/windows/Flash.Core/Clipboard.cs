using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>What a clip holds; same numbers as the native <c>FlashClipKind</c>.</summary>
public enum ClipKind : uint
{
    /// <summary>Plain text, maybe with HTML and RTF.</summary>
    Text = 1,
    /// <summary>A PNG image.</summary>
    Image = 2,
    /// <summary>A list of file paths.</summary>
    Files = 3,
}

/// <summary>One copy as the app saw it. The app drops secret-marked copies before calling.</summary>
public abstract record ClipContent;

/// <summary>Plain text, with the rich formats the copy carried.</summary>
/// <param name="Text">The plain text.</param>
/// <param name="Html">HTML bytes, or null.</param>
/// <param name="Rtf">RTF bytes, or null.</param>
public sealed record TextClip(string Text, byte[]? Html = null, byte[]? Rtf = null) : ClipContent;

/// <summary>A PNG image.</summary>
/// <param name="Png">The PNG bytes.</param>
public sealed record ImageClip(byte[] Png) : ClipContent;

/// <summary>Copied files.</summary>
/// <param name="Paths">The paths, in the order they were copied.</param>
public sealed record FilesClip(IReadOnlyList<string> Paths) : ClipContent;

/// <summary>One clip as <see cref="Core.Clip(string)"/> reads it; paths are absolute and present only
/// when the file exists.</summary>
/// <param name="Id">The 64-char hex id a <see cref="FlashActionKind.PasteClip"/> action carries.</param>
/// <param name="Kind">What it holds.</param>
/// <param name="Text">Plain text; for files the paths joined by "\n"; empty for images.</param>
/// <param name="FilePaths">The paths of a files clip; empty otherwise.</param>
/// <param name="SourceApp">The app it came from, or null.</param>
/// <param name="ImagePath">The PNG file, or null.</param>
/// <param name="HtmlPath">The HTML side file, or null.</param>
/// <param name="RtfPath">The RTF side file, or null.</param>
/// <param name="CopiedAt">When it was first copied.</param>
/// <param name="LastUsedAt">When it was last copied or pasted.</param>
public sealed record Clip(
    string Id,
    ClipKind Kind,
    string Text,
    IReadOnlyList<string> FilePaths,
    string? SourceApp,
    string? ImagePath,
    string? HtmlPath,
    string? RtfPath,
    DateTimeOffset CopiedAt,
    DateTimeOffset LastUsedAt);

/// <summary>Which clips <see cref="Core.ClearClips"/> removes; same numbers as <c>FlashClipClear</c>.</summary>
public enum ClipClear : uint
{
    /// <summary>Every clip, including pinned clips.</summary>
    All = 0,
    /// <summary>Clips last used before a time, including pinned clips.</summary>
    LastUsedBefore = 1,
    /// <summary>Every clip that is not pinned.</summary>
    Unpinned = 2,
    /// <summary>Unpinned clips last used before a time.</summary>
    UnpinnedLastUsedBefore = 3,
}

public sealed partial class Core
{
    /// <summary>Hands one copy to the core. It hashes and folds the item before returning and never waits
    /// for the disk, so call it off the UI thread. A copy the core does not keep (blank, too large, from an
    /// ignored app) still returns normally.</summary>
    public unsafe void ClipboardChanged(ClipContent content, string? sourceApp = null)
    {
        ArgumentNullException.ThrowIfNull(content);
        var (kind, text, html, rtf, png, paths) = content switch
        {
            TextClip t => (ClipKind.Text, t.Text, t.Html ?? [], t.Rtf ?? [], Array.Empty<byte>(), (IReadOnlyList<string>)[]),
            ImageClip i => (ClipKind.Image, "", [], [], i.Png, []),
            FilesClip f => (ClipKind.Files, "", [], [], [], f.Paths),
            _ => throw new ArgumentException("unknown clip content", nameof(content)),
        };
        var textBytes = Encoding.UTF8.GetBytes(text);
        var sourceBytes = Encoding.UTF8.GetBytes(sourceApp ?? "");
        // Every path in one buffer, so one pinned array backs all their FlashStrs.
        var encoded = paths.Select(p => Encoding.UTF8.GetBytes(p)).ToArray();
        var joined = new byte[encoded.Sum(p => p.Length)];
        var starts = new int[encoded.Length];
        var at = 0;
        for (var i = 0; i < encoded.Length; i++)
        {
            starts[i] = at;
            encoded[i].CopyTo(joined, at);
            at += encoded[i].Length;
        }
        var strs = new FlashStr[encoded.Length];
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* t = textBytes)
        fixed (byte* s = sourceBytes)
        fixed (byte* h = html)
        fixed (byte* r = rtf)
        fixed (byte* g = png)
        fixed (byte* j = joined)
        fixed (FlashStr* list = strs)
        {
            for (var i = 0; i < strs.Length; i++)
            {
                strs[i] = new FlashStr { ptr = j + starts[i], len = (nuint)encoded[i].Length };
            }
            var item = new FlashClipItem
            {
                struct_size = (uint)sizeof(FlashClipItem),
                kind = (uint)kind,
                text = new FlashStr { ptr = t, len = (nuint)textBytes.Length },
                html = new FlashBytes { ptr = h, len = (nuint)html.Length },
                rtf = new FlashBytes { ptr = r, len = (nuint)rtf.Length },
                png = new FlashBytes { ptr = g, len = (nuint)png.Length },
                paths = strs.Length == 0 ? null : list,
                path_count = (nuint)strs.Length,
                source_app = new FlashStr { ptr = s, len = (nuint)sourceBytes.Length },
            };
            using var lease = Acquire();
            status = NativeMethods.flash_clipboard_changed(lease.Raw, &item, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>The clip with this id; a clip still queued for the disk is written first.</summary>
    public unsafe Clip Clip(string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        var idBytes = Encoding.UTF8.GetBytes(id);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* p = idBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_clip_get(lease.Raw, p, (nuint)idBytes.Length, &block, &error);
        }
        FlashException.Check(status, error);
        var clips = ListBlock.Read(block, FlashListKind.Clip, sizeof(FlashClipRecord), static (record, bytes, textOffset) =>
        {
            static string? Optional(string value) => value.Length == 0 ? null : value;
            var kind = (ClipKind)MemoryMarshal.Read<uint>(record[16..]);
            var text = ListBlock.Text(record, 32, bytes, textOffset);
            return new Clip(
                ListBlock.Text(record, 24, bytes, textOffset),
                kind,
                text,
                kind == ClipKind.Files ? text.Split('\n') : [],
                Optional(ListBlock.Text(record, 40, bytes, textOffset)),
                Optional(ListBlock.Text(record, 48, bytes, textOffset)),
                Optional(ListBlock.Text(record, 56, bytes, textOffset)),
                Optional(ListBlock.Text(record, 64, bytes, textOffset)),
                DateTimeOffset.FromUnixTimeMilliseconds(MemoryMarshal.Read<long>(record)),
                DateTimeOffset.FromUnixTimeMilliseconds(MemoryMarshal.Read<long>(record[8..])));
        });
        return clips.Count == 1
            ? clips[0]
            : throw new FlashException(FlashErrorKind.Internal, "clip block is invalid", $"{clips.Count} records");
    }

    /// <summary>Removes one clip and its files; an unknown id throws NotFound.</summary>
    public unsafe void DeleteClip(string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        var idBytes = Encoding.UTF8.GetBytes(id);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* p = idBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_clip_delete(lease.Raw, p, (nuint)idBytes.Length, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Pins or unpins one clip; an unknown id throws NotFound and exceeding 50 pins throws
    /// InvalidArgument.</summary>
    public unsafe void SetClipPinned(string id, bool pinned)
    {
        ArgumentNullException.ThrowIfNull(id);
        var idBytes = Encoding.UTF8.GetBytes(id);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* p = idBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_clip_set_pinned(
                lease.Raw, p, (nuint)idBytes.Length, pinned ? 1u : 0u, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Removes clips and returns how many went; <see cref="ClipClear.LastUsedBefore"/> needs
    /// <paramref name="before"/>.</summary>
    public unsafe ulong ClearClips(ClipClear mode, DateTimeOffset? before = null)
    {
        var beforeMs = before?.ToUnixTimeMilliseconds() ?? 0;
        ulong removed = 0;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_clip_clear(lease.Raw, (uint)mode, beforeMs, &removed, &error);
        }
        FlashException.Check(status, error);
        return removed;
    }
}
