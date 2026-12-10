using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Shapes;

namespace Flash.App.Launcher;

/// <summary>
/// The speed test drawn as one surface in place of the dashboard's cards: the dial on the left, the four
/// readings on the right, and the test's progress along the bottom. Each part stands for a block row, so a
/// tap opens it like Enter and the selection moves over the parts; nothing takes focus from the search
/// field. The dial and each reading draw in the tone the plugin gives that reading, through the tone styles
/// the dashboard cards use, so a reading and the dial measuring it share one colour.
/// </summary>
internal sealed class SpeedTestSurfaceView
{
    private static readonly Style[] _values = [.. Enum.GetNames<MetricTone>().Select(tone => SettingsUi.StyleOf($"PluginMetricValue{tone}Style"))];
    private static readonly Style _lineSelectedStyle = SettingsUi.StyleOf("PluginMetricLineSelectedStyle");
    private static readonly Style _iconStyle = SettingsUi.StyleOf("PluginMetricIconStyle");
    private static readonly Style _iconSelectedStyle = SettingsUi.StyleOf("PluginMetricIconSelectedStyle");

    private readonly Action<int> _onPick;
    private readonly Border _dialCard;
    private readonly Grid _dialArea = new();
    private readonly Canvas _canvas = new();
    private readonly Polyline _track;
    private readonly Polyline[] _segments = new Polyline[VisualGeometry.GaugeSegments];
    private readonly Polyline[] _ticks = new Polyline[SpeedTestReading.TickLabels.Count];
    private readonly TextBlock[] _tickLabels = new TextBlock[SpeedTestReading.TickLabels.Count];
    private readonly Polyline _needle;
    private readonly RotateTransform _needleTurn = new();
    private readonly Storyboard _swing = new();
    private readonly DoubleAnimation _swingAnimation;
    private readonly NeedleTween _tween = new();
    private readonly StackPanel _readoutPanel = new() { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Top };
    private readonly TextBlock _readout;
    private readonly SymbolIcon _direction = new(Symbol.Download);
    private readonly TextBlock _readoutUnit;
    private readonly TextBlock _caption;
    private readonly TextParts _dialTexts = new();
    private readonly StatCard _download = new(Symbol.Download);
    private readonly StatCard _upload = new(Symbol.Upload);
    private readonly StatCard _ping = new(Symbol.Clock);
    private readonly StatCard _jitter = new(Symbol.Clock);
    private readonly ProgressBar _progress = new() { Minimum = 0, Maximum = PluginMetrics.Scale, IsTabStop = false };
    private SpeedTestReading? _reading;
    private VisualTheme _theme;
    private int _dialRow = -1;
    private int _selection = -1;
    private (double Cx, double Cy, double Radius) _circle;

