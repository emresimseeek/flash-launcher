using Flash.Core;
using Flash.Kit.Plugins;
using Flash.Kit.Support;

namespace Flash.Kit.Launcher;

/// <summary>
/// What one grid cell or dashboard card shows, copied out of the block so the view never holds the block
/// itself. A swatch cell carries its colour and ink, a glyph cell its glyph; neither has an image to open.
/// A dashboard row also carries its accessory text, which a plain row shows when it has no badge.
/// </summary>
public readonly record struct GridCell(
    int Row,
    string Title,
    string Subtitle,
    string ImageRef,
    uint? Swatch = null,
    bool LightInk = false,
    string GlyphText = "",
    string Accessory = "");

/// <summary>What a render has to change in a grid already on screen.</summary>
public enum GridUpdate
{
    /// <summary>Nothing changed.</summary>
    None,
    /// <summary>Only the selection moved: restyle the old and the new cell.</summary>
    Selection,
    /// <summary>A new block of the same plugin, layout and shape (a live update, a stale rerun): the lines
    /// on screen stay and only their contents are bound again, so nothing is rebuilt or scrolled.</summary>
    Values,
    /// <summary>A new block of the same plugin and layout in another shape (the next query): bind the cells
    /// again where the grid is scrolled to.</summary>
    Refresh,
    /// <summary>The first block, another plugin or another layout: bind the cells again from the top.</summary>
    Rebind,
}

/// <summary>
/// The view state of a plugin grid or dashboard between renders (UI thread). The session re-renders on every
/// selection change and every live update; this decides whether that render rebinds the lines, refills the
/// lines on screen in place, or only moves the highlight, so arrowing through a large grid and a plugin
/// refreshing its values many times a second never rebuild the tree.
/// </summary>
public sealed class PluginGridModel
{
    private (string Plugin, ulong QueryNo, ulong BlockNo, int Count, BlockLayoutInfo Info)? _shown;

    /// <summary>The cells of the block shown, in row order.</summary>
    public IReadOnlyList<GridCell> Cells { get; private set; } = [];

    /// <summary>The section-aware lines of the block shown.</summary>
    public GridGeometry Geometry { get; private set; } = GridGeometry.Build(0, 1, []);

    /// <summary>The layout of the block shown.</summary>
    public BlockLayoutInfo Info { get; private set; } = new(BlockLayoutKind.Grid, 1, 1, 1, false);

    /// <summary>The metrics of the block shown, by row (a dashboard's cards and its hero).</summary>
    public IReadOnlyDictionary<int, PluginMetric> Metrics { get; private set; } = new Dictionary<int, PluginMetric>();

    /// <summary>The metrics shown before the last update, to tell which values changed.</summary>
    public IReadOnlyDictionary<int, PluginMetric> PreviousMetrics { get; private set; } = new Dictionary<int, PluginMetric>();

    /// <summary>The hero's block row, or -1.</summary>
    public int HeroRow { get; private set; } = -1;

    /// <summary>The rich layout of the block shown: its visual primitives and its row badges.</summary>
    public PluginRichUiState RichUi { get; private set; } = PluginRichUiState.Empty;

    /// <summary>The plugin whose block is shown.</summary>
    public string Plugin { get; private set; } = "";

    /// <summary>The selected row.</summary>
    public int Selection { get; private set; }

    /// <summary>The row selected before the last update.</summary>
    public int PreviousSelection { get; private set; }

