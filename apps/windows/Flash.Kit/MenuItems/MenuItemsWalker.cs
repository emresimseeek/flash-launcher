using System.Diagnostics;
using System.Globalization;
using System.Text;
using Flash.Core;

namespace Flash.Kit.MenuItems;

/// <summary>One node of a window's menu as a reader sees it: a submenu (it has children) or a command.</summary>
public interface IMenuNode
{
    /// <summary>The raw title, possibly with <c>&amp;</c> access-key markers and a tab before the shortcut text.</summary>
    string Title { get; }

    /// <summary>The shortcut text the menu shows, when the reader has it apart from the title; may be empty.</summary>
    string Shortcut { get; }

    /// <summary>Whether the item could be picked when it was read.</summary>
    bool IsEnabled { get; }

    /// <summary>Whether the item shows a check mark.</summary>
    bool IsChecked { get; }

    /// <summary>Whether this is a separator line.</summary>
    bool IsSeparator { get; }

    /// <summary>Whether the node opens a submenu.</summary>
    bool HasChildren { get; }

    /// <summary>The submenu's nodes, read on demand (a reader may walk a slow app's tree here).</summary>
    IReadOnlyList<IMenuNode> Children();
}

/// <summary>A readable menu item kept for running it later: its node and the titles that lead to it.</summary>
public sealed record MenuEntry(string Token, IMenuNode Node, IReadOnlyList<string> Path);

/// <summary>What one read of a window's menus produced.</summary>
public sealed record MenuWalkResult(
    IReadOnlyList<MenuItemRecord> Records,
    IReadOnlyDictionary<string, MenuEntry> Entries,
    bool TimedOut,
    int Skipped)
{
    /// <summary>An empty read.</summary>
    public static MenuWalkResult Empty { get; } = new([], new Dictionary<string, MenuEntry>(), false, 0);

    /// <summary>How many items the user can run.</summary>
    public int CommandCount => Entries.Count;
}

/// <summary>The limits one read stays within, so a slow or huge app never holds the launcher.</summary>
public sealed record MenuWalkBudget(int MaxDepth, int MaxRecords, TimeSpan MaxTime)
{
    /// <summary>The core's caps (<c>MAX_MENU_DEPTH</c> 6, <c>MAX_MENU_ITEMS</c> 4096) and a time box well under
    /// a keystroke's patience.</summary>
    public static MenuWalkBudget Default { get; } = new(6, 4096, TimeSpan.FromMilliseconds(1500));
}

/// <summary>
/// Turns a menu tree into the core's preorder feed: separators, empty titles and disabled items are dropped, a
/// submenu with nothing runnable under it is dropped, access-key markers are removed and a tab-separated
/// shortcut moves to the shortcut column. The walk stops at the depth, count and time limits and keeps what it
/// has. Titles stay in memory only; nothing here logs them.
/// </summary>
public static class MenuItemsWalker
{
    /// <summary>Longest title kept, in UTF-16 units; longer titles are cut.</summary>
    public const int MaxTitleChars = 256;

    /// <summary>Walks <paramref name="roots"/> (the menu bar's top-level menus).</summary>
    public static MenuWalkResult Walk(
        IReadOnlyList<IMenuNode> roots,
        MenuWalkBudget budget,
        CancellationToken ct,
        Func<long>? clockMs = null)
    {
        ArgumentNullException.ThrowIfNull(roots);
        ArgumentNullException.ThrowIfNull(budget);
        var watch = Stopwatch.StartNew();
        var walk = new WalkState(budget, ct, clockMs ?? (() => watch.ElapsedMilliseconds));
        foreach (var root in roots)
        {
            if (!walk.Emit(root, null, depth: 1, []))
            {
                break;
            }
        }
        return new MenuWalkResult(walk.Records, walk.Entries, walk.TimedOut, walk.Skipped);
    }

    /// <summary>Splits a raw title into the text shown and the shortcut after a tab, removing access-key markers
    /// (<c>&amp;File</c> reads File; <c>&amp;&amp;</c> is a literal ampersand).</summary>
    public static (string Title, string Shortcut) Clean(string? raw)
    {
        if (string.IsNullOrEmpty(raw))
        {
            return ("", "");
        }
        var tab = raw.IndexOf('\t', StringComparison.Ordinal);
        var text = tab < 0 ? raw : raw[..tab];
        var shortcut = tab < 0 ? "" : raw[(tab + 1)..].Trim();
        var sb = new StringBuilder(text.Length);
        for (var i = 0; i < text.Length; i++)
        {
            var c = text[i];
            if (c == '&')
            {
                if (i + 1 < text.Length && text[i + 1] == '&')
                {
                    _ = sb.Append('&');
                    i++;
                }
                continue;
            }
            _ = sb.Append(char.IsControl(c) ? ' ' : c);
        }
        var title = sb.ToString().Trim();
        if (title.Length > MaxTitleChars)
        {
            title = title[..MaxTitleChars];
        }
        return (title, shortcut);
    }