    public SpeedTestSurfaceView(Action<int> onPick)
    {
        _onPick = onPick;
        _readout = _dialTexts.Add(VisualPaint.Value);
        _readoutUnit = _dialTexts.Add(VisualPaint.Subtitle);
        _caption = _dialTexts.Add(VisualPaint.Subtitle);
        // The readout is the surface's headline; no design value names a size above the largest heading yet.
        _readout.FontSize = FlashTokens.Font.Size.Heading1;
        _readout.HorizontalAlignment = HorizontalAlignment.Center;
        _caption.HorizontalAlignment = HorizontalAlignment.Center;

        _track = new Polyline
        {
            Style = VisualPaint.Lines[0],
            StrokeThickness = VisualPaint.BandStroke,
            StrokeStartLineCap = PenLineCap.Round,
            StrokeEndLineCap = PenLineCap.Round,
        };
        _canvas.Children.Add(_track);
        for (var i = 0; i < _segments.Length; i++)
        {
            _segments[i] = new Polyline { StrokeThickness = VisualPaint.BandStroke };
            _canvas.Children.Add(_segments[i]);
        }
        for (var i = 0; i < _ticks.Length; i++)
        {
            _ticks[i] = new Polyline { StrokeThickness = FlashTokens.Launcher.FocusRingWidth, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round };
            _canvas.Children.Add(_ticks[i]);
            _tickLabels[i] = _dialTexts.Add(VisualPaint.Subtitle);
            _tickLabels[i].Text = SpeedTestReading.TickLabels[i];
            _canvas.Children.Add(_tickLabels[i]);
        }
        // The needle is drawn pointing along the x axis and turned to its reading, so a swing animates one
        // angle on the compositor instead of rebuilding its points every frame.
        _needle = new Polyline
        {
            Style = VisualPaint.Lines[0],
            StrokeThickness = FlashTokens.Space.Xs,
            StrokeStartLineCap = PenLineCap.Round,
            StrokeEndLineCap = PenLineCap.Round,
            RenderTransform = _needleTurn,
        };
        _canvas.Children.Add(_needle);
        AutomationProperties.SetAccessibilityView(_canvas, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);

        _swingAnimation = new DoubleAnimation
        {
            Duration = new Duration(TimeSpan.FromMilliseconds(SpeedDial.SweepMs)),
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut },
        };
        Storyboard.SetTarget(_swingAnimation, _needleTurn);
        Storyboard.SetTargetProperty(_swingAnimation, nameof(RotateTransform.Angle));
        _swing.Children.Add(_swingAnimation);

