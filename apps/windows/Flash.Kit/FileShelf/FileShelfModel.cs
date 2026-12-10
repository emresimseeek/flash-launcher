using System.Globalization;
using Flash.Core;
using Flash.Kit.Actions;

namespace Flash.Kit.FileShelf;

/// <summary>Shared layout bounds and capacity constants for the floating File Shelf.</summary>
public static class FileShelfMetrics
{
    /// <summary>Maximum number of files held on the shelf at once.</summary>
    public const int MaxCount = 64;

    /// <summary>Default floating window width in effective pixels.</summary>
    public const double PanelWidth = 340.0;

    /// <summary>Default floating window height in effective pixels.</summary>
    public const double PanelHeight = 400.0;

    /// <summary>Minimum floating window width in effective pixels.</summary>
    public const double MinPanelWidth = 260.0;

    /// <summary>Minimum floating window height in effective pixels.</summary>
    public const double MinPanelHeight = 220.0;

    /// <summary>Margin kept inside the monitor work area when placing the shelf.</summary>
    public const double ScreenMargin = 24.0;

    /// <summary>Byte-size unit divisor (1024).</summary>
    public const double ByteUnit = 1024.0;

    /// <summary>Threshold for kilobyte formatting.</summary>
    public const ulong KiloLimit = 1024UL;

    /// <summary>Threshold for megabyte formatting.</summary>
    public const ulong MegaLimit = 1_048_576UL;

    /// <summary>Threshold for gigabyte formatting.</summary>
    public const ulong GigaLimit = 1_073_741_824UL;
}

/// <summary>Shared identity for the Windows-side "Add to File Shelf" row action.</summary>
public static class FileShelfAction
{
    /// <summary>Display title in the actions panel.</summary>
    public const string Title = "Add to File Shelf";

    /// <summary>Internal marker on <see cref="RowAction.Icon"/> so interception never collides with core entries.</summary>
    private const string SentinelIcon = "flash.file_shelf";

    /// <summary>Creates the synthetic actions-panel entry for staging an eligible file row.</summary>
    public static RowAction CreateRowAction() =>
        new(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: new Shortcut('B', Primary: true, Shift: false, Alt: true),
            Title: Title,
            Footer: Title,
            NamesFrontApp: false,
            Icon: SentinelIcon);

    /// <summary>Returns true when <paramref name="action"/> is the synthetic Add to File Shelf entry.</summary>
    public static bool IsMatch(RowAction action) =>
        action.Icon == SentinelIcon && action.Title == Title;

    /// <summary>Returns true when <paramref name="scope"/> is a file-oriented launcher scope.</summary>
    public static bool IsFileScope(SearchScope scope) =>
        scope is SearchScope.Files
            or SearchScope.FileSelection
            or SearchScope.FileBuffer
            or SearchScope.FolderBrowse
            or SearchScope.Downloads
            or SearchScope.RecentFiles
            or SearchScope.LargeFiles
            or SearchScope.Screenshots;

    /// <summary>Returns true when a launcher row represents a filesystem path that can be staged on the shelf.</summary>
    public static bool IsEligibleFileRow(ushort kind, SearchScope scope, string iconKey)
    {
        if (string.IsNullOrWhiteSpace(iconKey) || !Path.IsPathRooted(iconKey))
        {
            return false;
        }

        return kind is RecordKinds.File or RecordKinds.Folder or RecordKinds.Screenshot
            || IsFileScope(scope);
    }
}

/// <summary>Filesystem metadata probe result for a candidate shelf path.</summary>
public readonly record struct FileShelfProbeResult(bool Exists, ulong ByteSize, bool IsDirectory);

/// <summary>Integer rectangle in effective pixels used for headless shelf placement tests.</summary>
public readonly record struct FileShelfBounds(int X, int Y, int Width, int Height);

/// <summary>One file or folder currently staged on the floating File Shelf.</summary>
public sealed record FileShelfItem(
    Guid Id,
    string NormalizedPath,
    string DisplayName,
    ulong ByteSize,
    bool IsDirectory)
{
    /// <summary>Human-readable size label (<c>"Folder"</c> for directories).</summary>
    public string FormattedSize => IsDirectory ? "Folder" : FileShelfModel.FormatBytes(ByteSize);
}

/// <summary>Outcome counts from adding one or more paths to <see cref="FileShelfModel"/>.</summary>
public readonly record struct FileShelfAddResult(
    int AddedCount,
    int DuplicateCount,
    int DroppedByCapCount,
    int MissingCount);

/// <summary>Pure, ordered state store for the floating File Shelf with Windows case-insensitive dedup and a 64-item cap.</summary>
public sealed class FileShelfModel
{
    private readonly List<FileShelfItem> _items = [];

