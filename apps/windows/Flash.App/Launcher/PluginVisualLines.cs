using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;

namespace Flash.App.Launcher;

/// <summary>What the lines of a visual dashboard bind from, gathered once per render by the grid host.</summary>
internal sealed record VisualContext(
    IReadOnlyList<GridCell> Cells,
    IReadOnlyDictionary<int, PluginMetric> Metrics,
    PluginRichUiState RichUi,
    int Selection,
    VisualTheme Theme,
    long NowEpochMs,
    Func<string, ImageSource?> Image)
{
    public PluginVisualsState Visuals => RichUi.Visuals;

    public PluginMetric? MetricOf(int row) => Metrics.GetValueOrDefault(row);
}

/// <summary>
/// One card holding a row's visual primitive under its title. Each primitive's view is made the first time
/// the card shows one and kept, so a recycled card or a live update only binds values again.
/// </summary>
internal sealed class VisualCardView
{
    private readonly CardLabel _label = new();
    private readonly Grid _header = new() { ColumnSpacing = FlashTokens.Space.S };
    private readonly Border _body = new();
    private readonly RowIconView _icon;
    private GaugeView? _gauge;
    private StripView? _strip;
    private CompassView? _compass;
    private ArcView? _arc;
    private ContrastView? _contrast;
    private ImagePreviewView? _image;
    private TimelineView? _timeline;
    private CountdownView? _countdown;
    private FrameworkElement? _content;

    public VisualCardView(Action<int> onPick)
    {
        _header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _label.Subtitle.HorizontalAlignment = HorizontalAlignment.Right;
        Grid.SetColumn(_label.Subtitle, 1);
        _icon = new RowIconView(_label.Title, FlashTokens.Space.Xs, FlashTokens.Icon.Semantic.TelemetrySize);
        _header.Children.Add(_icon.Root);
        _header.Children.Add(_label.Subtitle);
        var stack = new StackPanel { Spacing = FlashTokens.Space.S };
        stack.Children.Add(_header);
        stack.Children.Add(_body);
        Card = new Border
        {
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Padding = new Thickness(FlashTokens.Space.M),
            Child = stack,
            IsTabStop = false,
            AllowFocusOnInteraction = false,
        };
        // A tap selects and opens like Enter; the card never takes focus, so typing goes on in the field.
        Card.Tapped += (_, e) =>
        {
            if (Row >= 0)
            {
                e.Handled = true;
                onPick(Row);
            }
        };
        SetSelected(false);
    }

    public Border Card { get; }

    public int Row { get; private set; } = -1;

    /// <summary>The countdown this card shows, or null when it shows none.</summary>
    public PluginCountdown? Countdown => Row >= 0 && ReferenceEquals(_content, _countdown?.Root) ? _countdown?.Countdown : null;

