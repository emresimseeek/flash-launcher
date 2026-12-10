using Flash.Kit.FileShelf;
using Flash.Kit.Support;

namespace Flash.Kit.PdfStudio;

/// <summary>A folder the recents scan walks, with the word the list shows for it.</summary>
/// <param name="Label">The folder's name in the list, such as <c>Downloads</c>.</param>
/// <param name="Path">The folder.</param>
public sealed record PdfScanRoot(string Label, string Path);

/// <summary>One recent PDF.</summary>
/// <param name="Path">The file.</param>
/// <param name="Name">The file name.</param>
/// <param name="FolderLabel">The scanned folder it was found under.</param>
/// <param name="ByteSize">Its size.</param>
/// <param name="Modified">When it was last written (UTC).</param>
public sealed record PdfRecentFile(string Path, string Name, string FolderLabel, ulong ByteSize, DateTime Modified)
{
    /// <summary>The second line of its row, such as <c>Downloads · 1.2 MB</c>.</summary>
    public string Detail => $"{FolderLabel} · {FileShelfModel.FormatBytes(ByteSize)}";
}

/// <summary>
/// The studio's recent PDFs: the newest files in the user's Desktop, Downloads and Documents and one level of
/// folders below each, as the Mac studio finds them. The walk is bounded so it stays quick on a full disk.
/// </summary>
public static class PdfRecents
{
    /// <summary>The most recents listed.</summary>
    public const int MaxCount = 18;

    /// <summary>How deep the walk goes: the root is level 1, its folders level 2.</summary>
    public const int ScanDepth = 2;

    /// <summary>The newest PDFs under <paramref name="roots"/>, newest first; folders it cannot read are skipped.</summary>
    public static IReadOnlyList<PdfRecentFile> Scan(IEnumerable<PdfScanRoot> roots)
    {
        ArgumentNullException.ThrowIfNull(roots);
        var found = new List<PdfRecentFile>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var root in roots)
        {
            Walk(new DirectoryInfo(root.Path), root.Label, 1, found, seen);
        }
        return [.. found.OrderByDescending(f => f.Modified).Take(MaxCount)];
    }

    /// <summary>The recents whose name or folder holds <paramref name="text"/>, ignoring case.</summary>
    public static IReadOnlyList<PdfRecentFile> Filter(IReadOnlyList<PdfRecentFile> recents, string text)
    {
        ArgumentNullException.ThrowIfNull(recents);
        var needle = (text ?? "").Trim();
        return needle.Length == 0
            ? recents
            : [.. recents.Where(r => r.Name.Contains(needle, StringComparison.OrdinalIgnoreCase)
                || r.FolderLabel.Contains(needle, StringComparison.OrdinalIgnoreCase))];
    }

    /// <summary>The largest file the recents preview reads; a larger one shows its name and size only.</summary>
    public const long PreviewMaxBytes = PdfStudioLimits.AttachBytes;

    // FILE_ATTRIBUTE_RECALL_ON_OPEN and FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, which FileAttributes does not name.
    private const FileAttributes RecallOnOpen = (FileAttributes)0x40000;
    private const FileAttributes RecallOnDataAccess = (FileAttributes)0x400000;

    /// <summary>
    /// Whether the preview may read a file: not a cloud placeholder, whose read would download it just because
    /// the selection passed over it, and not larger than <see cref="PreviewMaxBytes"/>.
    /// </summary>
    public static bool CanPreview(FileAttributes attributes, long byteSize) =>
        (attributes & (FileAttributes.Offline | RecallOnOpen | RecallOnDataAccess)) == 0
        && byteSize >= 0
        && byteSize <= PreviewMaxBytes;

    /// <summary>Whether <paramref name="path"/> names a PDF by its extension.</summary>
    public static bool IsPdf(string path) => string.Equals(Path.GetExtension(path), ".pdf", StringComparison.OrdinalIgnoreCase);

    private static void Walk(DirectoryInfo dir, string label, int depth, List<PdfRecentFile> found, HashSet<string> seen)
    {
        try
        {
            if (!dir.Exists)
            {
                return;
            }
            var entries = dir.EnumerateFileSystemInfos("*", new EnumerationOptions { AttributesToSkip = FileAttributes.Hidden | FileAttributes.System, IgnoreInaccessible = true });
            foreach (var entry in entries)
            {
                if (entry is DirectoryInfo sub)
                {
                    // A link to a folder elsewhere could lead the walk out of the user's folders, or round in a loop.
                    if (depth < ScanDepth && !sub.Attributes.HasFlag(FileAttributes.ReparsePoint))
                    {
                        Walk(sub, label, depth + 1, found, seen);
                    }
                    continue;
                }
                if (entry is FileInfo file && IsPdf(file.Name) && seen.Add(file.FullName))
                {
                    found.Add(new PdfRecentFile(file.FullName, file.Name, label, (ulong)Math.Max(file.Length, 0), file.LastWriteTimeUtc));
                }
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Security.SecurityException)
        {
            AppLog.Info($"pdf recents skipped a folder kind={e.GetType().Name}");
        }
    }
}

/// <summary>What dropped files do in the studio.</summary>
public enum PdfDropKind
{
    /// <summary>No PDF among them.</summary>
    None,
    /// <summary>One PDF: it opens.</summary>
    Open,
    /// <summary>Several PDFs: they merge into a new document.</summary>
    Merge,
}

/// <summary>The PDFs of a drop and what to do with them.</summary>
/// <param name="Kind">Open, merge or nothing.</param>
/// <param name="Paths">The PDFs in drop order, at most the merge form's limit.</param>
public sealed record PdfDropPlan(PdfDropKind Kind, IReadOnlyList<string> Paths)
{
    /// <summary>One PDF opens; several merge (the first ten, which is what the merge form takes).</summary>
    public static PdfDropPlan For(IEnumerable<string> paths)
    {
        var pdfs = (paths ?? []).Where(p => !string.IsNullOrEmpty(p) && PdfRecents.IsPdf(p)).Distinct(StringComparer.OrdinalIgnoreCase).Take(PdfStudioForms.MaxMergeFiles).ToList();
        return pdfs.Count switch
        {
            0 => new PdfDropPlan(PdfDropKind.None, []),
            1 => new PdfDropPlan(PdfDropKind.Open, pdfs),
            _ => new PdfDropPlan(PdfDropKind.Merge, pdfs),
        };
    }
}