    /// <summary>Creates a store with the specified cap (defaults to <see cref="FileShelfMetrics.MaxCount"/>).</summary>
    public FileShelfModel(int maxCount = FileShelfMetrics.MaxCount)
    {
        MaxCount = maxCount > 0 ? maxCount : FileShelfMetrics.MaxCount;
    }

    /// <summary>Maximum number of items permitted on the shelf.</summary>
    public int MaxCount { get; }

    /// <summary>Staged items in insertion order.</summary>
    public IReadOnlyList<FileShelfItem> Items => _items;

    /// <summary>Current count of staged items.</summary>
    public int Count => _items.Count;

    /// <summary>True when the shelf holds no items.</summary>
    public bool IsEmpty => _items.Count == 0;

    /// <summary>Total byte size across all staged non-directory files.</summary>
    public ulong TotalBytes
    {
        get
        {
            ulong sum = 0;
            foreach (var item in _items)
            {
                if (!item.IsDirectory)
                {
                    unchecked
                    {
                        sum += item.ByteSize;
                    }
                }
            }
            return sum;
        }
    }

    /// <summary>Compact header summary showing item count and total byte size.</summary>
    public string FormatSummary()
    {
        if (_items.Count == 0)
        {
            return "Empty";
        }
        var noun = _items.Count == 1 ? "item" : "items";
        var bytes = TotalBytes;
        return bytes == 0
            ? $"{_items.Count} {noun}"
            : $"{_items.Count} {noun} \u00B7 {FormatBytes(bytes)}";
    }

    /// <summary>Normalizes a raw filesystem path and strips redundant trailing separators.</summary>
    public static string? NormalizePath(string? rawPath)
    {
        if (string.IsNullOrWhiteSpace(rawPath))
        {
            return null;
        }

        var trimmed = rawPath.Trim();
        if (trimmed.Length >= 2 && trimmed[0] == '"' && trimmed[^1] == '"')
        {
            trimmed = trimmed[1..^1].Trim();
        }
        if (string.IsNullOrWhiteSpace(trimmed))
        {
            return null;
        }

        string full;
        try
        {
            full = Path.GetFullPath(trimmed);
        }
        catch (Exception)
        {
            return null;
        }

        var root = Path.GetPathRoot(full);
        if (!string.IsNullOrEmpty(root) && !string.Equals(full, root, StringComparison.OrdinalIgnoreCase))
        {
            full = full.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        }
        return full;
    }

    /// <summary>Adds candidate paths with normalization, case-insensitive deduplication, existence check, and cap enforcement.</summary>
    public FileShelfAddResult Add(IEnumerable<string> rawPaths, Func<string, FileShelfProbeResult>? probe = null)
    {
        ArgumentNullException.ThrowIfNull(rawPaths);
        var resolver = probe ?? DefaultFileProbe;
        var existing = new HashSet<string>(_items.Select(i => i.NormalizedPath), StringComparer.OrdinalIgnoreCase);

        var added = 0;
        var duplicates = 0;
        var droppedByCap = 0;
        var missing = 0;

        foreach (var raw in rawPaths)
        {
            var normalized = NormalizePath(raw);
            if (normalized is null)
            {
                missing++;
                continue;
            }
            if (existing.Contains(normalized))
            {
                duplicates++;
                continue;
            }
            var info = resolver(normalized);
            if (!info.Exists)
            {
                missing++;
                continue;
            }
            if (_items.Count >= MaxCount)
            {
                droppedByCap++;
                continue;
            }

            var display = Path.GetFileName(normalized);
            if (string.IsNullOrEmpty(display))
            {
                display = normalized;
            }

            _items.Add(new FileShelfItem(
                Guid.NewGuid(),
                normalized,
                display,
                info.IsDirectory ? 0UL : info.ByteSize,
                info.IsDirectory));
            existing.Add(normalized);
            added++;
        }

        return new FileShelfAddResult(added, duplicates, droppedByCap, missing);
    }

    /// <summary>Removes one staged item by identifier; returns true if found.</summary>
    public bool Remove(Guid id)
    {
        var idx = _items.FindIndex(i => i.Id == id);
        if (idx < 0)
        {
            return false;
        }
        _items.RemoveAt(idx);
        return true;
    }

    /// <summary>Removes one staged item at <paramref name="index"/> when valid.</summary>
    public bool RemoveAt(int index)
    {
        if (index < 0 || index >= _items.Count)
        {
            return false;
        }
        _items.RemoveAt(index);
        return true;
    }

    /// <summary>Removes all valid indices in descending order and returns how many were removed.</summary>
    public int RemoveIndices(IEnumerable<int> indices)
    {
        ArgumentNullException.ThrowIfNull(indices);
        var sorted = new SortedSet<int>(indices);
        var removed = 0;
        foreach (var index in sorted.Reverse())
        {
            if (index >= 0 && index < _items.Count)
            {
                _items.RemoveAt(index);
                removed++;
            }
        }
        return removed;
    }