        var unitRow = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center, Spacing = FlashTokens.Space.Xs };
        unitRow.Children.Add(_direction);
        unitRow.Children.Add(_readoutUnit);
        _readoutPanel.Children.Add(_readout);
        _readoutPanel.Children.Add(unitRow);
        _dialArea.Children.Add(_canvas);
        _dialArea.Children.Add(_readoutPanel);
        _dialArea.SizeChanged += (_, _) => Layout();

        var dial = new Grid { RowSpacing = FlashTokens.Space.Xs };
        dial.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        dial.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetRow(_caption, 1);
        dial.Children.Add(_dialArea);
        dial.Children.Add(_caption);
        _dialCard = Card(dial, () => _dialRow);

        var stats = new Grid { RowSpacing = FlashTokens.Grid.Gap, ColumnSpacing = FlashTokens.Grid.Gap };
        stats.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        stats.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        stats.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        stats.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Place(stats, _download, 0, 0);
        Place(stats, _upload, 0, 1);
        Place(stats, _ping, 1, 0);
        Place(stats, _jitter, 1, 1);

        var root = new Grid
        {
            RowSpacing = FlashTokens.Grid.Gap,
            ColumnSpacing = FlashTokens.Grid.Gap,
            Margin = new Thickness(FlashTokens.Launcher.ContentInset, FlashTokens.Space.S, FlashTokens.Launcher.ContentInset, FlashTokens.Space.M),
            Visibility = Visibility.Collapsed,
        };
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        root.Children.Add(_dialCard);
        Grid.SetColumn(stats, 1);
        root.Children.Add(stats);
        Grid.SetRow(_progress, 1);
        Grid.SetColumnSpan(_progress, 2);
        root.Children.Add(_progress);
        AutomationProperties.SetAutomationId(root, "flash.plugin.speedtest");
        Root = root;
    }

    /// <summary>The surface, placed over the grid's slot; collapsed until a speed test shows.</summary>
    public FrameworkElement Root { get; }

    /// <summary>
    /// Shows <paramref name="reading"/>, its dial on block row <paramref name="dialRow"/>, with
    /// <paramref name="selection"/> selected. With <paramref name="animate"/> the needle swings from where
    /// it is to the new reading; otherwise, and on the first bind, it is put there at once.
    /// </summary>
    public void Bind(SpeedTestReading reading, int dialRow, int selection, VisualTheme theme, bool animate)
    {
        _reading = reading;
        _theme = theme;
        _dialRow = dialRow;
        _download.Bind(reading.Download);
        _upload.Bind(reading.Upload);
        _ping.Bind(reading.Ping);
        _jitter.Bind(reading.Jitter);

        _readout.Text = reading.Readout;
        _readoutUnit.Text = reading.ReadoutUnit;
        _direction.Symbol = reading.IsUpload ? Symbol.Upload : Symbol.Download;
        _caption.Text = reading.Caption;
        _caption.Visibility = reading.Caption.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        AutomationProperties.SetName(_dialCard, reading.DialName());

        if (reading.Progress is { } progress)
        {
            _progress.Visibility = Visibility.Visible;
            _progress.Value = progress.Permille;
            _progress.Style = VisualPaint.Bars[VisualPaint.ToneIndex(progress.Tone)];
            AutomationProperties.SetName(_progress, VisualReadout.ProgressName(progress));
        }
        else
        {
            _progress.Visibility = Visibility.Collapsed;
        }

        TurnNeedle(reading.NeedleDegrees, animate);
        Select(selection);
    }

    /// <summary>Moves the selection highlight to the part showing <paramref name="row"/>.</summary>
    public void Select(int row)
    {
        _selection = row;
        var dialSelected = DialSelected;
        _dialCard.Style = dialSelected ? VisualPaint.CardSelected : VisualPaint.Card;
        _dialTexts.SetSelected(dialSelected);
        // The arrow keeps the lit arc's tone when the dial is selected too, as the arc does.
        PaintIcon(_direction, _reading?.Tone ?? MetricTone.Neutral, dialSelected, toned: true, _theme);
        PaintDial();
        foreach (var card in new[] { _download, _upload, _ping, _jitter })
        {
            card.SetSelected(card.Row >= 0 && card.Row == row, _theme);
        }
    }

    /// <summary>
    /// Paints the reading shown again in <paramref name="theme"/>, leaving a swing in flight alone when
    /// <paramref name="animate"/>; otherwise the needle is put on its reading.
    /// </summary>
    public void Repaint(VisualTheme theme, bool animate)
    {
        if (_reading is { } reading)
        {
            Bind(reading, _dialRow, _selection, theme, animate);
        }
    }

    private bool DialSelected => _selection == _dialRow && _dialRow >= 0;

    // An icon takes a style for its resting or selected colours, which re-resolve on a theme or contrast
    // switch; a reading's tone is painted over it from the tokens, and painted again on every repaint.
    // High contrast and a neutral tone keep the style's colour, as does a selected card unless the icon
    // stays <paramref name="toned"/> there.
    private static void PaintIcon(SymbolIcon icon, MetricTone tone, bool selected, bool toned, VisualTheme theme)
    {
        icon.Style = selected && (theme.HighContrast || !toned) ? _iconSelectedStyle : _iconStyle;
        var plain = theme.HighContrast || tone == MetricTone.Neutral || (selected && !toned);
        VisualPaint.Paint(icon, IconElement.ForegroundProperty, plain
            ? null
            : VisualPalette.Of(VisualPalette.Badge((uint)tone).Label, theme.Dark));
    }

    /// <summary>Ends a swing at its reading, so a hidden panel shows the needle where it belongs.</summary>
    public void Settle()
    {
        if (_tween.Placed)
        {
            TurnNeedle(_tween.To, animate: false);
        }
    }

    /// <summary>Drops the reading shown; the next bind places the needle without a swing.</summary>
    public void Reset()
    {
        _swing.Stop();
        _tween.Clear();
        _reading = null;
        _dialRow = _selection = -1;
    }

    // A reading that lands mid-swing starts the next swing where the tween says the needle is, with the same
    // easing the tween mirrors. The base value is set to the target first: stopping a swing reverts to it, so
    // the needle is never left between readings.
    private void TurnNeedle(double degrees, bool animate)
    {
        if (!animate || !_tween.Placed)
        {
            _swing.Stop();
            _tween.Snap(degrees);
            _needleTurn.Angle = degrees;
            return;
        }
        if (degrees == _tween.To)
        {
            return;
        }
        var from = _tween.Retarget(degrees, Environment.TickCount64);
        _swing.Stop();
        _needleTurn.Angle = degrees;
        _swingAnimation.From = from;
        _swingAnimation.To = degrees;
        _swing.Begin();
    }

    // Shapes follow the area's size; the colours and the lit part follow the reading.
    private void Layout()
    {
        var width = _dialArea.ActualWidth;
        var height = _dialArea.ActualHeight;
        var stroke = VisualPaint.BandStroke;
        var (cx, cy, r) = _circle = SpeedDial.Fit(width, height, stroke);
        var start = VisualGeometry.GaugeStartDegrees;
        _track.Points = VisualPaint.PointsOf(VisualGeometry.Arc(cx, cy, r, start, start + VisualGeometry.GaugeSweepDegrees));
        ShapeLit();
        // Ticks sit just inside the band, their labels inside the ticks.
        var tickOuter = r - (stroke / 2) - FlashTokens.Space.Xs;
        var tickInner = tickOuter - FlashTokens.Space.S;
        var labelRadius = tickInner - FlashTokens.Space.M;
        for (var i = 0; i < _ticks.Length; i++)
        {
            var angle = SpeedTestReading.TickDegrees(i);
            _ticks[i].Points = VisualPaint.PointsOf(
                ((double X, double Y)[])[VisualGeometry.OnCircle(cx, cy, tickOuter, angle), VisualGeometry.OnCircle(cx, cy, tickInner, angle)]);
            var label = _tickLabels[i];
            label.Measure(new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity));
            var (x, y) = VisualGeometry.OnCircle(cx, cy, labelRadius, angle);
            Canvas.SetLeft(label, x - (label.DesiredSize.Width / 2));
            Canvas.SetTop(label, y - (label.DesiredSize.Height / 2));
        }
        // The needle stops short of the tick labels so the one it points at stays readable.
        _needle.Points = VisualPaint.PointsOf(((double X, double Y)[])[(cx, cy), (cx + Math.Max(labelRadius - FlashTokens.Space.M, 0), cy)]);
        _needleTurn.CenterX = cx;
        _needleTurn.CenterY = cy;
        // The readout sits under the needle's pivot, between the arc's two ends.
        _readoutPanel.Margin = new Thickness(0, cy + FlashTokens.Space.S, 0, 0);
    }

    private void PaintDial()
    {
        if (_reading is not { } reading)
        {
            return;
        }
        var theme = _theme;
        // Every line style draws in the same system colour under high contrast, where a track would look lit.
        _track.Visibility = theme.HighContrast ? Visibility.Collapsed : Visibility.Visible;
        VisualPaint.Paint(_track, Shape.StrokeProperty, theme.HighContrast ? null : VisualPalette.Of(FlashTokens.Color.Stroke.Control, theme.Dark));
        // The lit parts draw in their tone's line style alone, the brush its card's figure uses, so the dial
        // and the card share one colour in every theme. Under high contrast a selected dial sits on the
        // selection fill, where only the on-selection colour reads.
        var onSelection = theme.HighContrast && DialSelected;
        var style = onSelection ? _lineSelectedStyle : VisualPaint.Lines[(int)reading.Tone];
        foreach (var segment in _segments)
        {
            segment.Style = style;
            segment.ClearValue(Shape.StrokeProperty);
        }
        ShapeLit();
        for (var i = 0; i < _ticks.Length; i++)
        {
            var reached = SpeedTestReading.TickReached(i, reading.Permille);
            var tick = _ticks[i];
            tick.Style = reached ? style : VisualPaint.Lines[0];
            tick.Visibility = reached || !theme.HighContrast ? Visibility.Visible : Visibility.Collapsed;
            VisualPaint.Paint(tick, Shape.StrokeProperty, reached || theme.HighContrast
                ? null
                : VisualPalette.Of(FlashTokens.Color.Stroke.Control, theme.Dark));
        }
        _needle.Style = onSelection ? _lineSelectedStyle : VisualPaint.Lines[0];
        VisualPaint.Paint(_needle, Shape.StrokeProperty, theme.HighContrast ? null : VisualPalette.Of(FlashTokens.Color.Text.Primary, theme.Dark));
    }

    // The lit arc ends where the needle points: the segment the reading ends in is drawn only up to it.
    private void ShapeLit()
    {
        var permille = _reading?.Permille ?? 0;
        var (cx, cy, r) = _circle;
        for (var i = 0; i < _segments.Length; i++)
        {
            var segment = _segments[i];
            if (r > 0 && SpeedDial.LitSpan(i, permille) is { } span)
            {
                segment.Points = VisualPaint.PointsOf(VisualGeometry.Arc(cx, cy, r, span.From, span.To));
                segment.Visibility = Visibility.Visible;
            }
            else
            {
                segment.Visibility = Visibility.Collapsed;
            }
        }
    }

    private Border Card(UIElement child, Func<int> rowOf)
    {
        var card = new Border
        {
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Padding = new Thickness(FlashTokens.Space.M),
            Child = child,
            Style = VisualPaint.Card,
            IsTabStop = false,
            AllowFocusOnInteraction = false,
        };
        // A tap selects and opens like Enter; the card never takes focus, so typing goes on in the field.
        card.Tapped += (_, e) =>
        {
            if (rowOf() is >= 0 and var row)
            {
                e.Handled = true;
                _onPick(row);
            }
        };
        return card;
    }

    private void Place(Grid grid, StatCard stat, int row, int column)
    {
        var card = Card(stat.Content, () => stat.Row);
        stat.Card = card;
        Grid.SetRow(card, row);
        Grid.SetColumn(card, column);
        grid.Children.Add(card);
    }

    /// <summary>One reading's card: its icon and label, then its number large and its unit beside it.</summary>
    private sealed class StatCard
    {
        private readonly SymbolIcon _icon;
        private readonly TextBlock _label = VisualPaint.Text(VisualPaint.Subtitle);
        private readonly TextBlock _value;
        private readonly TextBlock _unit = VisualPaint.Text(VisualPaint.Subtitle);
        private SpeedStat _stat;

        public StatCard(Symbol symbol)
        {
            _icon = new SymbolIcon(symbol);
            _value = VisualPaint.Text(_values[(int)MetricTone.Neutral]);
            _unit.VerticalAlignment = VerticalAlignment.Bottom;
            var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            header.Children.Add(_icon);
            header.Children.Add(_label);
            var figure = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            figure.Children.Add(_value);
            figure.Children.Add(_unit);
            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
            stack.Children.Add(header);
            stack.Children.Add(figure);
            Content = stack;
        }

        public UIElement Content { get; }

        public Border? Card { get; set; }

        public int Row => _stat.Row;

        public void Bind(SpeedStat stat)
        {
            _stat = stat;
            _label.Text = stat.Label;
            _value.Text = stat.Value;
            _unit.Text = stat.Unit;
            _unit.Visibility = stat.Unit.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
            if (Card is { } card)
            {
                AutomationProperties.SetName(card, SpeedTestReading.StatName(stat));
            }
        }

        // A selected card's parts take the selection's text styles, which every theme pairs with the
        // selection fill; the tone colours only show on a card at rest.
        public void SetSelected(bool selected, VisualTheme theme)
        {
            if (Card is { } card)
            {
                card.Style = selected ? VisualPaint.CardSelected : VisualPaint.Card;
            }
            _label.Style = selected ? VisualPaint.SubtitleSelected : VisualPaint.Subtitle;
            _unit.Style = _label.Style;
            var tone = _stat.Tone;
            _value.Style = selected ? VisualPaint.ValueSelected : _values[(int)tone];
            PaintIcon(_icon, tone, selected, toned: false, theme);
        }
    }
}