    /// <summary>Shows <paramref name="cell"/>'s primitive in the Mac app's order of precedence.</summary>
    public void Bind(GridCell cell, VisualContext context)
    {
        // A card moved to another row starts its image and countdown over; one rebound to the same row by a
        // live update or a theme change keeps a decoded image, so it neither blanks nor decodes again.
        if (cell.Row != Row)
        {
            _image?.Unbind();
            _countdown?.Unbind();
        }
        Row = cell.Row;
        Card.Visibility = Visibility.Visible;
        _label.Bind(cell);
        var visuals = context.Visuals;
        var row = cell.Row;
        var theme = context.Theme;
        _icon.Bind(VisualIcons.ForCardHeader(context.RichUi, row, theme), row == context.Selection);
        var header = true;
        var centered = false;
        FrameworkElement? content = null;
        if (visuals.GaugesByRow.TryGetValue(row, out var gauge))
        {
            _gauge ??= new GaugeView();
            _gauge.Bind(gauge, theme);
            (content, header, centered) = (_gauge.Root, false, true);
        }
        else if (visuals.StripsByRow.TryGetValue(row, out var strip))
        {
            _strip ??= new StripView();
            _strip.Bind(strip, theme);
            content = _strip.Root;
        }
        else if (visuals.CompassesByRow.TryGetValue(row, out var compass))
        {
            _compass ??= new CompassView();
            _compass.Bind(compass, theme);
            (content, centered) = (_compass.Root, true);
        }
        else if (visuals.ArcsByRow.TryGetValue(row, out var arc))
        {
            _arc ??= new ArcView();
            _arc.Bind(arc, theme);
            (content, centered) = (_arc.Root, true);
        }
        else if (visuals.ContrastsByRow.TryGetValue(row, out var contrast))
        {
            _contrast ??= new ContrastView();
            _contrast.Bind(contrast);
            content = _contrast.Root;
        }
        else if (visuals.ImagesByRow.TryGetValue(row, out var image))
        {
            _image ??= new ImagePreviewView();
            _image.Bind(image, theme, context.Image);
            content = _image.Root;
        }
        else if (visuals.TimelinesByRow.TryGetValue(row, out var timeline))
        {
            _timeline ??= new TimelineView();
            _timeline.Bind(timeline, theme);
            content = _timeline.Root;
        }
        else if (visuals.CountdownsByRow.TryGetValue(row, out var countdown))
        {
            _countdown ??= new CountdownView();
            _countdown.Bind(countdown, cell.Title, cell.Subtitle, theme, context.NowEpochMs);
            (content, header) = (_countdown.Root, false);
        }
        // The primitive left behind lets go of its image or countdown.
        if (_image is not null && !ReferenceEquals(content, _image.Root))
        {
            _image.Unbind();
        }
        if (_countdown is not null && !ReferenceEquals(content, _countdown.Root))
        {
            _countdown.Unbind();
        }
        _content = content;
        if (!ReferenceEquals(_body.Child, content))
        {
            _body.Child = content;
        }
        _body.HorizontalAlignment = centered ? HorizontalAlignment.Center : HorizontalAlignment.Stretch;
        _header.Visibility = header ? Visibility.Visible : Visibility.Collapsed;
        SetSelected(row == context.Selection);
        AutomationProperties.SetName(Card, cell.Subtitle.Length > 0 ? $"{cell.Title}, {cell.Subtitle}" : cell.Title);
    }

    public void Unbind()
    {
        Row = -1;
        _content = null;
        _image?.Unbind();
        _countdown?.Unbind();
        Card.Visibility = Visibility.Collapsed;
    }

    public void SetSelected(bool selected)
    {
        _label.SetSelected(Card, selected);
        _icon.SetSelected(selected);
        _gauge?.Texts.SetSelected(selected);
        _compass?.Texts.SetSelected(selected);
        _arc?.Texts.SetSelected(selected);
        _contrast?.Texts.SetSelected(selected);
        _timeline?.Texts.SetSelected(selected);
        _countdown?.Texts.SetSelected(selected);
    }

    /// <summary>Moves the countdown shown here on to <paramref name="nowEpochMs"/>.</summary>
    public void Tick(long nowEpochMs)
    {
        if (Countdown is not null)
        {
            _countdown!.Tick(nowEpochMs);
        }
    }

    public void ImageResolved(string imageRef, Func<string, ImageSource?> resolve)
    {
        if (Row >= 0)
        {
            _image?.ImageResolved(imageRef, resolve);
        }
    }
}

/// <summary>One cell of a placed band: the row's visual card, or its KPI card when it has no visual.</summary>
internal sealed class PlacedSlot(Action<int> onPick)
{
    private VisualCardView? _visual;
    private MetricCardView? _metric;

    public FrameworkElement? Shown { get; private set; }

    public VisualCardView? Visual => Shown is not null && ReferenceEquals(Shown, _visual?.Card) ? _visual : null;

    /// <summary>Binds <paramref name="cell"/> and returns the element to place on the band.</summary>
    public FrameworkElement Bind(GridCell cell, VisualContext context)
    {
        if (DashboardVisuals.HasVisual(context.Visuals, cell.Row))
        {
            _metric?.Unbind();
            _visual ??= new VisualCardView(onPick);
            _visual.Bind(cell, context);
            Shown = _visual.Card;
        }
        else
        {
            _visual?.Unbind();
            _metric ??= new MetricCardView(onPick);
            var metric = context.MetricOf(cell.Row);
            _metric.Bind(cell, metric, RowIcons.ForCard(context.RichUi, cell.Row, metric), cell.Row == context.Selection);
            Shown = _metric.Card;
        }
        return Shown;
    }