    /// <summary>Clears all staged items and returns how many were removed.</summary>
    public int Clear()
    {
        var count = _items.Count;
        _items.Clear();
        return count;
    }

    /// <summary>Drops staged entries whose underlying files no longer exist on disk; returns how many were pruned.</summary>
    public int PruneMissing(Func<string, bool>? exists = null)
    {
        var checker = exists ?? DefaultExists;
        return _items.RemoveAll(item => !checker(item.NormalizedPath));
    }

    /// <summary>Returns paths for <paramref name="indices"/>, or all staged paths when <paramref name="indices"/> is null or empty.</summary>
    public string[] PathsFor(IReadOnlyCollection<int>? indices = null)
    {
        if (indices is { Count: > 0 })
        {
            var picked = new List<string>(indices.Count);
            foreach (var idx in indices.OrderBy(i => i))
            {
                if (idx >= 0 && idx < _items.Count)
                {
                    picked.Add(_items[idx].NormalizedPath);
                }
            }
            if (picked.Count > 0)
            {
                return picked.ToArray();
            }
        }

        var all = new string[_items.Count];
        for (var i = 0; i < _items.Count; i++)
        {
            all[i] = _items[i].NormalizedPath;
        }
        return all;
    }

    /// <summary>Returns newline-joined paths for <paramref name="indices"/> (or all items when none are selected).</summary>
    public string JoinedPaths(IReadOnlyCollection<int>? indices = null) =>
        string.Join("\n", PathsFor(indices));

    /// <summary>Computes a right-edge resting frame inside <paramref name="workArea"/>.</summary>
    public static FileShelfBounds InitialBounds(FileShelfBounds workArea, double scale = 1.0)
    {
        var s = double.IsFinite(scale) && scale > 0 ? scale : 1.0;
        var margin = FileShelfMetrics.ScreenMargin * s;
        var width = Math.Min(
            FileShelfMetrics.PanelWidth * s,
            Math.Max(workArea.Width - margin, FileShelfMetrics.MinPanelWidth * s));
        var height = Math.Min(
            FileShelfMetrics.PanelHeight * s,
            Math.Max(workArea.Height - margin, FileShelfMetrics.MinPanelHeight * s));
        var x = Math.Max(workArea.X, workArea.X + workArea.Width - width - margin);
        var y = Math.Max(workArea.Y, workArea.Y + ((workArea.Height - height) / 2.0));
        return new FileShelfBounds(
            (int)Math.Round(x),
            (int)Math.Round(y),
            (int)Math.Round(width),
            (int)Math.Round(height));
    }

    /// <summary>Formats a byte count into <c>B</c>, <c>KB</c>, <c>MB</c>, or <c>GB</c>.</summary>
    public static string FormatBytes(ulong bytes)
    {
        if (bytes < FileShelfMetrics.KiloLimit)
        {
            return $"{bytes.ToString(CultureInfo.InvariantCulture)} B";
        }
        if (bytes < FileShelfMetrics.MegaLimit)
        {
            var value = bytes / FileShelfMetrics.ByteUnit;
            return $"{value.ToString("0.0", CultureInfo.InvariantCulture)} KB";
        }
        if (bytes < FileShelfMetrics.GigaLimit)
        {
            var value = bytes / (FileShelfMetrics.ByteUnit * FileShelfMetrics.ByteUnit);
            return $"{value.ToString("0.0", CultureInfo.InvariantCulture)} MB";
        }
        var gb = bytes / (FileShelfMetrics.ByteUnit * FileShelfMetrics.ByteUnit * FileShelfMetrics.ByteUnit);
        return $"{gb.ToString("0.0", CultureInfo.InvariantCulture)} GB";
    }

    /// <summary>Default filesystem existence and size probe.</summary>
    public static FileShelfProbeResult DefaultFileProbe(string path)
    {
        if (Directory.Exists(path))
        {
            return new FileShelfProbeResult(Exists: true, ByteSize: 0UL, IsDirectory: true);
        }
        if (!File.Exists(path))
        {
            return new FileShelfProbeResult(Exists: false, ByteSize: 0UL, IsDirectory: false);
        }
        try
        {
            var len = new FileInfo(path).Length;
            return new FileShelfProbeResult(Exists: true, ByteSize: len > 0 ? (ulong)len : 0UL, IsDirectory: false);
        }
        catch (Exception)
        {
            return new FileShelfProbeResult(Exists: true, ByteSize: 0UL, IsDirectory: false);
        }
    }

    private static bool DefaultExists(string path) => File.Exists(path) || Directory.Exists(path);
}
