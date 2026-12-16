using System.Globalization;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.FilePeek;

namespace Flash.Kit.Files;

/// <summary>What the File Search split-pane inspector draws in its preview card.</summary>
public enum FilePreviewKind
{
    /// <summary>Nothing selected.</summary>
    Empty,

    /// <summary>Bounded UTF-8 text, code, or markdown snippet.</summary>
    Text,

    /// <summary>Bounded raster image thumbnail.</summary>
    Image,

    /// <summary>Folder child listing.</summary>
    FolderList,

    /// <summary>Large file icon and calm metadata notice (binary, PDF, protected, online-only, or error).</summary>
    Notice,
}

/// <summary>Immutable view model for the File Search split-pane preview and metadata inspector.</summary>
public sealed record FilePreviewData(
    FilePreviewKind Kind,
    string Title,
    string KindLabel,
    string PreviewText,
    bool IsMonospace,
    string? ImagePath,
    string FullPath,
    bool IsFolder,
    IReadOnlyList<(string Key, string Value)> Metadata)
{
    /// <summary>Empty state when no file row is selected.</summary>
    public static FilePreviewData Empty { get; } = new(
        FilePreviewKind.Empty, "", "", "", false, null, "", false, []);
}

/// <summary>
/// Pure formatter for the File Search right-hand split inspector: caps text snippets to a fast, scannable
/// window, formats kind/size/modified/location metadata with home-folder abbreviation, and never leaks paths
/// to logs.
/// </summary>
public static class FilePreviewFormatter
{
    /// <summary>Header shown above the metadata table.</summary>
    public const string MetadataHeader = "METADATA";

    /// <summary>Maximum lines shown inside the inline split-pane text preview.</summary>
    public const int MaxPreviewLines = 24;

    /// <summary>Maximum characters shown inside the inline split-pane text preview.</summary>
    public const int MaxPreviewChars = 2_048;

    /// <summary>Maximum direct folder entries shown inside the split-pane folder preview.</summary>
    public const int MaxFolderEntries = 16;

    /// <summary>Whether <paramref name="scope"/> shows the File Search split-pane preview inspector.</summary>
    public static bool IsFileInspectorScope(SearchScope scope) => scope is
        SearchScope.Files
        or SearchScope.Downloads
        or SearchScope.RecentFiles
        or SearchScope.FolderBrowse
        or SearchScope.LargeFiles;

    /// <summary>Immediate zero-disk-IO placeholder shown while the background file inspection runs.</summary>
    public static FilePreviewData Placeholder(string title, string fullPath, bool isFolder, string? userHome = null)
    {
        var name = !string.IsNullOrWhiteSpace(title) ? title : Path.GetFileName(fullPath);
        var ext = isFolder ? "" : Path.GetExtension(fullPath);
        var kindLabel = KindLabelFor(ext, isFolder ? FilePeekKind.Folder : FilePeekKind.BinaryInfo);
        var location = FormatLocation(fullPath, userHome);
        var rows = new List<(string Key, string Value)> { ("Kind", kindLabel) };
        if (location.Length > 0)
        {
            rows.Add(("Location", location));
        }
        return new FilePreviewData(
            FilePreviewKind.Notice,
            name,
            kindLabel,
            "Loading preview\u2026",
            false,
            null,
            fullPath,
            isFolder,
            rows);
    }

    /// <summary>Builds the split-pane preview and metadata rows from an inspected <see cref="FilePeekSnapshot"/>.</summary>
    public static FilePreviewData From(FilePeekSnapshot snapshot, string? userHome = null, DateTimeOffset? now = null)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        var isFolder = snapshot.Kind == FilePeekKind.Folder;
        var kindLabel = KindLabelFor(snapshot.Extension, snapshot.Kind);
        var location = FormatLocation(snapshot.FullPath, userHome);
        var modified = FormatModified(snapshot.ModifiedUtc, now ?? DateTimeOffset.Now);
        var size = isFolder
            ? FormatFolderCount(snapshot.FolderChildCount, snapshot.FolderCountTruncated)
            : snapshot.FormattedSize;