    public void SetSelected(bool selected)
    {
        if (Visual is { } visual)
        {
            visual.SetSelected(selected);
        }
        else if (_metric is { Row: >= 0 } metric)
        {
            metric.SetSelected(selected);
        }
    }

    public void Unbind()
    {
        _visual?.Unbind();
        _metric?.Unbind();
        Shown = null;
    }
}

/// <summary>A band of compact metrics as one card of equal cells split by hairlines.</summary>
internal sealed class TelemetryView
{
    private readonly Grid _grid = new();
    private readonly List<(Border Cell, TextBlock Label, TextBlock Value, Polyline Divider, RowIconView Icon)> _cells = [];
    private readonly Action<int> _onPick;
    private readonly List<int> _rows = [];

    public TelemetryView(Action<int> onPick)
    {
        _onPick = onPick;
        Card = new Border
        {
            Style = VisualPaint.Card,
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Child = _grid,
        };
        // A hairline is drawn to the strip's height, which is known only after layout.
        _grid.SizeChanged += (_, e) =>
        {
            if (e.NewSize.Height != e.PreviousSize.Height)
            {
                LayOutDividers(e.NewSize.Height);
            }
        };
    }

    public Border Card { get; }

    public void Bind(IReadOnlyList<GridCell> cells, VisualContext context)
    {
        while (_cells.Count < cells.Count)
        {
            var index = _cells.Count;
            var label = VisualPaint.Text(VisualPaint.Subtitle);
            var value = VisualPaint.Text(VisualPaint.Value);
            var icon = new RowIconView(label, FlashTokens.Space.Xs, FlashTokens.Icon.Semantic.TelemetrySize);
            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
            stack.Children.Add(icon.Root);
            stack.Children.Add(value);
            var cell = new Border
            {
                Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
                BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
                Child = stack,
                IsTabStop = false,
                AllowFocusOnInteraction = false,
            };
            cell.Tapped += (_, e) =>
            {
                if (index < _rows.Count && _rows[index] >= 0)
                {
                    e.Handled = true;
                    _onPick(_rows[index]);
                }
            };
            // Hairlines only separate cells; the card's own border closes the strip at both ends.
            var divider = new Polyline
            {
                Style = VisualPaint.Lines[0],
                StrokeThickness = FlashTokens.Launcher.DividerWidth,
                HorizontalAlignment = HorizontalAlignment.Left,
                IsHitTestVisible = false,
            };
            _grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            Grid.SetColumn(cell, index);
            Grid.SetColumn(divider, index);
            _grid.Children.Add(cell);
            _grid.Children.Add(divider);
            _cells.Add((cell, label, value, divider, icon));
            LayOutDividers(_grid.ActualHeight);
        }
        _rows.Clear();
        var theme = context.Theme;
        uint? hairline = theme.HighContrast ? null : VisualPalette.Of(FlashTokens.Color.Stroke.Divider, theme.Dark);
        for (var i = 0; i < _cells.Count; i++)
        {
            var (cell, label, value, divider, icon) = _cells[i];
            VisualPaint.Paint(divider, Shape.StrokeProperty, hairline);
            var shown = i < cells.Count;
            cell.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
            divider.Visibility = shown && i > 0 ? Visibility.Visible : Visibility.Collapsed;
            _grid.ColumnDefinitions[i].Width = new GridLength(shown ? 1 : 0, GridUnitType.Star);
            if (!shown)
            {
                continue;
            }
            var data = cells[i];
            _rows.Add(data.Row);
            var metric = context.MetricOf(data.Row);
            label.Text = VisualGeometry.TelemetryLabel(data.Title);
            value.Text = metric?.Value ?? data.Title;
            icon.Bind(VisualIcons.ForCardHeader(context.RichUi, data.Row, theme), data.Row == context.Selection);
            AutomationProperties.SetName(cell, PluginMetrics.AutomationName(label.Text, metric));
            SetSelected(i, data.Row == context.Selection);
        }
    }

