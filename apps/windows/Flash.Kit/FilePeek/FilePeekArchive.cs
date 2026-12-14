using System.Globalization;
using System.IO.Compression;
using System.Text;
using Flash.Kit.FileShelf;

namespace Flash.Kit.FilePeek;

/// <summary>One file or folder inside an archive, as the preview lists it.</summary>
public sealed record FilePeekArchiveEntry(string Name, ulong Size, bool IsFolder);

/// <summary>
/// Read-only ZIP listing for the preview: only the archive's central directory is read, nothing is
/// extracted or decompressed, and entry names are shown as text, never used as paths.
/// </summary>
public static class FilePeekArchive
{
    /// <summary>Most entries listed; the summary still counts every entry.</summary>
    public const int MaxListedEntries = 200;

    /// <summary>Longest entry name shown, in UTF-16 units.</summary>
    public const int MaxNameChars = 260;

    /// <summary>Lists the archive at <paramref name="path"/>; a damaged or unsupported archive gives an error notice.</summary>
    public static FilePeekSnapshot Inspect(
        string path,
        string name,
        string ext,
        ulong byteSize,
        string formattedSize,
        DateTimeOffset? modifiedUtc,
        bool isReadOnly)
    {
        var entries = new List<FilePeekArchiveEntry>(MaxListedEntries);
        var total = 0;
        ulong unpacked = 0;
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var zip = new ZipArchive(stream, ZipArchiveMode.Read, leaveOpen: false);
            foreach (var entry in zip.Entries)
            {
                total++;
                var isFolder = entry.FullName.EndsWith('/') || entry.FullName.EndsWith('\\');
                var size = entry.Length > 0 ? (ulong)entry.Length : 0UL;
                unpacked += size;
                if (entries.Count < MaxListedEntries)
                {
                    entries.Add(new FilePeekArchiveEntry(SafeName(entry.FullName), size, isFolder));
                }
            }
        }
        catch (Exception e) when (e is InvalidDataException or IOException or UnauthorizedAccessException or NotSupportedException)
        {
            return Snapshot(path, name, ext, byteSize, formattedSize, modifiedUtc, isReadOnly, [], 0, false,
                $"ZIP · {formattedSize}", "Not a readable ZIP archive.");
        }
        var summary = string.Format(CultureInfo.InvariantCulture, "ZIP · {0} {1} · {2} unpacked",
            total, total == 1 ? "item" : "items", FileShelfModel.FormatBytes(unpacked));
        var notice = total > entries.Count
            ? string.Format(CultureInfo.InvariantCulture, "Showing the first {0} of {1} entries.", entries.Count, total)
            : string.Empty;
        return Snapshot(path, name, ext, byteSize, formattedSize, modifiedUtc, isReadOnly, entries, total,
            total > entries.Count, summary, notice);
    }

    /// <summary>One listing line: the name and, for a file, its unpacked size.</summary>
    public static string FormatEntry(FilePeekArchiveEntry entry) =>
        entry.IsFolder ? entry.Name : $"{entry.Name}  ·  {FileShelfModel.FormatBytes(entry.Size)}";

    /// <summary>An entry name made safe to show: control characters become spaces and long names are cut.</summary>
    public static string SafeName(string? raw)
    {
        if (string.IsNullOrEmpty(raw))
        {
            return "(unnamed)";
        }
        var sb = new StringBuilder(Math.Min(raw.Length, MaxNameChars));
        foreach (var c in raw)
        {
            if (sb.Length >= MaxNameChars)
            {
                break;
            }
            _ = sb.Append(char.IsControl(c) ? ' ' : c);
        }
        return sb.ToString();
    }

    private static FilePeekSnapshot Snapshot(
        string path,
        string name,
        string ext,
        ulong byteSize,
        string formattedSize,
        DateTimeOffset? modifiedUtc,
        bool isReadOnly,
        IReadOnlyList<FilePeekArchiveEntry> entries,
        int total,
        bool truncated,
        string summary,
        string notice) =>
        new(
            Kind: FilePeekKind.Archive,
            FullPath: path,
            FileName: name,
            Extension: ext,
            ByteSize: byteSize,
            FormattedSize: formattedSize,
            ModifiedUtc: modifiedUtc,
            IsReadOnly: isReadOnly,
            TextContent: string.Empty,
            LineCount: 0,
            WordCount: 0,
            Truncated: truncated,
            FolderChildCount: total,
            FolderCountTruncated: truncated,
            FolderEntries: entries.Select(FormatEntry).ToList(),
            SummaryBadge: summary,
            NoticeMessage: notice,
            ArchiveEntries: entries);
}

/// <summary>Which highlighter a text preview uses.</summary>
public static class FilePeekLanguage
{
    /// <summary>Longest text coloured, in UTF-16 units: past it the preview shows plain text, so a large file
    /// never builds tens of thousands of text runs on the UI thread.</summary>
    public const int MaxHighlightChars = 32 * 1024;

    private static readonly HashSet<string> _plain = new(StringComparer.OrdinalIgnoreCase) { ".txt", ".csv" };

    /// <summary>The tokenizer's language for <paramref name="extension"/> (the extension without its dot), or empty
    /// for plain text, which is shown without colours.</summary>
    public static string For(string? extension)
    {
        if (string.IsNullOrEmpty(extension) || _plain.Contains(extension))
        {
            return string.Empty;
        }
        return extension.TrimStart('.').ToLowerInvariant();
    }

    /// <summary>Whether <paramref name="snapshot"/> is shown with colours.</summary>
    public static bool ShouldHighlight(FilePeekSnapshot snapshot) =>
        snapshot.Kind == FilePeekKind.TextCode
        && snapshot.Language.Length > 0
        && snapshot.TextContent.Length <= MaxHighlightChars;
}

/// <summary>Text for the PDF preview, which the app fills from the system PDF reader.</summary>
public static class FilePeekPdf
{
    /// <summary>Shown when the document cannot be opened (password-protected or damaged).</summary>
    public const string UnreadableNotice = "This PDF is protected or damaged, so only its details are shown.";

    /// <summary>The summary once the page count is known.</summary>
    public static string Summary(uint pages, string formattedSize) => string.Format(
        CultureInfo.InvariantCulture, "PDF · {0} {1} · {2}", pages, pages == 1 ? "page" : "pages", formattedSize);
}