        var rows = new List<(string Key, string Value)>(4);
        if (kindLabel.Length > 0)
        {
            rows.Add(("Kind", kindLabel));
        }
        if (!string.IsNullOrWhiteSpace(size))
        {
            rows.Add(("Size", size));
        }
        if (modified.Length > 0)
        {
            rows.Add(("Modified", modified));
        }
        if (location.Length > 0)
        {
            rows.Add(("Location", location));
        }

        switch (snapshot.Kind)
        {
            case FilePeekKind.Image:
                return new FilePreviewData(
                    FilePreviewKind.Image,
                    snapshot.FileName,
                    kindLabel,
                    "",
                    false,
                    snapshot.FullPath,
                    snapshot.FullPath,
                    false,
                    rows);

            case FilePeekKind.TextCode:
                var snippet = BoundText(snapshot.TextContent, snapshot.Truncated);
                return new FilePreviewData(
                    snippet.Length > 0 ? FilePreviewKind.Text : FilePreviewKind.Notice,
                    snapshot.FileName,
                    kindLabel,
                    snippet.Length > 0 ? snippet : "Empty file.",
                    true,
                    null,
                    snapshot.FullPath,
                    false,
                    rows);

            case FilePeekKind.Folder:
                if (snapshot.FolderEntries.Count == 0)
                {
                    return new FilePreviewData(
                        FilePreviewKind.Notice,
                        snapshot.FileName,
                        kindLabel,
                        "Folder is empty.",
                        false,
                        null,
                        snapshot.FullPath,
                        true,
                        rows);
                }
                var entries = snapshot.FolderEntries.Take(MaxFolderEntries).ToList();
                var listText = string.Join("\n", entries);
                if (snapshot.FolderChildCount > entries.Count)
                {
                    var remaining = snapshot.FolderChildCount - entries.Count;
                    var suffix = snapshot.FolderCountTruncated ? "+" : "";
                    listText += $"\n\u2026 and {remaining.ToString(CultureInfo.InvariantCulture)}{suffix} more";
                }
                return new FilePreviewData(
                    FilePreviewKind.FolderList,
                    snapshot.FileName,
                    kindLabel,
                    listText,
                    true,
                    null,
                    snapshot.FullPath,
                    true,
                    rows);

            case FilePeekKind.Archive when snapshot.ArchiveEntries is { Count: > 0 } archiveEntries:
                var archiveLines = archiveEntries.Take(MaxFolderEntries).Select(e => e.Name).ToList();
                var archiveText = string.Join("\n", archiveLines);
                if (archiveEntries.Count > archiveLines.Count)
                {
                    archiveText += $"\n\u2026 and {(archiveEntries.Count - archiveLines.Count).ToString(CultureInfo.InvariantCulture)} more";
                }
                return new FilePreviewData(
                    FilePreviewKind.Text,
                    snapshot.FileName,
                    kindLabel,
                    archiveText,
                    true,
                    null,
                    snapshot.FullPath,
                    false,
                    rows);

            default:
                var notice = snapshot.NoticeMessage.Length > 0
                    ? snapshot.NoticeMessage
                    : snapshot.SummaryBadge;
                return new FilePreviewData(
                    FilePreviewKind.Notice,
                    snapshot.FileName,
                    kindLabel,
                    notice,
                    false,
                    null,
                    snapshot.FullPath,
                    isFolder,
                    rows);
        }
    }

    /// <summary>Abbreviates the parent folder of <paramref name="fullPath"/> using <c>~</c> for <paramref name="userHome"/>.</summary>
    public static string FormatLocation(string fullPath, string? userHome)
    {
        if (string.IsNullOrWhiteSpace(fullPath))
        {
            return "";
        }
        var trimmed = fullPath.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        var dir = Path.GetDirectoryName(trimmed);
        if (string.IsNullOrEmpty(dir))
        {
            return "";
        }
        if (!string.IsNullOrEmpty(userHome))
        {
            var home = userHome.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
            if (dir.Equals(home, StringComparison.OrdinalIgnoreCase))
            {
                return "~";
            }
            if (dir.StartsWith(home + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase))
            {
                return "~" + dir[home.Length..];
            }
        }
        return dir;
    }

    /// <summary>Formats a UTC modification timestamp into a concise local date/time label.</summary>
    public static string FormatModified(DateTimeOffset? modifiedUtc, DateTimeOffset nowLocal)
    {
        if (modifiedUtc is not { } utc)
        {
            return "";
        }
        var local = utc.ToOffset(nowLocal.Offset);
        var dayDiff = (nowLocal.Date - local.Date).Days;
        return dayDiff switch
        {
            0 => $"Today, {local.ToString("HH:mm", CultureInfo.InvariantCulture)}",
            1 => $"Yesterday, {local.ToString("HH:mm", CultureInfo.InvariantCulture)}",
            _ => local.ToString("MMM d, yyyy", CultureInfo.InvariantCulture),
        };
    }

    /// <summary>Bounds <paramref name="text"/> to <see cref="MaxPreviewLines"/> lines and <see cref="MaxPreviewChars"/> characters.</summary>
    public static string BoundText(string text, bool alreadyTruncated = false)
    {
        if (string.IsNullOrEmpty(text))
        {
            return "";
        }
        var normalized = text.Replace("\r\n", "\n", StringComparison.Ordinal).Replace('\r', '\n');
        var lines = normalized.Split('\n');
        var cutByLines = lines.Length > MaxPreviewLines;
        var joined = cutByLines ? string.Join("\n", lines[..MaxPreviewLines]) : normalized;
        var cutByChars = joined.Length > MaxPreviewChars;
        if (cutByChars)
        {
            var cut = char.IsHighSurrogate(joined[MaxPreviewChars - 1]) ? MaxPreviewChars - 1 : MaxPreviewChars;
            joined = joined[..cut].TrimEnd();
        }
        return cutByLines || cutByChars || alreadyTruncated ? joined + "\n\u2026" : joined;
    }

    private static string FormatFolderCount(int count, bool truncated) =>
        truncated
            ? $"{count.ToString(CultureInfo.InvariantCulture)}+ items"
            : count == 1
                ? "1 item"
                : $"{count.ToString(CultureInfo.InvariantCulture)} items";

    private static string KindLabelFor(string extension, FilePeekKind kind)
    {
        if (kind == FilePeekKind.Folder)
        {
            return KindLabels.For(RecordKinds.Folder);
        }
        if (kind == FilePeekKind.SensitiveRedacted)
        {
            return "Protected File";
        }
        if (kind == FilePeekKind.OnlineOnly)
        {
            return "Online-Only File";
        }
        var ext = extension.Trim().ToLowerInvariant();
        return ext switch
        {
            ".md" or ".markdown" => "Markdown",
            ".txt" => "Plain Text",
            ".json" => "JSON",
            ".yaml" or ".yml" => "YAML",
            ".toml" => "TOML",
            ".xml" => "XML",
            ".xaml" => "XAML",
            ".html" or ".htm" => "HTML",
            ".css" => "CSS",
            ".rs" => "Rust Source",
            ".cs" => "C# Source",
            ".ts" or ".tsx" => "TypeScript",
            ".js" or ".jsx" => "JavaScript",
            ".py" => "Python Script",
            ".swift" => "Swift Source",
            ".ps1" => "PowerShell Script",
            ".sh" => "Shell Script",
            ".sql" => "SQL",
            ".csv" => "CSV",
            ".log" => "Log File",
            ".ini" or ".cfg" or ".conf" => "Configuration",
            ".pdf" => "PDF Document",
            ".zip" => "ZIP Archive",
            ".png" => "PNG Image",
            ".jpg" or ".jpeg" => "JPEG Image",
            ".webp" => "WebP Image",
            ".gif" => "GIF Image",
            ".bmp" => "Bitmap Image",
            ".ico" => "Icon",
            ".exe" => "Executable",
            ".lnk" => "Shortcut",
            ".docx" or ".doc" => "Word Document",
            ".xlsx" or ".xls" => "Spreadsheet",
            ".pptx" or ".ppt" => "Presentation",
            "" => kind == FilePeekKind.TextCode ? "Plain Text" : KindLabels.For(RecordKinds.File),
            _ => $"{ext.TrimStart('.').ToUpperInvariant()} File",
        };
    }
}
