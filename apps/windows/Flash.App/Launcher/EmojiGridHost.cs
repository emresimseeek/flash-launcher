using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using E = Flash.Design.FlashTokens.Emoji;

namespace Flash.App.Launcher;

/// <summary>
/// The emoji scope's full-width grid: the category pills, the tiles in lines of the session's column count, and
/// a preview bar for the hovered or else the selected emoji. One <see cref="ItemsRepeater"/> stacks the lines, so
/// only the lines near the viewport exist even when "All" holds every emoji, and a recycled line is rebound by
/// index. No part takes focus: the search field keeps the typing and the keys.
/// </summary>
internal sealed class EmojiGridHost
{
    private static readonly Style _pillStyle = SettingsUi.StyleOf("EmojiPillStyle");
    private static readonly Style _pillActiveStyle = SettingsUi.StyleOf("EmojiPillActiveStyle");
    private static readonly Style _pillTextStyle = SettingsUi.StyleOf("EmojiPillTextStyle");
    private static readonly Style _pillTextActiveStyle = SettingsUi.StyleOf("EmojiPillTextActiveStyle");

    // Where a scrolled-to tile or pill lands in its viewport: the middle, as the Mac app scrolls them.
    private const double Centre = 0.5;

    private readonly PartGrid _root;
    private readonly ScrollViewer _scroll;
    private readonly ItemsRepeater _repeater;
    private readonly TextBlock _empty;
    private readonly Border _previewDivider;
    private readonly PartGrid _preview;
    private readonly TextBlock _previewGlyph = new() { Style = SettingsUi.StyleOf("EmojiPreviewGlyphStyle") };
    private readonly TextBlock _previewName = new() { Style = SettingsUi.StyleOf("EmojiPreviewNameStyle") };
    private readonly TextBlock _previewCode = new() { Style = SettingsUi.StyleOf("EmojiPreviewCodeStyle") };
    private readonly Border _previewCategory;
    private readonly TextBlock _previewCategoryText = new() { Style = SettingsUi.StyleOf("EmojiCategoryTextStyle") };
    private readonly BulkObservableList<DisplayLine> _lines = new();
    private readonly Dictionary<Grid, LineView> _views = [];
    private readonly Dictionary<string, (PartGrid Pill, TextBlock Text)> _pillParts = new(StringComparer.Ordinal);
    private SearchSession? _session;
    // The session owns and disposes its blocks: the bound one is read through it, and only while it is still that block.
    private IRowBlock? Block =>
        _session?.Block is { } block && (block.QueryNo, block.BlockNo, block.Count, _columns) == _bound ? block : null;
    private (ulong QueryNo, ulong BlockNo, int Count, int Columns) _bound;
    private int _columns = 1;
    private int _selection = -1;
    private int _hovered = -1;
    private string _category = "\0";

