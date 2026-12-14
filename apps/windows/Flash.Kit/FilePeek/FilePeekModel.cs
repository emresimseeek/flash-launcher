using System.Globalization;
using System.Text;
using Flash.Core;
using Flash.Kit.FileShelf;

namespace Flash.Kit.FilePeek;

/// <summary>Shared size caps and layout bounds for Windows Spacebar File Peek.</summary>
public static class FilePeekMetrics
{
    /// <summary>Maximum byte budget read from a text or source code file (128 KiB).</summary>
    public const int MaxTextBytes = 128 * 1024;

    /// <summary>Maximum number of lines displayed in a text or source code preview.</summary>
    public const int MaxTextLines = 400;

    /// <summary>Maximum number of direct directory entries scanned before reporting a capped count.</summary>
    public const int MaxFolderScanEntries = 500;

    /// <summary>Maximum number of child names shown in a folder preview.</summary>
    public const int MaxFolderPreviewEntries = 20;

    /// <summary>Default preview window width in effective pixels.</summary>
    public const double PanelWidth = 720.0;

    /// <summary>Default preview window height in effective pixels.</summary>
    public const double PanelHeight = 520.0;

    /// <summary>Minimum preview window width in effective pixels.</summary>
    public const double MinPanelWidth = 420.0;

    /// <summary>Minimum preview window height in effective pixels.</summary>
    public const double MinPanelHeight = 300.0;

    /// <summary>Margin kept inside the monitor work area when centering the preview window.</summary>
    public const double ScreenMargin = 32.0;
}

/// <summary>Resolved preview mode for a filesystem target.</summary>
public enum FilePeekKind
{
    /// <summary>Raster image preview.</summary>
    Image,

    /// <summary>UTF-8 text or source code preview.</summary>
    TextCode,

    /// <summary>Directory metadata and direct child listing.</summary>
    Folder,

    /// <summary>Non-text binary file metadata summary.</summary>
    BinaryInfo,

    /// <summary>Sensitive key or environment file with raw content redacted.</summary>
    SensitiveRedacted,

    /// <summary>Missing or unreadable filesystem target.</summary>
    Error,

    /// <summary>Cloud or offline placeholder shown from metadata only, so peeking never downloads it.</summary>
    OnlineOnly,

    /// <summary>PDF document: page count and the first page, rendered by the app.</summary>
    Pdf,

    /// <summary>ZIP archive: a read-only listing of its entries.</summary>
    Archive,
}

/// <summary>Shared identity for the Windows-side Quick Peek row action.</summary>
public static class FilePeekAction
{
    /// <summary>Display title in the actions panel.</summary>
    public const string Title = "Quick Peek";

    private const string SentinelIcon = "flash.file_peek";

    /// <summary>Creates the synthetic actions-panel entry for previewing an eligible filesystem row.</summary>
    public static RowAction CreateRowAction() =>
        new(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: new Shortcut(' ', Primary: true, Shift: false, Alt: true),
            Title: Title,
            Footer: Title,
            NamesFrontApp: false,
            Icon: SentinelIcon);

    /// <summary>Returns true when <paramref name="action"/> is the synthetic Quick Peek entry.</summary>
    public static bool IsMatch(RowAction action) =>
        action.Icon == SentinelIcon && action.Title == Title;
}

/// <summary>Integer rectangle in effective pixels used for headless preview placement tests.</summary>
public readonly record struct FilePeekBounds(int X, int Y, int Width, int Height);

/// <summary>Immutable read-only preview snapshot of a file or directory.</summary>
public sealed record FilePeekSnapshot(
    FilePeekKind Kind,
    string FullPath,
    string FileName,
    string Extension,
    ulong ByteSize,
    string FormattedSize,
    DateTimeOffset? ModifiedUtc,
    bool IsReadOnly,
    string TextContent,
    int LineCount,
    int WordCount,
    bool Truncated,
    int FolderChildCount,
    bool FolderCountTruncated,
    IReadOnlyList<string> FolderEntries,
    string SummaryBadge,
    string NoticeMessage,
    IReadOnlyList<FilePeekArchiveEntry>? ArchiveEntries = null,
    string Language = "");