    /// <summary>
    /// Compares a render's inputs with what is shown and takes them over. <paramref name="live"/> says the
    /// block refreshes the one shown (the session kept its selection) rather than answering a new query.
    /// </summary>
    public GridUpdate Update(string plugin, IRowBlock block, BlockLayoutInfo info, IReadOnlyList<LayoutRecord> records, int selection, bool live = false)
    {
        PreviousSelection = Selection;
        Selection = Math.Clamp(selection, 0, Math.Max(block.Count - 1, 0));
        if (_shown is { } shown
            && shown.Plugin == plugin
            && shown.QueryNo == block.QueryNo
            && shown.BlockNo == block.BlockNo
            && shown.Count == block.Count
            && shown.Info == info)
        {
            return Selection == PreviousSelection ? GridUpdate.None : GridUpdate.Selection;
        }
        var sameLayout = _shown is { } before && before.Plugin == plugin && before.Info == info;
        _shown = (plugin, block.QueryNo, block.BlockNo, block.Count, info);
        Plugin = plugin;
        Info = info;
        var geometry = GridGeometry.ForLayout(block.Count, info, records, i => block.Record(i).Title);
        // Only a live refresh keeps the lines and the scroll: a new query of the same shape starts its
        // selection over, so it binds again and brings that selection into view.
        var update = !sameLayout ? GridUpdate.Rebind
            : live && geometry.HasSameShape(Geometry) ? GridUpdate.Values
            : GridUpdate.Refresh;
        Geometry = geometry;
        PreviousMetrics = update == GridUpdate.Values ? Metrics : new Dictionary<int, PluginMetric>();
        Metrics = PluginMetrics.From(records, block.Count);
        HeroRow = PluginHero.RowOf(records, block.Count);
        RichUi = PluginRichUiState.From(info, records);
        Cells = CellsOf(block, info, records);
        PreviousSelection = Selection;
        return update;
    }

    /// <summary>Forgets what was shown, so the next render binds again.</summary>
    public void Reset()
    {
        _shown = null;
        Cells = [];
        Geometry = GridGeometry.Build(0, 1, []);
        Metrics = PreviousMetrics = new Dictionary<int, PluginMetric>();
        HeroRow = -1;
        RichUi = PluginRichUiState.Empty;
        Plugin = "";
        Selection = PreviousSelection = 0;
    }

    // A swatch's colour and a glyph ride in the item record's image and text fields, so neither is ever
    // taken for an image reference to open.
    private static GridCell[] CellsOf(IRowBlock block, BlockLayoutInfo info, IReadOnlyList<LayoutRecord> records)
    {
        var items = new Dictionary<uint, LayoutRecord>();
        foreach (var record in records)
        {
            if (record.Kind == LayoutRecordKind.Item)
            {
                _ = items.TryAdd(record.Row, record);
            }
        }
        var cells = new GridCell[block.Count];
        for (var i = 0; i < cells.Length; i++)
        {
            var rec = block.Record(i);
            var cell = new GridCell(i, rec.Title, rec.Subtitle, "", Accessory: rec.Accessory);
            if (items.TryGetValue((uint)i, out var item))
            {
                cell = info.CellSwatch
                    ? SwatchColor.Parse(item.ImageRef) is { } rgb ? cell with { Swatch = rgb, LightInk = item.IsLightInk } : cell
                    : info.CellGlyph ? cell with { GlyphText = item.Text }
                    : cell with { ImageRef = item.ImageRef };
            }
            cells[i] = cell;
        }
        return cells;
    }
}

/// <summary>What a cell's image well shows.</summary>
public enum GridImageState
{
    /// <summary>No image: no reference, refused, failed, or a file the core could not give.</summary>
    Placeholder,
    /// <summary>Still being resolved or fetched; the placeholder shows until it is ready.</summary>
    Loading,
    /// <summary>A verified local file to decode.</summary>
    Ready,
}