    /// <summary>The opaque token of the item at preorder position <paramref name="index"/>.</summary>
    public static string TokenFor(int index) => "m" + index.ToString(CultureInfo.InvariantCulture);

    private sealed class WalkState(MenuWalkBudget budget, CancellationToken ct, Func<long> clockMs)
    {
        public List<MenuItemRecord> Records { get; } = [];
        public Dictionary<string, MenuEntry> Entries { get; } = new(StringComparer.Ordinal);
        public bool TimedOut { get; private set; }
        public int Skipped { get; private set; }

        private bool OutOfBudget()
        {
            if (ct.IsCancellationRequested || clockMs() > budget.MaxTime.TotalMilliseconds)
            {
                TimedOut = true;
                return true;
            }
            return Records.Count >= budget.MaxRecords;
        }

        // False once the walk must stop; what was emitted so far stays.
        public bool Emit(IMenuNode node, uint? parent, int depth, IReadOnlyList<string> path)
        {
            if (OutOfBudget())
            {
                return false;
            }
            bool separator;
            bool enabled;
            bool hasChildren;
            (string Title, string Shortcut) clean;
            try
            {
                separator = node.IsSeparator;
                enabled = node.IsEnabled;
                hasChildren = node.HasChildren;
                clean = Clean(node.Title);
                if (clean.Shortcut.Length == 0 && node.Shortcut is { Length: > 0 } own)
                {
                    clean.Shortcut = own.Trim();
                }
            }
            catch (Exception e) when (e is not OutOfMemoryException)
            {
                // A node of a closing window or a crashed app: skip it, keep the rest.
                Skipped++;
                return true;
            }
            if (separator || clean.Title.Length == 0 || !enabled)
            {
                return true;
            }
            var itemPath = path.Append(clean.Title).ToArray();
            if (!hasChildren)
            {
                var token = TokenFor(Records.Count);
                Records.Add(new MenuItemRecord(token, clean.Title, Truncate(clean.Shortcut), parent,
                    node.IsChecked ? MenuItemFlags.Checked : MenuItemFlags.None));
                Entries[token] = new MenuEntry(token, node, itemPath);
                return true;
            }
            if (depth >= budget.MaxDepth)
            {
                return true;
            }
            IReadOnlyList<IMenuNode> children;
            try
            {
                children = node.Children();
            }
            catch (Exception e) when (e is not OutOfMemoryException)
            {
                Skipped++;
                return true;
            }
            var at = Records.Count;
            Records.Add(new MenuItemRecord(TokenFor(at), clean.Title, "", parent, MenuItemFlags.Submenu));
            var keepGoing = true;
            foreach (var child in children)
            {
                if (!Emit(child, (uint)at, depth + 1, itemPath))
                {
                    keepGoing = false;
                    break;
                }
            }
            // A submenu with nothing runnable under it would be a dead path step; it is always the last record.
            if (Records.Count == at + 1)
            {
                Records.RemoveAt(at);
            }
            return keepGoing;
        }

        // The core caps shortcut text at 64 UTF-8 bytes.
        private static string Truncate(string shortcut)
        {
            var s = shortcut;
            while (Encoding.UTF8.GetByteCount(s) > 64)
            {
                s = s[..^1];
            }
            return s;
        }
    }
}

/// <summary>Where a menu node came from, which decides how it is run.</summary>
public enum MenuNodeSource
{
    /// <summary>A classic Win32 menu: run by posting its command id to the window.</summary>
    MenuHandle,

    /// <summary>A UI Automation menu item: run through its Invoke pattern, found again by its path.</summary>
    Automation,
}

/// <summary>A menu node copied out of the system while reading, so no system object outlives the read.</summary>
public sealed record MenuDataNode(
    string Title,
    string Shortcut,
    bool IsEnabled,
    bool IsChecked,
    bool IsSeparator,
    bool IsSubmenu,
    IReadOnlyList<IMenuNode> Items,
    MenuNodeSource Source = MenuNodeSource.MenuHandle,
    uint CommandId = 0) : IMenuNode
{
    /// <inheritdoc />
    public bool HasChildren => IsSubmenu;

    /// <inheritdoc />
    public IReadOnlyList<IMenuNode> Children() => Items;
}
