namespace Flash.Kit.DesktopShell;

/// <summary>What a slot's icon surface depends on. Running and focus state are not part of it: they change with
/// every window switch, and only the small mark under the icon shows them.</summary>
/// <param name="Kind">The slot's kind.</param>
/// <param name="Key">The slot's key.</param>
/// <param name="Full">Whether a Recycle Bin is full (it draws a different glyph).</param>
public readonly record struct DockIconLook(DockItemKind Kind, string Key, bool Full);

/// <summary>The mark under a slot.</summary>
public enum DockMark
{
    /// <summary>No mark: the app is not running (or the slot is not an app).</summary>
    None,

    /// <summary>A small dim dot: the app runs in the background.</summary>
    Running,

    /// <summary>A short bright bar: the app is in front.</summary>
    Active,
}

/// <summary>The part of the dock's window that takes input (and draws, as a window region clips both).</summary>
public enum DockRegion
{
    /// <summary>The whole window: the pointer plays over the dock, a menu or drag holds it, or something moves.</summary>
    Active,

    /// <summary>The resting pill and the reach of its shadow.</summary>
    Rest,

    /// <summary>The reveal strip of a hidden dock.</summary>
    Hidden,
}

/// <summary>Small pure rules the dock's window follows, kept here so they can be tested without a window.</summary>
public static class DockSlotRules
{
    /// <summary>The icon look of <paramref name="item"/>; equal looks share one painted surface.</summary>
    public static DockIconLook IconLook(DockItem item)
    {
        ArgumentNullException.ThrowIfNull(item);
        return new DockIconLook(item.Kind, item.Key, item.Full);
    }

    /// <summary>The mark under <paramref name="item"/>.</summary>
    public static DockMark Mark(DockItem item)
    {
        ArgumentNullException.ThrowIfNull(item);
        return !item.Running ? DockMark.None : item.Active ? DockMark.Active : DockMark.Running;
    }

    /// <summary>Whether the name pill shows: over a hovered slot, unless the dock is hidden, an icon is being
    /// dragged, a menu or stack list holds the dock, or the window preview is open (it already names the app, and the
    /// two would stack on top of each other).</summary>
    public static bool TooltipVisible(int hover, bool hidden, bool dragging, int holds, bool previewOpen) =>
        hover >= 0 && !hidden && !dragging && holds <= 0 && !previewOpen;

    /// <summary>Whether an open window preview stays: while the pointer is on the icon it belongs to or inside the
    /// preview itself. Anywhere else (another icon, off the dock) it goes after the grace period, and the name pills
    /// come back.</summary>
    public static bool KeepPreview(string? shownKey, string? hoveredKey, bool insidePreview) =>
        shownKey is not null && (insidePreview || hoveredKey == shownKey);

    /// <summary>The region state: it changes only between these three, never per frame of a hover.</summary>
    public static DockRegion Region(bool engaged, bool moving, bool hidden) =>
        engaged || moving ? DockRegion.Active : hidden ? DockRegion.Hidden : DockRegion.Rest;

    /// <summary>Whether the pointer must still be checked at rest: the clock runs only while something moves, so a
    /// slow timer looks for a pointer that slipped away through the transparent headroom (which sends no message).</summary>
    public static bool NeedsPointerWatch(bool inside, bool hidden, bool pressed, int holds) =>
        inside && !hidden && !pressed && holds <= 0;

    /// <summary><paramref name="rect"/> moved (and shrunk if it must be) to lie wholly inside <paramref name="area"/>.</summary>
    public static ShellRect ClampInto(ShellRect rect, ShellRect area)
    {
        var width = Math.Max(0, Math.Min(rect.Width, area.Width));
        var height = Math.Max(0, Math.Min(rect.Height, area.Height));
        var x = Math.Clamp(rect.X, area.X, Math.Max(area.X, area.Right - width));
        var y = Math.Clamp(rect.Y, area.Y, Math.Max(area.Y, area.Bottom - height));
        return new ShellRect(x, y, width, height);
    }
}

/// <summary>A small least-recently-used cache: the dock keeps its painted name pills here so sweeping the pointer
/// across the icons never paints the same label twice. Evicted values go to <c>release</c>, except the one
/// <c>inUse</c> names, which stays until the next eviction.</summary>
/// <typeparam name="TValue">The cached value.</typeparam>
public sealed class DockLru<TValue>
{
    private readonly int _capacity;
    private readonly Action<TValue> _release;
    private readonly Dictionary<string, LinkedListNode<(string Key, TValue Value)>> _map = [];
    private readonly LinkedList<(string Key, TValue Value)> _order = new();

    /// <summary>A cache of at most <paramref name="capacity"/> entries.</summary>
    public DockLru(int capacity, Action<TValue> release)
    {
        ArgumentNullException.ThrowIfNull(release);
        _capacity = Math.Max(1, capacity);
        _release = release;
    }

    /// <summary>How many entries it holds.</summary>
    public int Count => _map.Count;

    /// <summary>The value under <paramref name="key"/>, now the most recently used.</summary>
    public bool TryGet(string key, out TValue value)
    {
        if (_map.TryGetValue(key, out var node))
        {
            _order.Remove(node);
            _order.AddFirst(node);
            value = node.Value.Value;
            return true;
        }
        value = default!;
        return false;
    }

    /// <summary>Adds <paramref name="value"/> under <paramref name="key"/>; the oldest entries past the capacity are
    /// released, skipping <paramref name="inUse"/>.</summary>
    public void Add(string key, TValue value, string? inUse = null)
    {
        if (_map.Remove(key, out var old))
        {
            _order.Remove(old);
            _release(old.Value.Value);
        }
        _map[key] = _order.AddFirst((key, value));
        var node = _order.Last;
        while (_map.Count > _capacity && node is not null)
        {
            var previous = node.Previous;
            if (node.Value.Key != inUse && node.Value.Key != key)
            {
                _order.Remove(node);
                _ = _map.Remove(node.Value.Key);
                _release(node.Value.Value);
            }
            node = previous;
        }
    }

    /// <summary>Releases every entry.</summary>
    public void Clear()
    {
        foreach (var (_, value) in _order)
        {
            _release(value);
        }
        _order.Clear();
        _map.Clear();
    }
}