/// <summary>
/// Resolves plugin image references for the grid (UI thread). Each reference is opened once, off the UI
/// thread, and the result posted back; a reference the core is still fetching is opened again when its
/// image event arrives. Only paths are kept, never decoded pixels; the set is dropped when the plugin
/// changes and when the grid is left, so it holds the references of one plugin visit at most.
/// </summary>
/// <param name="open">Opens a reference for a plugin (the core's image open); may throw.</param>
/// <param name="runOff">Runs work off the UI thread.</param>
/// <param name="post">Posts work back to the UI thread; false when the queue is gone.</param>
public sealed class GridImages(
    Func<string, string, ImageOpenResult?> open,
    Action<Action> runOff,
    Func<Action, bool> post)
{
    private readonly Dictionary<string, ImageOpenResult?> _known = new(StringComparer.Ordinal);
    private readonly HashSet<string> _pending = new(StringComparer.Ordinal);
    private readonly HashSet<string> _again = new(StringComparer.Ordinal);
    private int _generation;
    private string _plugin = "";

    /// <summary>A reference was resolved (again); cells showing it should redraw their image.</summary>
    public event Action<string>? Resolved;

    /// <summary>The plugin the references belong to; a different one drops everything known.</summary>
    public string Plugin
    {
        get => _plugin;
        set
        {
            if (!string.Equals(_plugin, value, StringComparison.Ordinal))
            {
                _plugin = value;
                Clear();
            }
        }
    }

    /// <summary>Maps the core's answer to what the cell shows.</summary>
    public static GridImageState StateOf(ImageOpenResult? result) => result switch
    {
        { State: ImageOpenState.Ready, Path.Length: > 0 } => GridImageState.Ready,
        { State: ImageOpenState.Loading } => GridImageState.Loading,
        _ => GridImageState.Placeholder,
    };

    /// <summary>The state of <paramref name="imageRef"/> now, asking the core the first time.</summary>
    public GridImageState State(string imageRef, out string path)
    {
        path = "";
        if (imageRef.Length == 0)
        {
            return GridImageState.Placeholder;
        }
        if (_known.TryGetValue(imageRef, out var result))
        {
            var state = StateOf(result);
            path = state == GridImageState.Ready ? result!.Path : "";
            return state;
        }
        Request(imageRef);
        return GridImageState.Loading;
    }

    /// <summary>The local file last resolved for <paramref name="imageRef"/>, or empty.</summary>
    public string KnownPath(string imageRef) =>
        _known.TryGetValue(imageRef, out var result) && StateOf(result) == GridImageState.Ready ? result!.Path : "";

    /// <summary>
    /// The core finished fetching <paramref name="imageRef"/>: when it belongs to this plugin and was
    /// asked for, it is opened again. Returns whether it was.
    /// </summary>
    public bool ImageReady(string plugin, string imageRef)
    {
        if (!string.Equals(plugin, _plugin, StringComparison.Ordinal))
        {
            return false;
        }
        // An answer still on its way may predate the fetch finishing, so it is asked once more after it.
        if (_pending.Contains(imageRef))
        {
            return _again.Add(imageRef);
        }
        if (!_known.Remove(imageRef))
        {
            return false;
        }
        Request(imageRef);
        return true;
    }

    /// <summary>Drops every reference and ignores answers still on their way.</summary>
    public void Clear()
    {
        _generation++;
        _known.Clear();
        _pending.Clear();
        _again.Clear();
    }

    private void Request(string imageRef)
    {
        if (!_pending.Add(imageRef))
        {
            return;
        }
        var plugin = _plugin;
        var generation = _generation;
        runOff(() =>
        {
            ImageOpenResult? result;
            try
            {
                result = open(plugin, imageRef);
            }
            catch (FlashException e)
            {
                AppLog.Info($"grid image not opened kind={e.Kind}");
                result = null;
            }
            catch (ObjectDisposedException)
            {
                // The core closed while the app quits; nothing is shown any more.
                return;
            }
            _ = post(() =>
            {
                if (generation != _generation)
                {
                    return;
                }
                _ = _pending.Remove(imageRef);
                _known[imageRef] = result;
                Resolved?.Invoke(imageRef);
                if (_again.Remove(imageRef))
                {
                    _ = _known.Remove(imageRef);
                    Request(imageRef);
                }
            });
        });
    }
}