    public void SetSelected(int index, bool selected)
    {
        if (index < 0 || index >= _cells.Count)
        {
            return;
        }
        var (cell, label, value, _, icon) = _cells[index];
        icon.SetSelected(selected);
        if (selected)
        {
            cell.Style = VisualPaint.CardSelected;
        }
        else
        {
            cell.ClearValue(FrameworkElement.StyleProperty);
        }
        label.Style = selected ? VisualPaint.SubtitleSelected : VisualPaint.Subtitle;
        value.Style = selected ? VisualPaint.ValueSelected : VisualPaint.Value;
    }

    public void Unbind() => _rows.Clear();

    private void LayOutDividers(double height)
    {
        var inset = FlashTokens.Space.S;
        foreach (var (_, _, _, divider, _) in _cells)
        {
            divider.Points = VisualPaint.PointsOf(((double X, double Y)[])[(0, inset), (0, Math.Max(height - inset, inset))]);
        }
    }
}

/// <summary>A row with a range bar: its title, its accessory, and the bar.</summary>
internal sealed class RangeRowView
{
    private readonly CardLabel _label = new();
    private readonly TextBlock _accessory = VisualPaint.Text(VisualPaint.Subtitle);
    private readonly RangeView _range = new();

    // Every range row keeps the icon's width, with or without one, so their bars start in one line.
    private readonly RowIconView _icon = new(FlashTokens.Icon.Semantic.RangeSize, shouldKeepSlot: true);

    public RangeRowView(Action<int> onPick)
    {
        var grid = new Grid { ColumnSpacing = FlashTokens.Space.S };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Agenda.TimeWidth) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _label.Title.VerticalAlignment = _accessory.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(_icon.Root, 1);
        Grid.SetColumn(_accessory, 2);
        Grid.SetColumn(_range.Root, 3);
        grid.Children.Add(_label.Title);
        grid.Children.Add(_icon.Root);
        grid.Children.Add(_accessory);
        grid.Children.Add(_range.Root);
        Card = new Border
        {
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
            Child = grid,
            IsTabStop = false,
            AllowFocusOnInteraction = false,
        };
        Card.Tapped += (_, e) =>
        {
            if (Row >= 0)
            {
                e.Handled = true;
                onPick(Row);
            }
        };
    }

    public Border Card { get; }

    public int Row { get; private set; } = -1;

    public void Bind(GridCell cell, PluginRangeBar range, VisualContext context)
    {
        Row = cell.Row;
        _label.Bind(cell);
        _accessory.Text = cell.Accessory;
        _accessory.Visibility = cell.Accessory.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        _range.Bind(range, context.Theme);
        _icon.Bind(VisualIcons.ForRange(context.RichUi, cell.Row, context.Theme), cell.Row == context.Selection);
        SetSelected(cell.Row == context.Selection);
        AutomationProperties.SetName(Card, $"{cell.Title}, {VisualReadout.RangeName(range.LowLabel, range.HighLabel)}");
    }

    public void SetSelected(bool selected)
    {
        _label.SetSelected(Card, selected);
        _accessory.Style = selected ? VisualPaint.SubtitleSelected : VisualPaint.Subtitle;
        _icon.SetSelected(selected);
        _range.Texts.SetSelected(selected);
    }

    public void Unbind() => Row = -1;
}

/// <summary>A row with no metric and no visual: its title and subtitle, and a pill with its badge or accessory.</summary>
internal sealed class SecondaryRowView
{
    private readonly CardLabel _label = new();
    private readonly Border _pill;
    private readonly TextBlock _pillText = VisualPaint.Text(VisualPaint.Subtitle);
    private readonly RowIconView _icon = new(FlashTokens.Icon.Semantic.Size);
    private readonly Border _iconBox;

