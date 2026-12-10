using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;

namespace Flash.App.Launcher;

/// <summary>
/// A metric's value, progress bar and sparkline, shared by the dashboard cards and the hero. Binding again
/// only changes the parts' text, value, style and points, so a live refresh never rebuilds them.
/// </summary>
internal sealed class MetricParts
{
    private static readonly Style _valueSelected = SettingsUi.StyleOf("PluginMetricValueSelectedStyle");
    private static readonly Style[] _values = StylesOf("PluginMetricValue");
    private static readonly Style[] _bars = StylesOf("PluginMetricBar");
    private static readonly Style[] _lines = StylesOf("PluginMetricLine");

    private IReadOnlyList<int> _points = [];
    private PluginMetric? _metric;

    public MetricParts()
    {
        Line = new Polyline { IsHitTestVisible = false };
        LineBox = new Border { Height = FlashTokens.Grid.TitleHeight, Child = Line };
        // The points follow the card's width, so a resized panel redraws the line at its new scale.
        LineBox.SizeChanged += (_, e) =>
        {
            if (e.NewSize.Width != e.PreviousSize.Width)
            {
                LayOutLine();
            }
        };
        Bar = new ProgressBar { Minimum = 0, Maximum = PluginMetrics.Scale, IsTabStop = false };
        AutomationProperties.SetAccessibilityView(Bar, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        AutomationProperties.SetAccessibilityView(LineBox, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
    }

    public TextBlock Value { get; } = new() { MaxLines = 1 };

    public ProgressBar Bar { get; }

    public Border LineBox { get; }

    public Polyline Line { get; }

    public void Bind(PluginMetric? metric, bool selected)
    {
        _metric = metric;
        if (metric is null)
        {
            Value.Visibility = Bar.Visibility = LineBox.Visibility = Visibility.Collapsed;
            Value.Text = "";
            _points = [];
            Line.Points = new PointCollection();
            return;
        }
        var tone = (int)metric.Tone;
        Value.Text = metric.Value;
        Value.Visibility = Visibility.Visible;
        SetSelected(selected);
        Bar.Visibility = metric.ProgressPermille is null ? Visibility.Collapsed : Visibility.Visible;
        Bar.Value = metric.ProgressPermille ?? 0;
        Bar.Style = _bars[tone];
        Line.Style = _lines[tone];
        LineBox.Visibility = metric.Sparkline.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        if (!ReferenceEquals(_points, metric.Sparkline))
        {
            _points = metric.Sparkline;
            LayOutLine();
        }
    }

    public void SetSelected(bool selected)
    {
        if (_metric is { } metric)
        {
            Value.Style = selected ? _valueSelected : _values[(int)metric.Tone];
        }
    }

    // A new collection per layout: the shape is told its points changed by the property, not by watching
    // the collection.
    private void LayOutLine()
    {
        var points = new PointCollection();
        foreach (var (x, y) in SparklinePoints.Layout(_points, LineBox.ActualWidth, LineBox.Height))
        {
            points.Add(new Point(x, y));
        }
        Line.Points = points;
    }

    private static Style[] StylesOf(string prefix) =>
        [.. Enum.GetNames<MetricTone>().Select(tone => SettingsUi.StyleOf($"{prefix}{tone}Style"))];
}

/// <summary>One KPI card of a dashboard: its label, value, subtitle, bar and line.</summary>
internal sealed class MetricCardView
{
    private readonly CardLabel _label = new();
    private readonly MetricParts _metric = new();
    private readonly RowIconView _icon;

    public MetricCardView(Action<int> onPick)
    {
        _icon = new RowIconView(_label.Title, FlashTokens.Space.Xs);
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
        stack.Children.Add(_icon.Root);
        stack.Children.Add(_metric.Value);
        stack.Children.Add(_label.Subtitle);
        stack.Children.Add(_metric.Bar);
        stack.Children.Add(_metric.LineBox);
        Card = new Border
        {
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Padding = new Thickness(FlashTokens.Space.S),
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

    public void Bind(GridCell cell, PluginMetric? metric, RowIcon? icon, bool selected)
    {
        Row = cell.Row;
        Card.Visibility = Visibility.Visible;
        _label.Bind(cell);
        _icon.Bind(icon, selected);
        _metric.Bind(metric, selected);
        SetSelected(selected);
        AutomationProperties.SetName(Card, PluginMetrics.AutomationName(cell.Title, metric));
    }

    public void Unbind()
    {
        Row = -1;
        _metric.Bind(null, false);
        Card.Visibility = Visibility.Collapsed;
    }

    public void SetSelected(bool selected)
    {
        _label.SetSelected(Card, selected);
        _metric.SetSelected(selected);
        _icon.SetSelected(selected);
    }
}

/// <summary>What the hero shows for its row.</summary>
/// <param name="Cell">The row's title and subtitle.</param>
/// <param name="Metric">Its value, bar and line, or null.</param>
/// <param name="Symbol">The row kind's symbol, or null.</param>
/// <param name="Icon">The plugin's icon for the row, or null.</param>
/// <param name="Selected">Whether the hero holds the selection.</param>
internal sealed record HeroBinding(GridCell Cell, PluginMetric? Metric, Symbol? Symbol, RowIcon? Icon, bool Selected);

/// <summary>
/// The hero banner over a dashboard, list or agenda: the featured row's symbol, label and subtitle, its
/// value large, and its bar and line across the banner. It is one selectable stop, drawn once.
/// </summary>
internal sealed class HeroView
{
    private readonly CardLabel _label = new();
    private readonly SymbolIcon _symbol = new();
    private readonly Viewbox _symbolBox;
    private readonly MetricParts _metric = new();
    private readonly RowIconView _icon;
    private Action<int> _onPick = _ => { };

    public HeroView()
    {
        _symbolBox = new Viewbox
        {
            Width = FlashTokens.Launcher.RowIconSize,
            Height = FlashTokens.Launcher.RowIconSize,
            VerticalAlignment = VerticalAlignment.Center,
            Child = _symbol,
            Margin = new Thickness(0, 0, FlashTokens.Space.M, 0),
        };
        _icon = new RowIconView(_label.Title, FlashTokens.Icon.Semantic.HeroGap);
        var label = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        label.Children.Add(_icon.Root);
        label.Children.Add(_label.Subtitle);
        _metric.Value.FontSize = FlashTokens.Font.Size.Heading1;
        _metric.Value.VerticalAlignment = VerticalAlignment.Center;
        _metric.Value.Margin = new Thickness(FlashTokens.Space.M, 0, 0, 0);
        // Gaps as margins, not column spacing: a hidden symbol or value then leaves no gap, so the title lines
        // up with the bar and line below it.
        var grid = new Grid { RowSpacing = FlashTokens.Space.Xs };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Place(grid, _symbolBox, 0, 0);
        Place(grid, label, 0, 1);
        Place(grid, _metric.Value, 0, 2);
        Place(grid, _metric.Bar, 1, 0, span: 3);
        Place(grid, _metric.LineBox, 2, 0, span: 3);
        Card = new Border
        {
            Height = PluginHero.Height,
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Padding = new Thickness(FlashTokens.Space.M),
            Child = grid,
            IsTabStop = false,
            AllowFocusOnInteraction = false,
        };
        AutomationProperties.SetAutomationId(Card, "flash.plugin.hero");
        // A tap selects and opens like Enter; the banner never takes focus, so typing goes on in the field.
        Card.Tapped += (_, e) =>
        {
            if (Row >= 0)
            {
                e.Handled = true;
                _onPick(Row);
            }
        };
        SetSelected(false);
    }

    public Border Card { get; }

    public int Row { get; private set; } = -1;

    /// <summary>The symbol a row draws when it has no icon file, as the list draws it.</summary>
    public static Symbol? SymbolOf(ResultRecord record) =>
        RowGlyphs.For(record.Kind, record.IconKey) is { } name ? SymbolNames.Of(name) : null;

    /// <summary>
    /// Binds the hero. The plugin's own icon, small beside the title as the Mac app draws it, takes the place of
    /// the row's kind symbol; two icons for one row would compete.
    /// </summary>
    public void Bind(HeroBinding binding, Action<int> onPick)
    {
        _onPick = onPick;
        Row = binding.Cell.Row;
        Card.Visibility = Visibility.Visible;
        _label.Bind(binding.Cell);
        _icon.Bind(binding.Icon, binding.Selected);
        _symbolBox.Visibility = binding.Symbol is null || _icon.Shown ? Visibility.Collapsed : Visibility.Visible;
        if (binding.Symbol is { } glyph)
        {
            _symbol.Symbol = glyph;
        }
        _metric.Bind(binding.Metric, binding.Selected);
        SetSelected(binding.Selected);
        AutomationProperties.SetName(Card, PluginMetrics.AutomationName(binding.Cell.Title, binding.Metric));
    }

    public void Unbind()
    {
        Row = -1;
        _metric.Bind(null, false);
        Card.Visibility = Visibility.Collapsed;
    }

    public void SetSelected(bool selected)
    {
        _label.SetSelected(Card, selected);
        _metric.SetSelected(selected);
        _icon.SetSelected(selected);
    }

    private static void Place(Grid grid, FrameworkElement element, int row, int column, int span = 1)
    {
        Grid.SetRow(element, row);
        Grid.SetColumn(element, column);
        Grid.SetColumnSpan(element, span);
        grid.Children.Add(element);
    }
}

/// <summary>A card's label and subtitle, and the card and text styles for its selection state.</summary>
internal sealed class CardLabel
{
    private static readonly Style _cardStyle = SettingsUi.StyleOf("PluginGridCardStyle");
    private static readonly Style _cardSelectedStyle = SettingsUi.StyleOf("PluginGridCardSelectedStyle");
    private static readonly Style _titleStyle = SettingsUi.StyleOf("PluginGridTitleStyle");
    private static readonly Style _titleSelectedStyle = SettingsUi.StyleOf("PluginGridTitleSelectedStyle");
    private static readonly Style _subtitleStyle = SettingsUi.StyleOf("PluginGridSubtitleStyle");
    private static readonly Style _subtitleSelectedStyle = SettingsUi.StyleOf("PluginGridSubtitleSelectedStyle");

    public TextBlock Title { get; } = new() { MaxLines = 1 };

    public TextBlock Subtitle { get; } = new() { MaxLines = 1 };

    public void Bind(GridCell cell)
    {
        Title.Text = cell.Title;
        Subtitle.Text = cell.Subtitle;
        Subtitle.Visibility = cell.Subtitle.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    }

    public void SetSelected(Border card, bool selected)
    {
        card.Style = selected ? _cardSelectedStyle : _cardStyle;
        Title.Style = selected ? _titleSelectedStyle : _titleStyle;
        Subtitle.Style = selected ? _subtitleSelectedStyle : _subtitleStyle;
    }
}