/// <summary>Pure C# file classifier and bounded read-only inspector for Quick Peek.</summary>
public static class FilePeekModel
{
    private static readonly HashSet<string> _imageExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif", ".ico",
    };

    private static readonly HashSet<string> _textExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".txt", ".md", ".json", ".yaml", ".yml", ".toml", ".rs", ".cs", ".ts", ".tsx",
        ".js", ".jsx", ".py", ".swift", ".xml", ".xaml", ".html", ".css", ".log", ".csv",
        ".ini", ".sh", ".ps1", ".sql", ".cfg", ".conf",
    };

    private static readonly HashSet<string> _sensitiveExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".pem", ".key", ".p12", ".pfx",
    };

    private static readonly HashSet<string> _sensitiveFileNames = new(StringComparer.OrdinalIgnoreCase)
    {
        ".env", "id_rsa", "id_ed25519", "id_ecdsa", "id_dsa",
    };

    private static readonly string[] _safeEnvSuffixes =
    {
        ".env.example", ".env.sample", ".env.template",
    };

    // Win32 FILE_ATTRIBUTE_RECALL_ON_OPEN and FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, which FileAttributes
    // has no names for; FileSystemInfo passes the raw bits through.
    private const FileAttributes RecallOnOpen = (FileAttributes)0x00040000;
    private const FileAttributes RecallOnDataAccess = (FileAttributes)0x00400000;

    private const string OnlineOnlyNotice = "Stored online only. Preview skipped so peeking does not download it.";

    /// <summary>
    /// True when reading the item's bytes or listing it would fetch it from a remote store first (a cloud
    /// placeholder such as a OneDrive online-only file, or an offline file).
    /// </summary>
    public static bool IsOnlineOnly(FileAttributes attributes) =>
        attributes != (FileAttributes)(-1)
        && (attributes & (FileAttributes.Offline | RecallOnOpen | RecallOnDataAccess)) != 0;

    /// <summary>Returns true when <paramref name="path"/> matches a sensitive credential or private key pattern.</summary>
    public static bool IsSensitivePath(string? path)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            return false;
        }
        var name = Path.GetFileName(path.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar));
        if (string.IsNullOrEmpty(name))
        {
            return false;
        }
        foreach (var safe in _safeEnvSuffixes)
        {
            if (name.EndsWith(safe, StringComparison.OrdinalIgnoreCase))
            {
                return false;
            }
        }
        if (_sensitiveFileNames.Contains(name))
        {
            return true;
        }
        if (name.StartsWith(".env.", StringComparison.OrdinalIgnoreCase))
        {
            return true;
        }
        var ext = Path.GetExtension(name);
        return !string.IsNullOrEmpty(ext) && _sensitiveExtensions.Contains(ext);
    }

    /// <summary>Classifies a path into its preview mode before reading file content.</summary>
    public static FilePeekKind ClassifyPath(string? path, bool isDirectory)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            return FilePeekKind.Error;
        }
        if (isDirectory)
        {
            return FilePeekKind.Folder;
        }
        if (IsSensitivePath(path))
        {
            return FilePeekKind.SensitiveRedacted;
        }
        var name = Path.GetFileName(path);
        foreach (var safe in _safeEnvSuffixes)
        {
            if (name.EndsWith(safe, StringComparison.OrdinalIgnoreCase))
            {
                return FilePeekKind.TextCode;
            }
        }
        var ext = Path.GetExtension(name);
        if (_imageExtensions.Contains(ext))
        {
            return FilePeekKind.Image;
        }
        if (_textExtensions.Contains(ext))
        {
            return FilePeekKind.TextCode;
        }
        if (string.Equals(ext, ".pdf", StringComparison.OrdinalIgnoreCase))
        {
            return FilePeekKind.Pdf;
        }
        if (string.Equals(ext, ".zip", StringComparison.OrdinalIgnoreCase))
        {
            return FilePeekKind.Archive;
        }
        return FilePeekKind.BinaryInfo;
    }

    /// <summary>Performs a bounded, read-only inspection of <paramref name="rawPath"/> without throwing on IO errors.</summary>
    public static FilePeekSnapshot Inspect(string? rawPath)
    {
        var normalized = FileShelfModel.NormalizePath(rawPath);
        if (normalized is null)
        {
            return MakeError(rawPath ?? string.Empty, "Invalid file path.");
        }

        var name = Path.GetFileName(normalized);
        if (string.IsNullOrEmpty(name))
        {
            name = normalized;
        }
        var ext = Path.GetExtension(name);

        if (Directory.Exists(normalized))
        {
            return InspectFolder(normalized, name);
        }
        if (!File.Exists(normalized))
        {
            return MakeError(normalized, "File does not exist on disk.");
        }

        FileInfo info;
        ulong byteSize;
        DateTimeOffset? modifiedUtc;
        bool isReadOnly;
        FileAttributes attributes;
        try
        {
            info = new FileInfo(normalized);
            byteSize = info.Length > 0 ? (ulong)info.Length : 0UL;
            modifiedUtc = info.LastWriteTimeUtc;
            isReadOnly = info.IsReadOnly;
            attributes = info.Attributes;
        }
        catch (Exception)
        {
            return MakeError(normalized, "Could not read file metadata.");
        }

        var formattedSize = FileShelfModel.FormatBytes(byteSize);
        var kind = ClassifyPath(normalized, isDirectory: false);

        if (kind == FilePeekKind.SensitiveRedacted)
        {
            return new FilePeekSnapshot(
                Kind: FilePeekKind.SensitiveRedacted,
                FullPath: normalized,
                FileName: name,
                Extension: ext,
                ByteSize: byteSize,
                FormattedSize: formattedSize,
                ModifiedUtc: modifiedUtc,
                IsReadOnly: isReadOnly,
                TextContent: string.Empty,
                LineCount: 0,
                WordCount: 0,
                Truncated: false,
                FolderChildCount: 0,
                FolderCountTruncated: false,
                FolderEntries: Array.Empty<string>(),
                SummaryBadge: $"{formattedSize} \u00B7 Protected",
                NoticeMessage: "Content hidden to protect sensitive credentials or keys.");
        }

        if (IsOnlineOnly(attributes))
        {
            var label = string.IsNullOrEmpty(ext) ? "File" : ext.TrimStart('.').ToUpperInvariant();
            return MakeOnlineOnly(normalized, name, ext, byteSize, formattedSize, modifiedUtc, isReadOnly, $"{label} · {formattedSize} · Online");
        }

        if (kind == FilePeekKind.Image)
        {
            var extLabel = string.IsNullOrEmpty(ext) ? "Image" : ext.TrimStart('.').ToUpperInvariant();
            return new FilePeekSnapshot(
                Kind: FilePeekKind.Image,
                FullPath: normalized,
                FileName: name,
                Extension: ext,
                ByteSize: byteSize,
                FormattedSize: formattedSize,
                ModifiedUtc: modifiedUtc,
                IsReadOnly: isReadOnly,
                TextContent: string.Empty,
                LineCount: 0,
                WordCount: 0,
                Truncated: false,
                FolderChildCount: 0,
                FolderCountTruncated: false,
                FolderEntries: Array.Empty<string>(),
                SummaryBadge: $"{extLabel} \u00B7 {formattedSize}",
                NoticeMessage: string.Empty);
        }

        if (kind == FilePeekKind.TextCode)
        {
            var text = InspectTextFile(normalized, name, ext, byteSize, formattedSize, modifiedUtc, isReadOnly);
            return text.Kind == FilePeekKind.TextCode ? text with { Language = FilePeekLanguage.For(ext) } : text;
        }

        if (kind == FilePeekKind.Archive)
        {
            return FilePeekArchive.Inspect(normalized, name, ext, byteSize, formattedSize, modifiedUtc, isReadOnly);
        }

        if (kind == FilePeekKind.Pdf)
        {
            // Only metadata here: the app opens the document with the system PDF reader to count and draw pages.
            return new FilePeekSnapshot(
                Kind: FilePeekKind.Pdf,
                FullPath: normalized,
                FileName: name,
                Extension: ext,
                ByteSize: byteSize,
                FormattedSize: formattedSize,
                ModifiedUtc: modifiedUtc,
                IsReadOnly: isReadOnly,
                TextContent: string.Empty,
                LineCount: 0,
                WordCount: 0,
                Truncated: false,
                FolderChildCount: 0,
                FolderCountTruncated: false,
                FolderEntries: Array.Empty<string>(),
                SummaryBadge: $"PDF \u00B7 {formattedSize}",
                NoticeMessage: string.Empty);
        }

        var binLabel = string.IsNullOrEmpty(ext) ? "Binary" : ext.TrimStart('.').ToUpperInvariant();
        return new FilePeekSnapshot(
            Kind: FilePeekKind.BinaryInfo,
            FullPath: normalized,
            FileName: name,
            Extension: ext,
            ByteSize: byteSize,
            FormattedSize: formattedSize,
            ModifiedUtc: modifiedUtc,
            IsReadOnly: isReadOnly,
            TextContent: string.Empty,
            LineCount: 0,
            WordCount: 0,
            Truncated: false,
            FolderChildCount: 0,
            FolderCountTruncated: false,
            FolderEntries: Array.Empty<string>(),
            SummaryBadge: $"{binLabel} \u00B7 {formattedSize}",
            NoticeMessage: "Binary file preview shows metadata only.");
    }

    /// <summary>
    /// Physical pixel width to decode a preview image at: the window's client width, so a huge photo is never
    /// decoded at full size, or the default panel width at <paramref name="scale"/> before the window has one.
    /// </summary>
    public static int ImageDecodeWidth(int clientWidth, double? scale)
    {
        if (clientWidth > 0)
        {
            return clientWidth;
        }
        var s = scale is { } given && double.IsFinite(given) && given > 0 ? given : 1.0;
        return (int)Math.Round(FilePeekMetrics.PanelWidth * s);
    }

    /// <summary>The name shown while a peek is still being inspected; reads nothing from disk.</summary>
    public static string PendingName(string? rawPath)
    {
        var trimmed = rawPath?.Trim().TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        if (string.IsNullOrEmpty(trimmed))
        {
            return "File Peek";
        }
        var name = Path.GetFileName(trimmed);
        return string.IsNullOrEmpty(name) ? trimmed : name;
    }

    /// <summary>Computes a centered preview window rectangle inside <paramref name="workArea"/>.</summary>
    public static FilePeekBounds CenteredBounds(FilePeekBounds workArea, double scale = 1.0)
    {
        var s = double.IsFinite(scale) && scale > 0 ? scale : 1.0;
        var margin = FilePeekMetrics.ScreenMargin * s;
        var width = Math.Min(
            FilePeekMetrics.PanelWidth * s,
            Math.Max(workArea.Width - margin, FilePeekMetrics.MinPanelWidth * s));
        var height = Math.Min(
            FilePeekMetrics.PanelHeight * s,
            Math.Max(workArea.Height - margin, FilePeekMetrics.MinPanelHeight * s));
        var x = Math.Max(workArea.X, workArea.X + ((workArea.Width - width) / 2.0));
        var y = Math.Max(workArea.Y, workArea.Y + ((workArea.Height - height) / 2.0));
        return new FilePeekBounds(
            (int)Math.Round(x),
            (int)Math.Round(y),
            (int)Math.Round(width),
            (int)Math.Round(height));
    }

    private static FilePeekSnapshot InspectFolder(string normalized, string name)
    {
        DateTimeOffset? modifiedUtc = null;
        try
        {
            modifiedUtc = new DirectoryInfo(normalized).LastWriteTimeUtc;
        }
        catch (Exception)
        {
            // Continue with entry scan if directory timestamp cannot be read.
        }

        var count = 0;
        var truncated = false;
        var preview = new List<string>(FilePeekMetrics.MaxFolderPreviewEntries);
        try
        {
            foreach (var entry in Directory.EnumerateFileSystemEntries(normalized))
            {
                if (count >= FilePeekMetrics.MaxFolderScanEntries)
                {
                    truncated = true;
                    break;
                }
                count++;
                if (preview.Count < FilePeekMetrics.MaxFolderPreviewEntries)
                {
                    var childName = Path.GetFileName(entry);
                    if (!string.IsNullOrEmpty(childName))
                    {
                        preview.Add(Directory.Exists(entry) ? $"{childName}/" : childName);
                    }
                }
            }
        }
        catch (Exception)
        {
            return MakeError(normalized, "Could not list folder contents.");
        }

        var countLabel = truncated
            ? $"{FilePeekMetrics.MaxFolderScanEntries.ToString(CultureInfo.InvariantCulture)}+ items"
            : count == 1
                ? "1 item"
                : $"{count.ToString(CultureInfo.InvariantCulture)} items";
        return new FilePeekSnapshot(
            Kind: FilePeekKind.Folder,
            FullPath: normalized,
            FileName: name,
            Extension: string.Empty,
            ByteSize: 0UL,
            FormattedSize: "Folder",
            ModifiedUtc: modifiedUtc,
            IsReadOnly: false,
            TextContent: string.Empty,
            LineCount: 0,
            WordCount: 0,
            Truncated: truncated,
            FolderChildCount: count,
            FolderCountTruncated: truncated,
            FolderEntries: preview.ToArray(),
            SummaryBadge: $"Folder \u00B7 {countLabel}",
            NoticeMessage: count == 0 ? "Folder is empty." : string.Empty);
    }

    private static FilePeekSnapshot InspectTextFile(
        string normalized,
        string name,
        string ext,
        ulong byteSize,
        string formattedSize,
        DateTimeOffset? modifiedUtc,
        bool isReadOnly)
    {
        byte[] buffer;
        int read;
        bool truncatedByBytes;
        try
        {
            using var stream = new FileStream(normalized, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            buffer = new byte[FilePeekMetrics.MaxTextBytes + 1];
            var total = 0;
            while (total < buffer.Length)
            {
                var n = stream.Read(buffer, total, buffer.Length - total);
                if (n <= 0)
                {
                    break;
                }
                total += n;
            }
            truncatedByBytes = total > FilePeekMetrics.MaxTextBytes;
            read = truncatedByBytes ? FilePeekMetrics.MaxTextBytes : total;
        }
        catch (Exception)
        {
            return MakeError(normalized, "Could not open file for reading.");
        }

        for (var i = 0; i < read; i++)
        {
            if (buffer[i] == 0)
            {
                return new FilePeekSnapshot(
                    Kind: FilePeekKind.BinaryInfo,
                    FullPath: normalized,
                    FileName: name,
                    Extension: ext,
                    ByteSize: byteSize,
                    FormattedSize: formattedSize,
                    ModifiedUtc: modifiedUtc,
                    IsReadOnly: isReadOnly,
                    TextContent: string.Empty,
                    LineCount: 0,
                    WordCount: 0,
                    Truncated: false,
                    FolderChildCount: 0,
                    FolderCountTruncated: false,
                    FolderEntries: Array.Empty<string>(),
                    SummaryBadge: $"Binary \u00B7 {formattedSize}",
                    NoticeMessage: "Binary content detected; showing file metadata.");
            }
        }

        var decoded = Encoding.UTF8.GetString(buffer, 0, read);
        var normalizedNewlines = decoded.Replace("\r\n", "\n", StringComparison.Ordinal).Replace('\r', '\n');
        var rawLines = normalizedNewlines.Length == 0 ? Array.Empty<string>() : normalizedNewlines.Split('\n');
        var truncatedByLines = rawLines.Length > FilePeekMetrics.MaxTextLines;
        var keptLines = truncatedByLines ? rawLines[..FilePeekMetrics.MaxTextLines] : rawLines;
        var text = string.Join("\n", keptLines);
        var wordCount = CountWords(text);
        var truncated = truncatedByBytes || truncatedByLines;
        var badge = truncated
            ? $"{keptLines.Length.ToString(CultureInfo.InvariantCulture)}+ lines \u00B7 {formattedSize} \u00B7 Truncated"
            : $"{keptLines.Length.ToString(CultureInfo.InvariantCulture)} lines \u00B7 {formattedSize}";

        return new FilePeekSnapshot(
            Kind: FilePeekKind.TextCode,
            FullPath: normalized,
            FileName: name,
            Extension: ext,
            ByteSize: byteSize,
            FormattedSize: formattedSize,
            ModifiedUtc: modifiedUtc,
            IsReadOnly: isReadOnly,
            TextContent: text,
            LineCount: keptLines.Length,
            WordCount: wordCount,
            Truncated: truncated,
            FolderChildCount: 0,
            FolderCountTruncated: false,
            FolderEntries: Array.Empty<string>(),
            SummaryBadge: badge,
            NoticeMessage: truncated ? "Preview truncated to stay fast and bounded." : string.Empty);
    }

    private static int CountWords(string text)
    {
        var count = 0;
        var inWord = false;
        foreach (var ch in text)
        {
            if (char.IsWhiteSpace(ch))
            {
                inWord = false;
            }
            else if (!inWord)
            {
                inWord = true;
                count++;
            }
        }
        return count;
    }

    private static FilePeekSnapshot MakeOnlineOnly(
        string normalized,
        string name,
        string ext,
        ulong byteSize,
        string formattedSize,
        DateTimeOffset? modifiedUtc,
        bool isReadOnly,
        string badge) =>
        new(
            Kind: FilePeekKind.OnlineOnly,
            FullPath: normalized,
            FileName: name,
            Extension: ext,
            ByteSize: byteSize,
            FormattedSize: formattedSize,
            ModifiedUtc: modifiedUtc,
            IsReadOnly: isReadOnly,
            TextContent: string.Empty,
            LineCount: 0,
            WordCount: 0,
            Truncated: false,
            FolderChildCount: 0,
            FolderCountTruncated: false,
            FolderEntries: Array.Empty<string>(),
            SummaryBadge: badge,
            NoticeMessage: OnlineOnlyNotice);

    private static FilePeekSnapshot MakeError(string path, string message) =>
        new(
            Kind: FilePeekKind.Error,
            FullPath: path,
            FileName: Path.GetFileName(path) is { Length: > 0 } n ? n : "File Peek",
            Extension: string.Empty,
            ByteSize: 0UL,
            FormattedSize: "0 B",
            ModifiedUtc: null,
            IsReadOnly: false,
            TextContent: string.Empty,
            LineCount: 0,
            WordCount: 0,
            Truncated: false,
            FolderChildCount: 0,
            FolderCountTruncated: false,
            FolderEntries: Array.Empty<string>(),
            SummaryBadge: "Unavailable",
            NoticeMessage: message);
}
