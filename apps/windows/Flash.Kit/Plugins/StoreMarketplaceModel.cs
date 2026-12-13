using Flash.Core;
using Flash.Kit.Apps;
using Flash.Kit.Launcher;
using Flash.Kit.Support;

namespace Flash.Kit.Plugins;

/// <summary>Category filter pills shown at the top of the in-app Plugin Store.</summary>
public enum StoreCategory
{
    /// <summary>All store entries compatible with this OS.</summary>
    All,
    /// <summary>Built-in native Flash extensions.</summary>
    Native,
    /// <summary>Developer-focused plugins.</summary>
    Developer,
    /// <summary>General productivity plugins.</summary>
    Productivity,
    /// <summary>Plugins already installed locally.</summary>
    Installed,
}

/// <summary>Where the Plugin Store's list stands since the panel entered the store.</summary>
public enum StoreLoadState
{
    /// <summary>No store rows yet; the core may still be fetching the index.</summary>
    Loading,
    /// <summary>No store rows arrived in time: the store is offline or has nothing to list.</summary>
    Unavailable,
    /// <summary>Store rows arrived.</summary>
    Loaded,
}

/// <summary>The keys the Store takes from the launcher's search field.</summary>
public enum StoreKey
{
    /// <summary>Selects the entry before.</summary>
    Up,
    /// <summary>Selects the entry after.</summary>
    Down,
    /// <summary>Selects a page of entries before.</summary>
    PageUp,
    /// <summary>Selects a page of entries after.</summary>
    PageDown,
    /// <summary>Opens the selected entry's detail; in the detail, runs its primary action.</summary>
    Enter,
}

/// <summary>What a Store key did: whether it was taken, and the core row to activate, if any.</summary>
/// <param name="Handled">Whether the Store took the key.</param>
/// <param name="ActivateRow">The core row to activate, or -1.</param>
/// <param name="Alternate">Whether the activation is the alternate pick (inspect source).</param>
public readonly record struct StoreKeyResult(bool Handled, int ActivateRow = -1, bool Alternate = false)
{
    /// <summary>The key is not the Store's.</summary>
    public static StoreKeyResult Ignored => new(false);

    /// <summary>The Store took the key and changed its own view.</summary>
    public static StoreKeyResult Taken => new(true);
}

/// <summary>One card entry projected from a Store scope result row.</summary>
public sealed record StoreCardItem(
    string ItemKey,
    int RowIndex,
    string Title,
    string Subtitle,
    string IconKey,
    string Accessory,
    bool IsNotice,
    bool IsNative,
    bool IsInstalled,
    bool IsCompatibleOnWindows,
    StoreCategory Category)
{
    /// <summary>Projects a <see cref="ResultRecord"/> into a store card with OS compatibility and category metadata.</summary>
    public static StoreCardItem FromRow(ResultRecord rec, int rowIndex, string itemKey)
    {
        var isNotice = string.Equals(rec.IconKey, "storeicon:warning", StringComparison.Ordinal)
            || itemKey.StartsWith("store:notice:", StringComparison.Ordinal);
        var isNative = rec.IconKey.StartsWith("storeicon:native.", StringComparison.Ordinal);
        var isInstalled = rec.Accessory is "Installed" or "Update" or "Turned off" or "Preparing\u2026" or "Revoked";
        var isIncompatible = rec.Accessory.Contains("macOS only", StringComparison.OrdinalIgnoreCase)
            || rec.Subtitle.Contains("macOS only", StringComparison.OrdinalIgnoreCase);

        StoreCategory category;
        if (isNative)
        {
            category = StoreCategory.Native;
        }
        else if (rec.Title.Contains("git", StringComparison.OrdinalIgnoreCase)
            || rec.Title.Contains("linear", StringComparison.OrdinalIgnoreCase)
            || rec.Title.Contains("code", StringComparison.OrdinalIgnoreCase)
            || rec.Title.Contains("npm", StringComparison.OrdinalIgnoreCase)
            || rec.Subtitle.Contains("developer", StringComparison.OrdinalIgnoreCase))
        {
            category = StoreCategory.Developer;
        }
        else
        {
            category = StoreCategory.Productivity;
        }

        return new StoreCardItem(
            itemKey,
            rowIndex,
            rec.Title,
            rec.Subtitle,
            rec.IconKey,
            rec.Accessory,
            isNotice,
            isNative,
            isInstalled,
            !isIncompatible,
            category);
    }
}

