using System.Text.RegularExpressions;

namespace Flash.Kit.Clipboard;

/// <summary>The clipboard scope's words and the rules for its row icons.</summary>
public static partial class ClipboardScope
{
    /// <summary>The field's placeholder in the scope.</summary>
    public const string Placeholder = "Search clipboard history";

    /// <summary>The header above the rows.</summary>
    public const string Header = "Clipboard History";

    /// <summary>The line with no rows while the watcher is on.</summary>
    public const string EmptyLine = "No clipboard history yet";

    /// <summary>The most decoded thumbnails kept in memory.</summary>
    public const int ThumbnailLimit = 200;

    /// <summary>The state line for the Clipboard page and the scope; null while the watcher is on.</summary>
    public static string? OffLine(WatcherState state, int error) => state switch
    {
        WatcherState.On or WatcherState.NotStarted => null,
        WatcherState.Off => "Clipboard history is off for this run",
        WatcherState.NoAccess => "Clipboard history is off: Windows gives Flash no clipboard access here",
        _ => $"Clipboard history is off: Flash could not watch the clipboard (error {error})",
    };

    /// <summary>The page's state line.</summary>
    public static string StateLine(WatcherState state, int error) => OffLine(state, error) ?? "Clipboard history is on";

    /// <summary>Whether an icon key names a stored image: anything else, a parent step included, is
    /// ignored, so a key never points outside the data folder.</summary>
    public static bool IsThumbnailKey(string? key) => key is not null && ThumbnailPattern().IsMatch(key);

    /// <summary>For a source that is an exe name, the first catalog entry whose shortcut targets that
    /// exe, so the clip shows that app's icon; null for anything else.</summary>
    public static string? AppIdForExe(string key, IEnumerable<Flash.Kit.Apps.AppEntry>? entries)
    {
        if (entries is null || !key.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) || key.Contains('/') || key.Contains('\\'))
        {
            return null;
        }
        foreach (var entry in entries)
        {
            if (entry.TargetPath is { } target && string.Equals(Path.GetFileName(target), key, StringComparison.OrdinalIgnoreCase))
            {
                return entry.Id;
            }
        }
        return null;
    }

    [GeneratedRegex(@"^images/[0-9a-f]{64}\.png\z", RegexOptions.CultureInvariant)]
    private static partial Regex ThumbnailPattern();
}

/// <summary>Decoded thumbnails, decoded on first use and capped: the least recently used one goes.</summary>
public sealed class ThumbnailCache<T>(int limit, Func<string, T?> decode) where T : class
{
    private readonly Dictionary<string, LinkedListNode<(string Key, T Value)>> _map = new(StringComparer.Ordinal);
    private readonly LinkedList<(string Key, T Value)> _order = new();

    /// <summary>How many decodes ran.</summary>
    public int Decodes { get; private set; }

    /// <summary>How many are held.</summary>
    public int Count => _map.Count;

    /// <summary>The thumbnail for a key that passed <see cref="ClipboardScope.IsThumbnailKey"/>, or null.</summary>
    public T? Get(string key)
    {
        if (!ClipboardScope.IsThumbnailKey(key))
        {
            return null;
        }
        if (_map.TryGetValue(key, out var node))
        {
            _order.Remove(node);
            _order.AddFirst(node);
            return node.Value.Value;
        }
        Decodes++;
        if (decode(key) is not { } value)
        {
            return null;
        }
        _map[key] = _order.AddFirst((key, value));
        if (_map.Count > limit && _order.Last is { } last)
        {
            _ = _map.Remove(last.Value.Key);
            _order.RemoveLast();
        }
        return value;
    }
}