    public SecondaryRowView(Action<int> onPick)
    {
        var text = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(_label.Title);
        text.Children.Add(_label.Subtitle);
        // The icon box is filled with the row's badge tone like its pill; a margin, not column spacing, so a
        // row with no icon starts its title at the edge.
        _iconBox = new Border
        {
            Width = FlashTokens.RichUi.SecondaryIconBoxSize,
            Height = FlashTokens.RichUi.SecondaryIconBoxSize,
            CornerRadius = new CornerRadius(FlashTokens.RichUi.SecondaryIconBoxRadius),
            Margin = new Thickness(0, 0, FlashTokens.Space.M, 0),
            VerticalAlignment = VerticalAlignment.Center,
            Child = _icon.Root,
        };
        _icon.Root.VerticalAlignment = VerticalAlignment.Center;
        var lead = new Grid();
        lead.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        lead.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(text, 1);
        lead.Children.Add(_iconBox);
        lead.Children.Add(text);
        _pill = new Border
        {
            CornerRadius = new CornerRadius(FlashTokens.RichUi.BadgeRadius),
            Padding = new Thickness(FlashTokens.RichUi.BadgePaddingH, 0, FlashTokens.RichUi.BadgePaddingH, 0),
            MinHeight = FlashTokens.RichUi.BadgeHeight,
            VerticalAlignment = VerticalAlignment.Center,
            Child = _pillText,
        };
        _pillText.VerticalAlignment = VerticalAlignment.Center;
        var grid = new Grid { ColumnSpacing = FlashTokens.Space.M };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(_pill, 1);
        grid.Children.Add(lead);
        grid.Children.Add(_pill);
        Card = new Border
        {
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
            MinHeight = FlashTokens.Launcher.RowHeightTwoLine,
            Child = grid,
            IsTabStop = false,
            AllowFocusOnInteraction = false,
        };
        Card.Tapped += (_, e) =>
        {
            if (Row >= 0)
            {
                e.Handled = true;
                onPick(Row);
            }
        };
    }

    public Border Card { get; }

    public int Row { get; private set; } = -1;

    public void Bind(GridCell cell, VisualContext context)
    {
        Row = cell.Row;
        _label.Bind(cell);
        var (text, tone) = VisualGeometry.Pill(context.RichUi.BadgesByRow.GetValueOrDefault(cell.Row), cell.Accessory);
        _pill.Visibility = text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        _pillText.Text = text;
        var theme = context.Theme;
        var (fill, label) = VisualPalette.Badge(tone);
        VisualPaint.Paint(_pill, Border.BackgroundProperty, theme.HighContrast ? null : VisualPalette.Of(fill, theme.Dark));
        VisualPaint.Paint(_pillText, TextBlock.ForegroundProperty, theme.HighContrast ? null : VisualPalette.Of(label, theme.Dark));
        var icon = VisualIcons.ForSecondary(context.RichUi, cell.Row, theme);
        _iconBox.Visibility = icon is null ? Visibility.Collapsed : Visibility.Visible;
        VisualPaint.Paint(_iconBox, Border.BackgroundProperty, theme.HighContrast ? null : VisualPalette.Of(fill, theme.Dark));
        _icon.Bind(icon, cell.Row == context.Selection);
        SetSelected(cell.Row == context.Selection);
        AutomationProperties.SetName(Card, string.Join(", ", new[] { cell.Title, cell.Subtitle, text }.Where(s => s.Length > 0)));
    }

    // Outside high contrast the pill and the icon box keep their badge colours; in it both are clear on the
    // selection fill.
    public void SetSelected(bool selected)
    {
        _label.SetSelected(Card, selected);
        _pillText.Style = selected ? VisualPaint.SubtitleSelected : VisualPaint.Subtitle;
        _icon.SetSelected(selected);
    }

    public void Unbind() => Row = -1;
}

/// <summary>The block's live progress bar over the dashboard, with its label.</summary>
internal sealed class ProgressLineView
{
    private readonly TextBlock _label = VisualPaint.Text(VisualPaint.Subtitle);
    private readonly ProgressBar _bar = new() { Minimum = 0, Maximum = PluginMetrics.Scale, IsTabStop = false };

    public ProgressLineView()
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
        stack.Children.Add(_label);
        stack.Children.Add(_bar);
        Root = stack;
    }

    public FrameworkElement Root { get; }

    public void Bind(PluginProgress? progress, VisualTheme theme)
    {
        if (progress is null)
        {
            Root.Visibility = Visibility.Collapsed;
            return;
        }
        Root.Visibility = Visibility.Visible;
        _label.Text = progress.Label;
        _label.Visibility = progress.Label.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        _bar.Value = progress.Permille;
        _bar.Style = VisualPaint.Bars[VisualPaint.ToneIndex(progress.Tone)];
        VisualPaint.Paint(_bar, Control.ForegroundProperty, theme.HighContrast
            ? null
            : VisualPalette.Ramp(progress.Tone, progress.Permille / 1000.0, theme.Dark));
        AutomationProperties.SetName(_bar, VisualReadout.ProgressName(progress));
    }
}

