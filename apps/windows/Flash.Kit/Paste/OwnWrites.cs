using System.Text;

namespace Flash.Kit.Paste;

/// <summary>The sequence numbers of Flash's own temporary write, restore and concealed copy, which the watcher skips.
/// Written on the clipboard thread, read there too.</summary>
public sealed class OwnWrites
{
    /// <summary>The sequence number after the last temporary write.</summary>
    public uint WriteSeq { get; internal set; }

    /// <summary>The sequence number after the last restore (or clear of a marked save).</summary>
    public uint RestoreSeq { get; internal set; }

    /// <summary>The sequence number after the last concealed copy, or after its clear.</summary>
    public uint ConcealedSeq { get; internal set; }

    /// <summary>Whether <paramref name="sequence"/> is one of Flash's own.</summary>
    public bool IsOwn(uint sequence) => sequence != 0 && (Guarding || sequence == WriteSeq || sequence == RestoreSeq || sequence == ConcealedSeq);

    /// <summary>Whether a selection copy is in flight: its Ctrl+C lands in the clipboard for a moment and is given
    /// back, so nothing copied meanwhile is the user's to keep.</summary>
    public bool Guarding { get; internal set; }
}

/// <summary>Builds the bytes of the formats Flash writes.</summary>
public static class ClipData
{
    /// <summary>Text with every line ending as CR LF, the clipboard's text convention on Windows.</summary>
    public static string Crlf(string text) => text.Replace("\r\n", "\n", StringComparison.Ordinal).Replace("\n", "\r\n", StringComparison.Ordinal);

    /// <summary>CF_UNICODETEXT: UTF-16 with its terminating NUL.</summary>
    public static SavedFormat UnicodeText(string text) =>
        new(StandardFormats.UnicodeText, Encoding.Unicode.GetBytes(Crlf(text) + "\0"));

    /// <summary>The largest rich side file written back, the capture's own cap for a side format.</summary>
    public const long MaxSideBytes = 10L << 20;

    /// <summary>A text clip: CF_UNICODETEXT, then "HTML Format" and "Rich Text Format" with the bytes the
    /// capture stored, each only when its side file was read, so a rich copy pastes back rich.</summary>
    public static List<SavedFormat> Text(string text, Clipboard.CaptureFormats ids, byte[]? html, byte[]? rtf)
    {
        var formats = new List<SavedFormat>(3) { UnicodeText(text) };
        if (html is { Length: > 0 })
        {
            formats.Add(new(ids.Html, html));
        }
        if (rtf is { Length: > 0 })
        {
            formats.Add(new(ids.Rtf, rtf));
        }
        return formats;
    }

    /// <summary>CF_HDROP: the 20-byte DROPFILES header (wide names) and the double-NUL list.</summary>
    public static SavedFormat Files(IReadOnlyList<string> paths)
    {
        var list = Encoding.Unicode.GetBytes(string.Concat(paths.Select(p => p + "\0")) + "\0");
        var data = new byte[20 + list.Length];
        BitConverter.GetBytes(20u).CopyTo(data, 0);
        BitConverter.GetBytes(1u).CopyTo(data, 16);
        list.CopyTo(data, 20);
        return new SavedFormat(StandardFormats.HDrop, data);
    }
}