/// <summary>
/// Headless model for the in-app Plugin Store: search results projection, OS-compatible filtering,
/// category pills, detail/permission/source drawer backed by <see cref="ICoreClient.StoreDetail"/>,
/// and kill-list / safety notice banners.
/// </summary>
public sealed class StoreMarketplaceModel(ICoreClient core, IUiTimers timers)
{
    /// <summary>
    /// How long the store may load before it counts as unavailable: the core's connect timeout for the
    /// index, so a slow but working network still gets its list.
    /// </summary>
    public static readonly TimeSpan LoadLimit = TimeSpan.FromSeconds(15);

    private IDisposable? _loadLimit;
    private bool _entered;
    private bool _limitPassed;
    private bool _sawStoreRows;
    private int _changesSinceEnter;
    private bool _checkEnded;

    /// <summary>Where the list stands since the last <see cref="Enter"/> or <see cref="Retry"/>.</summary>
    public StoreLoadState LoadState
    {
        get
        {
            if (!_entered || _sawStoreRows)
            {
                return StoreLoadState.Loaded;
            }
            if (!_limitPassed)
            {
                return StoreLoadState.Loading;
            }
            // A typed query that matches nothing cannot tell a missing index from no match, so only the
            // full list without store rows says the store is unavailable.
            return Query.Trim().Length == 0 ? StoreLoadState.Unavailable : StoreLoadState.Loaded;
        }
    }

    /// <summary>The installed plugins, listed while the store is unavailable.</summary>
    public IReadOnlyList<InstalledPlugin> InstalledFallback { get; private set; } = [];