/// <summary>
/// The parts of a recycled line that draw a visual dashboard's own line kinds. Each kind's part is made the
/// first time a line shows that kind and kept; a bind shows one part and collapses the others.
/// </summary>
internal sealed class VisualLineView
{
    private readonly Action<int> _onPick;
    private readonly Grid _root = new();
    private ProgressLineView? _progress;
    private Grid? _band;
    private readonly List<PlacedSlot> _slots = [];
    private TelemetryView? _telemetry;
    private VisualCardView? _visual;
    private RangeRowView? _range;
    private SecondaryRowView? _secondary;
    private GridLineKind _kind;
    private int _count;

    public VisualLineView(Action<int> onPick) => _onPick = onPick;

    public FrameworkElement Root => _root;

    public bool Active { get; private set; }

    /// <summary>Binds <paramref name="line"/>; a hero line with a visual binds as a visual card.</summary>
    public void Bind(GridLine line, GridGeometry geometry, VisualContext context)
    {
        Active = true;
        _root.Visibility = Visibility.Visible;
        _kind = line.IsHero ? GridLineKind.Visual : line.Kind;
        _count = line.Count;
        Show(_kind);
        switch (_kind)
        {
            case GridLineKind.Progress:
                _progress!.Bind(context.Visuals.Progress, context.Theme);
                break;
            case GridLineKind.Band:
                BindBand(line, geometry, context);
                break;
            case GridLineKind.Telemetry:
                _telemetry!.Bind((GridCell[])[.. Enumerable.Range(line.FirstRow, line.Count).Select(p => context.Cells[geometry.RowAt(p)])], context);
                break;
            case GridLineKind.Visual:
                _visual!.Bind(context.Cells[geometry.RowAt(line.FirstRow)], context);
                break;
            case GridLineKind.Range:
                {
                    var cell = context.Cells[geometry.RowAt(line.FirstRow)];
                    _range!.Bind(cell, context.Visuals.RangesByRow[cell.Row], context);
                    break;
                }
            case GridLineKind.Secondary:
                _secondary!.Bind(context.Cells[geometry.RowAt(line.FirstRow)], context);
                break;
            default:
                break;
        }
    }

    public void SetSelected(int column, bool selected)
    {
        switch (_kind)
        {
            case GridLineKind.Band when column < _slots.Count:
                _slots[column].SetSelected(selected);
                break;
            case GridLineKind.Telemetry:
                _telemetry?.SetSelected(column, selected);
                break;
            case GridLineKind.Visual:
                _visual?.SetSelected(selected);
                break;
            case GridLineKind.Range:
                _range?.SetSelected(selected);
                break;
            case GridLineKind.Secondary:
                _secondary?.SetSelected(selected);
                break;
            default:
                break;
        }
    }

    /// <summary>The countdowns this line shows, running or done.</summary>
    public IEnumerable<PluginCountdown> Countdowns
    {
        get
        {
            foreach (var card in Cards())
            {
                if (card.Countdown is { } countdown)
                {
                    yield return countdown;
                }
            }
        }
    }

    /// <summary>Moves the countdowns shown here on to <paramref name="nowEpochMs"/>.</summary>
    public void Tick(long nowEpochMs)
    {
        foreach (var card in Cards())
        {
            card.Tick(nowEpochMs);
        }
    }

    private IEnumerable<VisualCardView> Cards()
    {
        if (!Active)
        {
            yield break;
        }
        if (_kind == GridLineKind.Visual && _visual is not null)
        {
            yield return _visual;
        }
        else if (_kind == GridLineKind.Band)
        {
            for (var i = 0; i < _count && i < _slots.Count; i++)
            {
                if (_slots[i].Visual is { } card)
                {
                    yield return card;
                }
            }
        }
    }

    public void ImageResolved(string imageRef, Func<string, ImageSource?> resolve)
    {
        if (!Active)
        {
            return;
        }
        if (_kind == GridLineKind.Visual)
        {
            _visual?.ImageResolved(imageRef, resolve);
        }
        else if (_kind == GridLineKind.Band)
        {
            foreach (var slot in _slots)
            {
                slot.Visual?.ImageResolved(imageRef, resolve);
            }
        }
    }