    public EmojiGridHost()
    {
        _repeater = new ItemsRepeater
        {
            Layout = new StackLayout { Spacing = E.GridSpacing },
            ItemsSource = _lines,
            Margin = new Thickness(FlashTokens.Space.L, FlashTokens.Space.M, FlashTokens.Space.L, FlashTokens.Space.M),
            // Read through the settings helper: its cast attribute keeps the template usable in the trimmed app.
            ItemTemplate = SettingsUi.TemplateOf("PluginGridLineTemplate"),
        };
        _repeater.ElementPrepared += OnElementPrepared;
        _repeater.ElementClearing += OnElementClearing;
        _scroll = new ScrollViewer
        {
            Content = _repeater,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            IsTabStop = false,
            AllowFocusOnInteraction = false,
        };
        AutomationProperties.SetAutomationId(_scroll, "flash.emoji.tiles");
        _empty = new TextBlock
        {
            Style = SettingsUi.StyleOf("EmojiEmptyStyle"),
            Text = EmojiGrid.EmptyLine,
            Margin = new Thickness(0, FlashTokens.Space.L, 0, 0),
            Visibility = Visibility.Collapsed,
        };
        AutomationProperties.SetAutomationId(_empty, "flash.emoji.empty");
        _previewCategory = new Border
        {
            Style = SettingsUi.StyleOf("EmojiCategoryBadgeStyle"),
            CornerRadius = new CornerRadius(FlashTokens.Launcher.StorePillRadius),
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            Child = _previewCategoryText,
        };
        _preview = PreviewBar();
        _previewDivider = Divider();
        _root = new PartGrid();
        AutomationProperties.SetAutomationId(_root, "flash.emoji.grid");
        FrameworkElement[] rows = [PillBar(), Divider(), _scroll, _previewDivider, _preview];
        for (var i = 0; i < rows.Length; i++)
        {
            _root.RowDefinitions.Add(new RowDefinition { Height = i == 2 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
            Grid.SetRow(rows[i], i);
            _root.Children.Add(rows[i]);
        }
        Grid.SetRow(_empty, 2);
        _root.Children.Add(_empty);
    }

    /// <summary>The element placed in the launcher's plugin surface slot.</summary>
    public UIElement Root => _root;

    /// <summary>Shows the session's emoji block: binds it once, then only moves the highlight and the preview.</summary>
    public void Show(SearchSession session)
    {
        _session = session;
        ShowCategory(session.EmojiCategory);
        var block = session.View == SessionView.Rows ? session.Block : null;
        var columns = Math.Max(session.EmojiColumns, 1);
        var shape = block is null ? default : (block.QueryNo, block.BlockNo, block.Count, columns);
        if (shape != _bound)
        {
            _bound = shape;
            _columns = columns;
            _selection = session.Selection;
            _hovered = -1;
            Rebind();
        }
        else if (session.Selection != _selection)
        {
            var previous = _selection;
            _selection = session.Selection;
            Restyle(previous);
            Restyle(_selection);
            BringSelectionIntoView();
        }
        // An empty category or query keeps the pills, so Tab can step on to the next one.
        _empty.Visibility = block is null && session.View is SessionView.NoResults or SessionView.ScopeEmpty
            ? Visibility.Visible
            : Visibility.Collapsed;
        ShowPreview();
    }

    /// <summary>Drops the tiles shown, so the next emoji block binds from scratch.</summary>
    public void Reset()
    {
        if (_bound == default && _lines.Count == 0)
        {
            return;
        }
        foreach (var view in _views.Values)
        {
            view.Unbind();
        }
        _lines.ClearAll();
        _bound = default;
        _selection = -1;
        _hovered = -1;
        _session = null;
    }

    private static Border Divider() => new() { Style = SettingsUi.StyleOf("SurfaceDividerStyle") };

    private ScrollViewer PillBar()
    {
        var pills = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(FlashTokens.Space.L, 0, FlashTokens.Space.L, 0),
        };
        foreach (var category in EmojiGrid.Categories)
        {
            pills.Children.Add(Pill(category));
        }
        return new ScrollViewer
        {
            Content = pills,
            Height = E.PillBarHeight,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden,
            HorizontalScrollMode = ScrollMode.Enabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollMode = ScrollMode.Disabled,
            IsTabStop = false,
            AllowFocusOnInteraction = false,
        };
    }

    // The badge, the name, the shortcode taking the slack, the category and the Tab hint, so the category and the
    // hint keep the bar's right edge.
    private PartGrid PreviewBar()
    {
        var badge = new Border
        {
            Style = SettingsUi.StyleOf("EmojiPreviewBadgeStyle"),
            Width = FlashTokens.RichUi.EmptyIconSize,
            Height = FlashTokens.RichUi.EmptyIconSize,
            Child = _previewGlyph,
        };
        var hint = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        hint.Children.Add(SettingsUi.Keycaps(new[] { "Tab" }));
        hint.Children.Add(new TextBlock { Style = SettingsUi.StyleOf("EmojiHintTextStyle"), Text = EmojiGrid.CategoryHint });
        var bar = new PartGrid
        {
            Height = E.PreviewBarHeight,
            ColumnSpacing = FlashTokens.Space.S,
            Padding = new Thickness(FlashTokens.Space.L, 0, FlashTokens.Space.L, 0),
        };
        AutomationProperties.SetAutomationId(bar, "flash.emoji.preview");
        FrameworkElement[] parts = [badge, _previewName, _previewCode, _previewCategory, hint];
        for (var i = 0; i < parts.Length; i++)
        {
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = i == 2 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
            Grid.SetColumn(parts[i], i);
            bar.Children.Add(parts[i]);
        }
        return bar;
    }

    // An inactive pill is clear; the hit layer under its title is a fill nobody sees, so the whole pill takes the
    // pointer and not only its letters, as a tile does.
    private PartGrid Pill(EmojiCategory category)
    {
        var text = new TextBlock
        {
            Style = _pillTextStyle,
            Text = category.Title,
            Margin = new Thickness(FlashTokens.Launcher.StorePillPadH, 0, FlashTokens.Launcher.StorePillPadH, 0),
        };
        var pill = new PartGrid
        {
            Style = _pillStyle,
            CornerRadius = new CornerRadius(FlashTokens.Launcher.StorePillRadius),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
        };
        pill.Children.Add(new Border { Style = SettingsUi.StyleOf("EmojiTileHitStyle") });
        pill.Children.Add(text);
        AutomationProperties.SetAutomationId(pill, $"flash.emoji.cat.{(category.Tag.Length == 0 ? "all" : category.Tag)}");
        AutomationProperties.SetName(pill, category.Title);
        // A tap picks the category; the pill never takes focus, so the field keeps the keys.
        pill.Tapped += (_, e) =>
        {
            e.Handled = true;
            _session?.SetEmojiCategory(category.Tag);
        };
        _pillParts[category.Tag] = (pill, text);
        return pill;
    }

    private void ShowCategory(string tag)
    {
        if (tag == _category)
        {
            return;
        }
        if (_pillParts.TryGetValue(_category, out var old))
        {
            old.Pill.Style = _pillStyle;
            old.Text.Style = _pillTextStyle;
        }
        _category = tag;
        if (_pillParts.TryGetValue(tag, out var now))
        {
            now.Pill.Style = _pillActiveStyle;
            now.Text.Style = _pillTextActiveStyle;
            // The active pill is scrolled to the bar's middle, as Tab may step past its right edge.
            now.Pill.StartBringIntoView(new BringIntoViewOptions { AnimationDesired = false, HorizontalAlignmentRatio = Centre });
        }
    }

    // A new block or column count starts the lines over at the top, then shows the selection.
    private void Rebind()
    {
        foreach (var view in _views.Values)
        {
            view.Unbind();
        }
        var lines = Block is { } block ? EmojiGrid.Lines(block.Count, _columns) : 0;
        _lines.ReplaceAll(Enumerable.Range(0, lines).Select(i => new DisplayLine(i)));
        _ = _scroll.ChangeView(null, 0, null, true);
        _ = _scroll.DispatcherQueue.TryEnqueue(BringSelectionIntoView);
    }

    private void OnElementPrepared(ItemsRepeater sender, ItemsRepeaterElementPreparedEventArgs args)
    {
        if (args.Element is not Grid root)
        {
            AppLog.Warn($"emoji line not prepared type={args.Element?.GetType().Name}");
            return;
        }
        if (!_views.TryGetValue(root, out var view))
        {
            view = new LineView(root, this);
            _views[root] = view;
        }
        view.Bind(args.Index);
    }

    private void OnElementClearing(ItemsRepeater sender, ItemsRepeaterElementClearingEventArgs args)
    {
        if (args.Element is Grid root && _views.TryGetValue(root, out var view))
        {
            view.Unbind();
        }
    }

    private void Restyle(int index)
    {
        foreach (var view in _views.Values)
        {
            view.Restyle(index);
        }
    }

    // The selected line is scrolled to the viewport's middle on every move, as the Mac app's grid does; the first
    // and last lines stop at the ends. A line out of view is realized first, so it has a place to scroll to.
    private void BringSelectionIntoView()
    {
        if (Block is not { Count: > 0 } block || _selection < 0 || _selection >= block.Count)
        {
            return;
        }
        var element = _repeater.GetOrCreateElement(_selection / _columns);
        element.UpdateLayout();
        element.StartBringIntoView(new BringIntoViewOptions { AnimationDesired = false, VerticalAlignmentRatio = Centre });
    }

    private void Hover(int index, bool inside)
    {
        if (inside)
        {
            _hovered = index;
        }
        else if (_hovered == index)
        {
            _hovered = -1;
        }
        Restyle(index);
        ShowPreview();
    }

    private void Activate(int index)
    {
        if (_session is not { } session || index < 0)
        {
            return;
        }
        session.Select(index);
        session.Activate(Pick.Primary);
    }

    // The hovered tile leads, as on the Mac; without one the selection is previewed.
    private void ShowPreview()
    {
        var index = _hovered >= 0 ? _hovered : _selection;
        var current = Block;
        var shown = current is { } block && index >= 0 && index < block.Count;
        _preview.Visibility = _previewDivider.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        if (!shown)
        {
            return;
        }
        var record = current!.Record(index);
        _previewGlyph.Text = record.Title;
        _previewName.Text = record.Subtitle;
        _previewCode.Text = EmojiGrid.Shortcode(record.Subtitle);
        _previewCategoryText.Text = record.Accessory;
        _previewCategory.Visibility = record.Accessory.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    }

    private bool IsSelected(int index) => index == _selection;

    private void Unhover()
    {
        _hovered = -1;
        ShowPreview();
    }

    private bool IsHovered(int index) => index == _hovered;

    /// <summary>One recycled line: a tile per column, each showing the block row at its index or nothing.</summary>
    private sealed class LineView
    {
        private readonly Grid _root;
        private readonly EmojiGridHost _host;
        private readonly List<TileView> _tiles = [];

        public LineView(Grid root, EmojiGridHost host)
        {
            _root = root;
            _host = host;
            _root.ColumnSpacing = E.GridSpacing;
        }

        public void Bind(int line)
        {
            EnsureColumns(_host._columns);
            var block = _host.Block;
            for (var column = 0; column < _tiles.Count; column++)
            {
                var index = (line * _host._columns) + column;
                _tiles[column].Bind(block is not null && index < block.Count ? index : -1, block);
            }
        }

        public void Unbind()
        {
            foreach (var tile in _tiles)
            {
                tile.Bind(-1, null);
            }
        }

        public void Restyle(int index)
        {
            foreach (var tile in _tiles)
            {
                if (tile.Index == index && index >= 0)
                {
                    tile.Restyle();
                }
            }
        }

        private void EnsureColumns(int columns)
        {
            if (_tiles.Count == columns)
            {
                return;
            }
            _root.Children.Clear();
            _root.ColumnDefinitions.Clear();
            _tiles.Clear();
            for (var i = 0; i < columns; i++)
            {
                _root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                var tile = new TileView(_host);
                Grid.SetColumn(tile.Root, i);
                _root.Children.Add(tile.Root);
                _tiles.Add(tile);
            }
        }
    }

    /// <summary>One tile: an invisible hit layer, the hover or selection fill, and the glyph.</summary>
    private sealed class TileView
    {
        private static readonly Style _tileStyle = SettingsUi.StyleOf("EmojiTileStyle");
        private static readonly Style _hoverStyle = SettingsUi.StyleOf("EmojiTileHoverStyle");
        private static readonly Style _selectedStyle = SettingsUi.StyleOf("EmojiTileSelectedStyle");

        private readonly EmojiGridHost _host;
        private readonly Border _fill;
        private readonly TextBlock _glyph;

        public TileView(EmojiGridHost host)
        {
            _host = host;
            _fill = new Border
            {
                Style = _tileStyle,
                CornerRadius = new CornerRadius(E.CellRadius),
                BorderThickness = new Thickness(E.SelectionBorderWidth),
            };
            _glyph = new TextBlock { Style = SettingsUi.StyleOf("PluginGridGlyphStyle") };
            Root = new PartGrid { Height = E.CellSize };
            Root.Children.Add(new Border { Style = SettingsUi.StyleOf("EmojiTileHitStyle") });
            Root.Children.Add(_fill);
            Root.Children.Add(_glyph);
            // A tap selects and runs the primary action like Enter; hover only changes the preview.
            Root.Tapped += (_, e) =>
            {
                if (Index >= 0)
                {
                    e.Handled = true;
                    _host.Activate(Index);
                }
            };
            Root.PointerEntered += (_, _) =>
            {
                if (Index >= 0)
                {
                    _host.Hover(Index, inside: true);
                }
            };
            Root.PointerExited += (_, _) =>
            {
                if (Index >= 0)
                {
                    _host.Hover(Index, inside: false);
                }
            };
        }

        public PartGrid Root { get; }

        public int Index { get; private set; } = -1;

        // A wheel scroll rebinds the tile under a still pointer, which raises no exit: the hover it held is gone.
        public void Bind(int index, IRowBlock? block)
        {
            if (index != Index && Index >= 0 && _host.IsHovered(Index))
            {
                _host.Unhover();
            }
            Index = index;
            if (index < 0 || block is null)
            {
                _glyph.Text = "";
                Root.Visibility = Visibility.Collapsed;
                return;
            }
            var record = block.Record(index);
            _glyph.Text = record.Title;
            Root.Visibility = Visibility.Visible;
            AutomationProperties.SetAutomationId(Root, $"flash.emoji.tile.{index}");
            AutomationProperties.SetName(Root, $"{record.Title} {record.Subtitle}");
            Restyle();
        }

        public void Restyle() =>
            _fill.Style = _host.IsSelected(Index) ? _selectedStyle : _host.IsHovered(Index) ? _hoverStyle : _tileStyle;
    }
}