    /// <summary>The panel entered the store.</summary>
    public void Enter()
    {
        _entered = true;
        _selectedKey = null;
        _limitPassed = false;
        _sawStoreRows = false;
        _changesSinceEnter = 0;
        _checkEnded = false;
        InstalledFallback = [];
        // The core loads its cached index and fetches a stale or missing one only when told the store
        // is on screen; a fetch that failed leaves the index missing, so telling it again retries.
        try
        {
            core.ScopeShown(SearchScope.Store);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"store scope shown failed kind={e.GetType().Name}");
        }
        _loadLimit?.Dispose();
        _loadLimit = timers.Once(LoadLimit, PassLimit);
        Changed?.Invoke();
    }

    /// <summary>Asks the core for the store again after it was unavailable.</summary>
    public void Retry() => Enter();

    /// <summary>The core reported that its store state changed.</summary>
    public void OnStoreChanged()
    {
        if (!_entered || _limitPassed || _sawStoreRows)
        {
            return;
        }
        // The core reports a change when its index check starts and again when it ends. The list asked for
        // after the end decides: without store rows none are coming, so waiting out the rest of the limit
        // would only delay Retry, and with them a working check never shows unavailable on the way.
        _changesSinceEnter++;
        _checkEnded = _changesSinceEnter >= 2;
    }

    // Without an index the core still lists every built-in, installed or not, and its notices, so only a
    // row the store itself brings (a plugin to get, or an installed store plugin) shows the index is there.
    private static bool HasStoreRows(IReadOnlyList<StoreCardItem> items) =>
        items.Any(item => !item.IsNotice && !item.IsNative);

    private void PassLimit()
    {
        if (MarkLimitPassed())
        {
            Changed?.Invoke();
        }
    }

    private bool MarkLimitPassed()
    {
        _loadLimit?.Dispose();
        _loadLimit = null;
        if (_limitPassed || _sawStoreRows)
        {
            return false;
        }
        _limitPassed = true;
        try
        {
            InstalledFallback = core.Plugins();
        }
        catch (FlashException e)
        {
            AppLog.Warn($"store installed list failed kind={e.GetType().Name}");
            InstalledFallback = [];
        }
        return true;
    }

    /// <summary>Active category filter pill.</summary>
    public StoreCategory SelectedCategory { get; private set; } = StoreCategory.All;

    /// <summary>Whether entries incompatible with Windows are hidden from the grid.</summary>
    public bool OnlyCompatible { get; private set; } = true;

    /// <summary>Current search query inside the Store scope.</summary>
    public string Query { get; private set; } = "";

    /// <summary>All store rows projected from the latest core result block.</summary>
    public IReadOnlyList<StoreCardItem> Items { get; private set; } = [];

    /// <summary>Currently open detail/permission/source drawer item, or null when showing the grid.</summary>
    public StoreCardItem? DetailItem { get; private set; }

    /// <summary>Typed detail lines for <see cref="DetailItem"/> returned by the core.</summary>
    public IReadOnlyList<StoreDetailLine> DetailLines { get; private set; } = [];

    /// <summary>Latest kill-list or store safety notice event, or null.</summary>
    public StoreNoticeEvent? ActiveNotice { get; private set; }

    /// <summary>Status or error message shown inline in the Store header.</summary>
    public string? StatusMessage { get; private set; }

    /// <summary>Raised whenever items, category, notice, or detail drawer state changes.</summary>
    public event Action? Changed;

    /// <summary>How far PageUp and PageDown move: three rows of the three-column grid.</summary>
    public const int PageStep = 9;

    private string? _selectedKey;

    /// <summary>The entries in the order the surface draws them: notices first, then the cards.</summary>
    public IReadOnlyList<StoreCardItem> NavigableItems
    {
        get
        {
            var visible = FilteredItems;
            return [.. visible.Where(i => i.IsNotice), .. visible.Where(i => !i.IsNotice)];
        }
    }

    /// <summary>
    /// The selected entry: the one last chosen while it is still listed, else the first. Kept by item key, so a
    /// refreshed block or a new filter keeps the same plugin selected.
    /// </summary>
    public StoreCardItem? SelectedItem
    {
        get
        {
            var items = NavigableItems;
            return items.FirstOrDefault(i => string.Equals(i.ItemKey, _selectedKey, StringComparison.Ordinal))
                ?? (items.Count > 0 ? items[0] : null);
        }
    }

    /// <summary>Selects <paramref name="item"/> (a click), keeping an open detail on it.</summary>
    public void Select(StoreCardItem item)
    {
        _selectedKey = item.ItemKey;
        if (DetailItem is not null && !string.Equals(DetailItem.ItemKey, item.ItemKey, StringComparison.Ordinal))
        {
            DetailItem = item;
            DetailLines = ReadDetail(item.ItemKey);
        }
        Changed?.Invoke();
    }

    /// <summary>Moves the selection by <paramref name="delta"/> entries, stopping at either end.</summary>
    public bool Move(int delta)
    {
        var items = NavigableItems;
        if (items.Count == 0)
        {
            return false;
        }
        var at = SelectedItem is { } current ? Math.Max(0, IndexOf(items, current.ItemKey)) : 0;
        Select(items[Math.Clamp(at + delta, 0, items.Count - 1)]);
        return true;
    }

    /// <summary>
    /// A key from the search field while the Store is on screen. Arrows and pages move the selection (and
    /// the open detail with it); Enter opens the selected entry's detail, and in the detail runs its primary
    /// action (Ctrl+Enter the alternate). An empty Store leaves every key to the launcher.
    /// </summary>
    public StoreKeyResult Key(StoreKey key, bool control)
    {
        switch (key)
        {
            case StoreKey.Up:
                return Move(-1) ? StoreKeyResult.Taken : StoreKeyResult.Ignored;
            case StoreKey.Down:
                return Move(1) ? StoreKeyResult.Taken : StoreKeyResult.Ignored;
            case StoreKey.PageUp:
                return Move(-PageStep) ? StoreKeyResult.Taken : StoreKeyResult.Ignored;
            case StoreKey.PageDown:
                return Move(PageStep) ? StoreKeyResult.Taken : StoreKeyResult.Ignored;
            default:
                if (SelectedItem is not { } item)
                {
                    return StoreKeyResult.Ignored;
                }
                if (DetailItem is not null || control)
                {
                    return new StoreKeyResult(true, item.RowIndex, control);
                }
                OpenDetail(item);
                return StoreKeyResult.Taken;
        }
    }

    private static int IndexOf(IReadOnlyList<StoreCardItem> items, string key)
    {
        for (var i = 0; i < items.Count; i++)
        {
            if (string.Equals(items[i].ItemKey, key, StringComparison.Ordinal))
            {
                return i;
            }
        }
        return -1;
    }

    /// <summary>True when a detail/source drawer is currently open.</summary>
    public bool IsDetailOpen => DetailItem is not null;

    /// <summary>Store entries visible under the active category and OS compatibility filter.</summary>
    public IReadOnlyList<StoreCardItem> FilteredItems =>
        Items.Where(item =>
        {
            if (item.IsNotice)
            {
                return true;
            }
            if (OnlyCompatible && !item.IsCompatibleOnWindows)
            {
                return false;
            }
            return SelectedCategory switch
            {
                StoreCategory.All => true,
                StoreCategory.Installed => item.IsInstalled,
                StoreCategory.Native => item.IsNative,
                StoreCategory.Developer => item.Category == StoreCategory.Developer,
                StoreCategory.Productivity => item.Category == StoreCategory.Productivity,
                _ => true,
            };
        }).ToList();

    /// <summary>Updates the grid from the latest Store scope result block and refreshes any open detail drawer.</summary>
    public void UpdateFromBlock(IRowBlock? block, string query, Func<int, string> itemKeyOf)
    {
        Query = query;
        if (block is null)
        {
            Items = [];
            DetailItem = null;
            DetailLines = [];
            Changed?.Invoke();
            return;
        }

        var next = new List<StoreCardItem>(block.Count);
        for (var i = 0; i < block.Count; i++)
        {
            var rec = block.Record(i);
            var key = itemKeyOf(i);
            if (string.IsNullOrEmpty(key))
            {
                key = $"store:{i}:{rec.Title}";
            }
            next.Add(StoreCardItem.FromRow(rec, i, key));
        }
        Items = next;
        if (_entered && !_sawStoreRows && HasStoreRows(next))
        {
            _sawStoreRows = true;
            InstalledFallback = [];
            _loadLimit?.Dispose();
            _loadLimit = null;
        }
        else if (_checkEnded)
        {
            _ = MarkLimitPassed();
        }

        if (DetailItem is { } open)
        {
            var refreshed = Items.FirstOrDefault(x => string.Equals(x.ItemKey, open.ItemKey, StringComparison.Ordinal));
            if (refreshed is not null)
            {
                DetailItem = refreshed;
                DetailLines = ReadDetail(refreshed.ItemKey);
            }
            else
            {
                DetailItem = null;
                DetailLines = [];
            }
        }
        Changed?.Invoke();
    }

    /// <summary>Selects a category pill filter.</summary>
    public void SelectCategory(StoreCategory category)
    {
        if (SelectedCategory == category)
        {
            return;
        }
        SelectedCategory = category;
        Changed?.Invoke();
    }

    /// <summary>Toggles whether Windows-incompatible entries are filtered out.</summary>
    public void SetOnlyCompatible(bool onlyCompatible)
    {
        if (OnlyCompatible == onlyCompatible)
        {
            return;
        }
        OnlyCompatible = onlyCompatible;
        Changed?.Invoke();
    }

    /// <summary>Opens the detail, permission, and source inspection drawer for <paramref name="item"/>.</summary>
    public void OpenDetail(StoreCardItem item)
    {
        _selectedKey = item.ItemKey;
        DetailItem = item;
        DetailLines = ReadDetail(item.ItemKey);
        StatusMessage = null;
        Changed?.Invoke();
    }

    /// <summary>Closes the detail drawer back to the Store grid.</summary>
    public void CloseDetail()
    {
        if (DetailItem is null)
        {
            return;
        }
        DetailItem = null;
        DetailLines = [];
        Changed?.Invoke();
    }

    /// <summary>Handles Escape: closes the detail drawer if open and returns true.</summary>
    public bool Escape()
    {
        if (DetailItem is null)
        {
            return false;
        }
        CloseDetail();
        return true;
    }

    /// <summary>Records a kill-list or store safety notice from <see cref="StoreNoticeEvent"/>.</summary>
    public void OnStoreNotice(StoreNoticeEvent notice)
    {
        ActiveNotice = notice;
        Changed?.Invoke();
    }

    /// <summary>Dismisses the active kill-list / safety notice banner.</summary>
    public void DismissNotice()
    {
        if (ActiveNotice is null)
        {
            return;
        }
        ActiveNotice = null;
        Changed?.Invoke();
    }

    /// <summary>Sets an inline status line (for queued install/update/remove tasks).</summary>
    public void SetStatus(string? line)
    {
        StatusMessage = string.IsNullOrWhiteSpace(line) ? null : line;
        Changed?.Invoke();
    }

    /// <summary>Clears transient store view state when leaving the Store scope.</summary>
    public void Reset()
    {
        _selectedKey = null;
        DetailItem = null;
        DetailLines = [];
        StatusMessage = null;
        Changed?.Invoke();
    }

    private IReadOnlyList<StoreDetailLine> ReadDetail(string itemKey)
    {
        try
        {
            return core.StoreDetail(itemKey);
        }
        catch (FlashException e)
        {
            StatusMessage = e.Message;
            return [];
        }
    }
}