    public void Unbind()
    {
        Active = false;
        _root.Visibility = Visibility.Collapsed;
        foreach (var slot in _slots)
        {
            slot.Unbind();
        }
        _telemetry?.Unbind();
        _visual?.Unbind();
        _range?.Unbind();
        _secondary?.Unbind();
    }

    private void BindBand(GridLine line, GridGeometry geometry, VisualContext context)
    {
        var band = _band!;
        if (band.ColumnDefinitions.Count != geometry.Columns)
        {
            band.ColumnDefinitions.Clear();
            for (var c = 0; c < geometry.Columns; c++)
            {
                band.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            }
        }
        while (_slots.Count < line.Count)
        {
            _slots.Add(new PlacedSlot(_onPick));
        }
        var elements = new List<FrameworkElement>(line.Count);
        for (var i = 0; i < _slots.Count; i++)
        {
            if (i >= line.Count)
            {
                _slots[i].Unbind();
                continue;
            }
            var span = geometry.SpanAt(line.FirstRow + i);
            var element = _slots[i].Bind(context.Cells[geometry.RowAt(line.FirstRow + i)], context);
            Grid.SetColumn(element, span.Column);
            Grid.SetColumnSpan(element, span.Width);
            // A card a plugin made taller asks for that many two-line rows and the gaps between them.
            element.MinHeight = (span.Height * FlashTokens.Launcher.RowHeightTwoLine) + ((span.Height - 1) * FlashTokens.Grid.Gap);
            element.VerticalAlignment = VerticalAlignment.Stretch;
            elements.Add(element);
        }
        // A live update keeps the same cards in place; only a band whose cards changed is filled again, and
        // then with this line's cards alone, so a recycled band never shows an old one.
        if (!band.Children.SequenceEqual<UIElement>(elements))
        {
            band.Children.Clear();
            foreach (var element in elements)
            {
                band.Children.Add(element);
            }
        }
    }

    private void Show(GridLineKind kind)
    {
        switch (kind)
        {
            case GridLineKind.Progress when _progress is null:
                _progress = new ProgressLineView();
                _root.Children.Add(_progress.Root);
                break;
            case GridLineKind.Band when _band is null:
                _band = new Grid { ColumnSpacing = FlashTokens.Grid.Gap };
                _root.Children.Add(_band);
                break;
            case GridLineKind.Telemetry when _telemetry is null:
                _telemetry = new TelemetryView(_onPick);
                _root.Children.Add(_telemetry.Card);
                break;
            case GridLineKind.Visual when _visual is null:
                _visual = new VisualCardView(_onPick);
                _root.Children.Add(_visual.Card);
                break;
            case GridLineKind.Range when _range is null:
                _range = new RangeRowView(_onPick);
                _root.Children.Add(_range.Card);
                break;
            case GridLineKind.Secondary when _secondary is null:
                _secondary = new SecondaryRowView(_onPick);
                _root.Children.Add(_secondary.Card);
                break;
            default:
                break;
        }
        Toggle(_progress?.Root, kind == GridLineKind.Progress);
        Toggle(_band, kind == GridLineKind.Band);
        Toggle(_telemetry?.Card, kind == GridLineKind.Telemetry);
        Toggle(_visual?.Card, kind == GridLineKind.Visual);
        Toggle(_range?.Card, kind == GridLineKind.Range);
        Toggle(_secondary?.Card, kind == GridLineKind.Secondary);
        // A part out of sight drops its row, so a countdown or an image it held no longer updates.
        if (kind != GridLineKind.Band)
        {
            foreach (var slot in _slots)
            {
                slot.Unbind();
            }
        }
        if (kind != GridLineKind.Telemetry)
        {
            _telemetry?.Unbind();
        }
        if (kind != GridLineKind.Visual)
        {
            _visual?.Unbind();
        }
        if (kind != GridLineKind.Range)
        {
            _range?.Unbind();
        }
        if (kind != GridLineKind.Secondary)
        {
            _secondary?.Unbind();
        }
    }

    private static void Toggle(FrameworkElement? part, bool shown)
    {
        if (part is not null)
        {
            part.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        }
    }
}
