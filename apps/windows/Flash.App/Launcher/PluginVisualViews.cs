using Flash.App.Look;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Plugins;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.Storage.Streams;
using XamlPath = Microsoft.UI.Xaml.Shapes.Path;

namespace Flash.App.Launcher;

/// <summary>
/// The styles and colours the visual primitives share. Semantic parts take the tone styles of the metric
/// cards, whose theme brushes follow a theme or contrast switch; the ramps, spectra and a contrast preview's
/// colours are painted from code in the panel's theme, and high contrast drops them for the styles' brushes.
/// </summary>
internal static class VisualPaint
{
    public static readonly Style[] Bars = StylesOf("PluginMetricBar");
    public static readonly Style[] Lines = StylesOf("PluginMetricLine");
    public static readonly Style Value = SettingsUi.StyleOf("PluginMetricValueStyle");
    public static readonly Style ValueSelected = SettingsUi.StyleOf("PluginMetricValueSelectedStyle");
    public static readonly Style Title = SettingsUi.StyleOf("PluginGridTitleStyle");
    public static readonly Style TitleSelected = SettingsUi.StyleOf("PluginGridTitleSelectedStyle");
    public static readonly Style Subtitle = SettingsUi.StyleOf("PluginGridSubtitleStyle");
    public static readonly Style SubtitleSelected = SettingsUi.StyleOf("PluginGridSubtitleSelectedStyle");
    public static readonly Style Card = SettingsUi.StyleOf("PluginGridCardStyle");
    public static readonly Style CardSelected = SettingsUi.StyleOf("PluginGridCardSelectedStyle");
    public static readonly Style Well = SettingsUi.StyleOf("PluginGridWellStyle");

    /// <summary>The side of a gauge, compass or arc dial.</summary>
    public static readonly double DialSize = FlashTokens.RichUi.FilterMinWidth + FlashTokens.RichUi.EmptyIconSize;

    /// <summary>The thickness of a gauge's or arc's band.</summary>
    public static readonly double BandStroke = FlashTokens.Space.S + FlashTokens.Calendar.NowLineHeight;

    public static int ToneIndex(uint tone) => (int)PluginMetrics.ToneOf(tone);

    /// <summary>The style a text part takes on a selected card, paired with the selection fill in every theme.</summary>
    public static Style SelectedOf(Style style) =>
        ReferenceEquals(style, Value) ? ValueSelected
        : ReferenceEquals(style, Title) ? TitleSelected
        : ReferenceEquals(style, Subtitle) ? SubtitleSelected
        : style;

    /// <summary>A brush of <paramref name="rgb"/> on <paramref name="property"/>, or the style's brush back for null.</summary>
    // The brush set here is the element's own, so it is recoloured in place; a brush from a style is a theme
    // resource and is never touched.
    public static void Paint(DependencyObject target, DependencyProperty property, uint? rgb)
    {
        if (rgb is not { } color)
        {
            target.ClearValue(property);
        }
        else if (target.ReadLocalValue(property) is SolidColorBrush own)
        {
            own.Color = TokenColor.FromRgb(color);
        }
        else
        {
            target.SetValue(property, TokenColor.Brush(color));
        }
    }

    public static PointCollection PointsOf(IReadOnlyList<(double X, double Y)> points)
    {
        var collection = new PointCollection();
        foreach (var (x, y) in points)
        {
            collection.Add(new Point(x, y));
        }
        return collection;
    }

    public static TextBlock Text(Style style) => new() { Style = style, MaxLines = 1, TextTrimming = TextTrimming.CharacterEllipsis };

    private static Style[] StylesOf(string prefix) =>
        [.. Enum.GetNames<MetricTone>().Select(tone => SettingsUi.StyleOf($"{prefix}{tone}Style"))];
}

/// <summary>
/// The text parts of a primitive that sit on its card. A selected card is filled with the selection colour,
/// which high contrast makes the system highlight, so these parts switch to the selection's text styles.
/// </summary>
internal sealed class TextParts
{
    private readonly List<(TextBlock Text, Style Normal)> _parts = [];

    public TextBlock Add(Style normal)
    {
        var text = VisualPaint.Text(normal);
        _parts.Add((text, normal));
        return text;
    }

    public void SetSelected(bool selected)
    {
        foreach (var (text, normal) in _parts)
        {
            text.Style = selected ? VisualPaint.SelectedOf(normal) : normal;
        }
    }
}

/// <summary>A 240-degree gauge: a track, the lit part of a segmented ramp, a needle, and its readout.</summary>
internal sealed class GaugeView
{
    private static readonly double _radius = (VisualPaint.DialSize / 2) - VisualPaint.BandStroke;
    private readonly Polyline _track;
    private readonly Polyline[] _segments = new Polyline[VisualGeometry.GaugeSegments];
    private readonly Polyline _needle;
    private readonly TextBlock _display;
    private readonly TextBlock _label;

    public GaugeView()
    {
        _display = Texts.Add(VisualPaint.Value);
        _label = Texts.Add(VisualPaint.Subtitle);
        var c = VisualPaint.DialSize / 2;
        var canvas = new Canvas { Width = VisualPaint.DialSize, Height = VisualPaint.DialSize };
        var start = VisualGeometry.GaugeStartDegrees;
        _track = new Polyline
        {
            Style = VisualPaint.Lines[0],
            Points = VisualPaint.PointsOf(VisualGeometry.Arc(c, c, _radius, start, start + VisualGeometry.GaugeSweepDegrees)),
            StrokeThickness = VisualPaint.BandStroke,
            StrokeStartLineCap = PenLineCap.Round,
            StrokeEndLineCap = PenLineCap.Round,
        };
        canvas.Children.Add(_track);
        for (var i = 0; i < _segments.Length; i++)
        {
            _segments[i] = new Polyline
            {
                Points = VisualPaint.PointsOf(VisualGeometry.Arc(
                    c, c, _radius, VisualGeometry.GaugeSegmentStart(i), VisualGeometry.GaugeSegmentStart(i + 1))),
                StrokeThickness = VisualPaint.BandStroke,
            };
            canvas.Children.Add(_segments[i]);
        }
        _needle = new Polyline
        {
            Style = VisualPaint.Lines[0],
            StrokeThickness = FlashTokens.Space.Xs,
            StrokeStartLineCap = PenLineCap.Round,
            StrokeEndLineCap = PenLineCap.Round,
        };
        canvas.Children.Add(_needle);
        _display.FontSize = FlashTokens.Font.Size.Heading1;
        _display.HorizontalAlignment = HorizontalAlignment.Center;
        _label.HorizontalAlignment = HorizontalAlignment.Center;
        var root = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, Spacing = FlashTokens.Space.Xs };
        root.Children.Add(canvas);
        root.Children.Add(_display);
        root.Children.Add(_label);
        Root = root;
    }

    public FrameworkElement Root { get; }

    public TextParts Texts { get; } = new();

    public void Bind(PluginGauge gauge, VisualTheme theme)
    {
        // Every line style draws in the same system colour under high contrast, where a track would look lit.
        _track.Visibility = theme.HighContrast ? Visibility.Collapsed : Visibility.Visible;
        VisualPaint.Paint(_track, Shape.StrokeProperty, theme.HighContrast
            ? null
            : VisualPalette.Of(FlashTokens.Color.Stroke.Control, theme.Dark));
        var lit = VisualGeometry.GaugeLit(gauge.Permille);
        var style = VisualPaint.Lines[VisualPaint.ToneIndex(gauge.Tone)];
        for (var i = 0; i < _segments.Length; i++)
        {
            var segment = _segments[i];
            segment.Visibility = i < lit ? Visibility.Visible : Visibility.Collapsed;
            segment.Style = style;
            VisualPaint.Paint(segment, Shape.StrokeProperty, theme.HighContrast
                ? null
                : VisualPalette.Ramp(gauge.Tone, i / (double)(_segments.Length - 1), theme.Dark));
        }
        var c = VisualPaint.DialSize / 2;
        var tip = VisualGeometry.OnCircle(c, c, _radius - VisualPaint.BandStroke, VisualGeometry.GaugeNeedle(gauge.AngleDecideg));
        _needle.Points = VisualPaint.PointsOf(((double X, double Y)[])[(c, c), tip]);
        VisualPaint.Paint(_needle, Shape.StrokeProperty, theme.HighContrast
            ? null
            : VisualPalette.Of(FlashTokens.Color.Text.Primary, theme.Dark));
        _display.Text = gauge.Display;
        _label.Text = gauge.Label;
        _label.Visibility = gauge.Label.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        AutomationProperties.SetName(Root, gauge.Label.Length == 0 ? gauge.Display : $"{gauge.Label}, {gauge.Display}");
    }
}

/// <summary>A compass rose: ticks, the cardinal letters, a pointer at the bearing, and its readout in the middle.</summary>
internal sealed class CompassView
{
    private static readonly double _outer = (VisualPaint.DialSize / 2) - FlashTokens.Space.Xs;
    private readonly List<Polyline> _minorTicks = [];
    private readonly Polyline _pointer;
    private readonly TextBlock _primary;
    private readonly TextBlock _secondary;

    public CompassView()
    {
        _primary = Texts.Add(VisualPaint.Value);
        _secondary = Texts.Add(VisualPaint.Subtitle);
        var c = VisualPaint.DialSize / 2;
        var canvas = new Canvas { Width = VisualPaint.DialSize, Height = VisualPaint.DialSize };
        for (var i = 0; i < VisualGeometry.CompassTicks; i++)
        {
            var major = i % VisualGeometry.CompassMajorStep == 0;
            var angle = VisualGeometry.FromBearing(i * 360.0 / VisualGeometry.CompassTicks);
            var length = major ? FlashTokens.Space.S : FlashTokens.Space.Xs;
            var tick = new Polyline
            {
                Style = VisualPaint.Lines[0],
                Points = VisualPaint.PointsOf(
                ((double X, double Y)[])[
                    VisualGeometry.OnCircle(c, c, _outer, angle),
                    VisualGeometry.OnCircle(c, c, _outer - length, angle),
                ]),
                StrokeThickness = major ? FlashTokens.Launcher.FocusRingWidth : FlashTokens.Launcher.DividerWidth,
            };
            if (!major)
            {
                _minorTicks.Add(tick);
            }
            canvas.Children.Add(tick);
        }
        _pointer = new Polyline { StrokeThickness = FlashTokens.Launcher.DividerWidth, StrokeLineJoin = PenLineJoin.Round };
        canvas.Children.Add(_pointer);
        var root = new Grid { Width = VisualPaint.DialSize, Height = VisualPaint.DialSize };
        root.Children.Add(canvas);
        // The letters sit just inside the long ticks.
        var inset = FlashTokens.Space.Xs + FlashTokens.Space.S + FlashTokens.Space.Xs;
        var letters = VisualReadout.CompassLetters;
        AddLetter(root, letters[0], HorizontalAlignment.Center, VerticalAlignment.Top, new Thickness(0, inset, 0, 0));
        AddLetter(root, letters[1], HorizontalAlignment.Right, VerticalAlignment.Center, new Thickness(0, 0, inset, 0));
        AddLetter(root, letters[2], HorizontalAlignment.Center, VerticalAlignment.Bottom, new Thickness(0, 0, 0, inset));
        AddLetter(root, letters[3], HorizontalAlignment.Left, VerticalAlignment.Center, new Thickness(inset, 0, 0, 0));
        var middle = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        _primary.HorizontalAlignment = _secondary.HorizontalAlignment = HorizontalAlignment.Center;
        middle.Children.Add(_primary);
        middle.Children.Add(_secondary);
        root.Children.Add(middle);
        Root = root;
    }

    public FrameworkElement Root { get; }

    public TextParts Texts { get; } = new();

    public void Bind(PluginCompass compass, VisualTheme theme)
    {
        // The minor ticks are quieter than the cardinal ones; high contrast draws them all in its line colour.
        uint? minor = theme.HighContrast ? null : VisualPalette.Of(FlashTokens.Color.Text.Tertiary, theme.Dark);
        foreach (var tick in _minorTicks)
        {
            VisualPaint.Paint(tick, Shape.StrokeProperty, minor);
        }
        var c = VisualPaint.DialSize / 2;
        var tipRadius = _outer - FlashTokens.Launcher.FocusRingWidth;
        _pointer.Points = VisualPaint.PointsOf(VisualGeometry.Pointer(c, c, tipRadius, FlashTokens.Space.S, compass.Degrees));
        _pointer.Style = VisualPaint.Lines[VisualPaint.ToneIndex(compass.Tone)];
        uint? color = theme.HighContrast ? null : VisualPalette.Of(FlashTokens.Color.Visual.RainSkyBlue, theme.Dark);
        VisualPaint.Paint(_pointer, Shape.StrokeProperty, color);
        VisualPaint.Paint(_pointer, Shape.FillProperty, color);
        var (primary, secondary) = VisualReadout.Compass(compass.Label, compass.Sublabel);
        _primary.Text = primary;
        _secondary.Text = secondary;
        _secondary.Visibility = secondary.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        AutomationProperties.SetName(Root, VisualReadout.CompassName(compass));
    }

    private void AddLetter(Grid root, string letter, HorizontalAlignment h, VerticalAlignment v, Thickness margin)
    {
        var text = Texts.Add(VisualPaint.Subtitle);
        text.Text = letter;
        text.HorizontalAlignment = h;
        text.VerticalAlignment = v;
        text.Margin = margin;
        root.Children.Add(text);
    }
}

/// <summary>A semicircular UV arc: the spectrum, lit up to the value, a dot at it, and the reading under it.</summary>
internal sealed class ArcView
{
    private static readonly double _radius = (VisualPaint.DialSize / 2) - VisualPaint.BandStroke;
    private static readonly double _centerY = _radius + VisualPaint.BandStroke;
    private readonly Polyline[] _segments = new Polyline[VisualGeometry.ArcSegments];
    private readonly Polyline _dot;
    private readonly TextBlock _value;
    private readonly TextBlock _category;

    public ArcView()
    {
        _value = Texts.Add(VisualPaint.Value);
        _category = Texts.Add(VisualPaint.Subtitle);
        var c = VisualPaint.DialSize / 2;
        var canvas = new Canvas { Width = VisualPaint.DialSize, Height = _centerY + VisualPaint.BandStroke };
        for (var i = 0; i < _segments.Length; i++)
        {
            _segments[i] = new Polyline
            {
                Points = VisualPaint.PointsOf(VisualGeometry.Arc(
                    c, _centerY, _radius, VisualGeometry.ArcSegmentStart(i), VisualGeometry.ArcSegmentStart(i + 1))),
                StrokeThickness = VisualPaint.BandStroke,
            };
            canvas.Children.Add(_segments[i]);
        }
        _segments[0].StrokeStartLineCap = PenLineCap.Round;
        _segments[^1].StrokeEndLineCap = PenLineCap.Round;
        _dot = new Polyline { StrokeThickness = FlashTokens.Launcher.FocusRingWidth };
        canvas.Children.Add(_dot);
        var reading = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Bottom };
        _value.HorizontalAlignment = _category.HorizontalAlignment = HorizontalAlignment.Center;
        reading.Children.Add(_value);
        reading.Children.Add(_category);
        var root = new Grid { Width = VisualPaint.DialSize };
        root.Children.Add(canvas);
        root.Children.Add(reading);
        Root = root;
    }

    public FrameworkElement Root { get; }

    public TextParts Texts { get; } = new();

    public void Bind(PluginArcGauge arc, VisualTheme theme)
    {
        var lit = VisualPaint.Lines[VisualPaint.ToneIndex(arc.Tone)];
        for (var i = 0; i < _segments.Length; i++)
        {
            var on = VisualGeometry.ArcLit(i, arc.Permille);
            var segment = _segments[i];
            segment.Style = lit;
            // An unlit segment is track; high contrast has one line colour, so only the lit part is drawn.
            segment.Visibility = on || !theme.HighContrast ? Visibility.Visible : Visibility.Collapsed;
            VisualPaint.Paint(segment, Shape.StrokeProperty, theme.HighContrast ? null
                : on ? VisualPalette.Spectrum(i / (double)(_segments.Length - 1), theme.Dark)
                : VisualPalette.Of(FlashTokens.Color.Stroke.Control, theme.Dark));
        }
        var c = VisualPaint.DialSize / 2;
        var (x, y) = VisualGeometry.OnCircle(c, _centerY, _radius, VisualGeometry.ArcValue(arc.Permille));
        _dot.Points = VisualPaint.PointsOf(VisualGeometry.Circle(x, y, (VisualPaint.BandStroke / 2) + FlashTokens.Launcher.DividerWidth));
        _dot.Style = lit;
        VisualPaint.Paint(_dot, Shape.FillProperty, theme.HighContrast ? null : VisualPalette.Of(FlashTokens.Color.Text.Primary, theme.Dark));
        VisualPaint.Paint(_dot, Shape.StrokeProperty, theme.HighContrast ? null : VisualPalette.Spectrum(arc.Permille / 1000.0, theme.Dark));
        var (value, category) = VisualReadout.Arc(arc.Label);
        _value.Text = value;
        _category.Text = category;
        _category.Visibility = category.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        AutomationProperties.SetName(Root, arc.Label);
    }
}

/// <summary>A capsule range bar: its low label, the fill from start to end over the track, its high label.</summary>
internal sealed class RangeView
{
    private readonly Grid _track = new();
    private readonly ProgressBar _base;
    private readonly ProgressBar _fill;
    private readonly TextBlock _low;
    private readonly TextBlock _high;
    private readonly LinearGradientBrush _ramp = new() { StartPoint = new Point(0, 0), EndPoint = new Point(1, 0) };

    public RangeView()
    {
        _low = Texts.Add(VisualPaint.Subtitle);
        _high = Texts.Add(VisualPaint.Title);
        _ramp.GradientStops.Add(new GradientStop { Offset = 0 });
        _ramp.GradientStops.Add(new GradientStop { Offset = 1 });
        // Both parts are progress bars so they keep the tone styles' theme brushes, which follow a theme or
        // contrast switch; the fill is a full bar laid over the middle column only.
        _base = new ProgressBar { Minimum = 0, Maximum = 1, Value = 0, IsTabStop = false, VerticalAlignment = VerticalAlignment.Center };
        _fill = new ProgressBar { Minimum = 0, Maximum = 1, Value = 1, IsTabStop = false, VerticalAlignment = VerticalAlignment.Center };
        for (var i = 0; i < 3; i++)
        {
            _track.ColumnDefinitions.Add(new ColumnDefinition());
        }
        // A one-day range still shows as a short capsule, as the calendar keeps a short event visible.
        _track.ColumnDefinitions[1].MinWidth = FlashTokens.Calendar.MinEventHeight;
        Grid.SetColumnSpan(_base, 3);
        Grid.SetColumn(_fill, 1);
        _track.Children.Add(_base);
        _track.Children.Add(_fill);
        AutomationProperties.SetAccessibilityView(_track, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        var root = new Grid { ColumnSpacing = FlashTokens.Space.S };
        root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Calendar.TimeColumnWidth) });
        root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Calendar.TimeColumnWidth) });
        _low.HorizontalAlignment = HorizontalAlignment.Right;
        _low.VerticalAlignment = _high.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(_track, 1);
        Grid.SetColumn(_high, 2);
        root.Children.Add(_low);
        root.Children.Add(_track);
        root.Children.Add(_high);
        Root = root;
    }

    public FrameworkElement Root { get; }

    public TextParts Texts { get; } = new();

    public void Bind(PluginRangeBar range, VisualTheme theme)
    {
        var (before, fill, after) = VisualGeometry.RangeWeights(range.StartPermille, range.EndPermille);
        _track.ColumnDefinitions[0].Width = new GridLength(before, GridUnitType.Star);
        _track.ColumnDefinitions[1].Width = new GridLength(fill, GridUnitType.Star);
        _track.ColumnDefinitions[2].Width = new GridLength(after, GridUnitType.Star);
        var style = VisualPaint.Bars[VisualPaint.ToneIndex(range.Tone)];
        _base.Style = _fill.Style = style;
        if (theme.HighContrast)
        {
            _fill.ClearValue(Control.ForegroundProperty);
        }
        else
        {
            _ramp.GradientStops[0].Color = TokenColor.FromRgb(VisualPalette.Ramp(range.Tone, range.StartPermille / 1000.0, theme.Dark));
            _ramp.GradientStops[1].Color = TokenColor.FromRgb(VisualPalette.Ramp(range.Tone, range.EndPermille / 1000.0, theme.Dark));
            _fill.Foreground = _ramp;
        }
        _low.Text = range.LowLabel;
        _high.Text = range.HighLabel;
        AutomationProperties.SetName(Root, VisualReadout.RangeName(range.LowLabel, range.HighLabel));
    }
}

/// <summary>A timeline: a bar filled to the value over its start and end labels.</summary>
internal sealed class TimelineView
{
    private readonly ProgressBar _bar = new() { Minimum = 0, Maximum = PluginMetrics.Scale, IsTabStop = false };
    private readonly TextBlock _start;
    private readonly TextBlock _end;

    public TimelineView()
    {
        _start = Texts.Add(VisualPaint.Subtitle);
        _end = Texts.Add(VisualPaint.Subtitle);
        var labels = new Grid();
        _end.HorizontalAlignment = HorizontalAlignment.Right;
        labels.Children.Add(_start);
        labels.Children.Add(_end);
        var root = new StackPanel { Spacing = FlashTokens.Space.Xs };
        root.Children.Add(_bar);
        root.Children.Add(labels);
        Root = root;
    }

    public FrameworkElement Root { get; }

    public TextParts Texts { get; } = new();

    public void Bind(PluginTimeline timeline, VisualTheme theme)
    {
        _bar.Value = timeline.Permille;
        _bar.Style = VisualPaint.Bars[VisualPaint.ToneIndex(timeline.Tone)];
        VisualPaint.Paint(_bar, Control.ForegroundProperty, theme.HighContrast
            ? null
            : VisualPalette.Ramp(timeline.Tone, timeline.Permille / 1000.0, theme.Dark));
        _start.Text = timeline.StartLabel;
        _end.Text = timeline.EndLabel;
        AutomationProperties.SetName(_bar, VisualReadout.RangeName(timeline.StartLabel, timeline.EndLabel));
    }
}

/// <summary>A WCAG contrast preview: the sample in the plugin's colours, its grade and ratio.</summary>
internal sealed class ContrastView
{
    private readonly Border _root;
    private readonly TextBlock _sample;
    private readonly TextBlock _meta;

    public ContrastView()
    {
        _sample = Texts.Add(VisualPaint.Value);
        _meta = Texts.Add(VisualPaint.Subtitle);
        _sample.FontSize = FlashTokens.Font.Size.Heading1;
        _sample.VerticalAlignment = _meta.VerticalAlignment = VerticalAlignment.Center;
        _meta.HorizontalAlignment = HorizontalAlignment.Right;
        var row = new Grid();
        row.Children.Add(_sample);
        row.Children.Add(_meta);
        _root = new Border
        {
            CornerRadius = new CornerRadius(FlashTokens.Radius.Popover),
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
            Child = row,
        };
    }

    public FrameworkElement Root => _root;

    /// <summary>Its text follows the card's selection only where the plugin's colour could not be read.</summary>
    public TextParts Texts { get; } = new();

    // The colours are the plugin's data, the point of the preview, so they show in every theme.
    public void Bind(PluginContrast contrast)
    {
        var background = VisualPalette.ParseHex(contrast.BackgroundHex);
        var foreground = VisualPalette.ParseHex(contrast.ForegroundHex);
        VisualPaint.Paint(_root, Border.BackgroundProperty, background);
        VisualPaint.Paint(_sample, TextBlock.ForegroundProperty, foreground);
        VisualPaint.Paint(_meta, TextBlock.ForegroundProperty, foreground);
        _sample.Text = contrast.Sample;
        var grade = VisualReadout.Grade(contrast);
        _meta.Text = $"{grade}  {contrast.FormattedRatio}";
        AutomationProperties.SetName(_root, $"{contrast.Sample}, {grade}, {contrast.FormattedRatio}");
    }
}

/// <summary>
/// A strip of label, icon and value tiles, scrolled sideways when it is wider than the card. Each tile is its
/// own well, so its text and icon keep the well's paint on a selected card too.
/// </summary>
internal sealed class StripView
{
    private readonly StackPanel _panel = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
    private readonly List<(Border Tile, TextBlock Label, TextBlock Value, RowIconView Icon)> _tiles = [];

    public StripView()
    {
        Root = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden,
            HorizontalScrollMode = ScrollMode.Enabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollMode = ScrollMode.Disabled,
            IsTabStop = false,
            Content = _panel,
        };
    }

    public FrameworkElement Root { get; }

    public void Bind(IReadOnlyList<PluginStripItem> items, VisualTheme theme)
    {
        while (_tiles.Count < items.Count)
        {
            var label = VisualPaint.Text(VisualPaint.Subtitle);
            var value = VisualPaint.Text(VisualPaint.Title);
            var icon = new RowIconView(FlashTokens.Icon.Semantic.StripSize);
            label.HorizontalAlignment = value.HorizontalAlignment = HorizontalAlignment.Center;
            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
            stack.Children.Add(label);
            stack.Children.Add(icon.Root);
            stack.Children.Add(value);
            var tile = new Border
            {
                Style = VisualPaint.Well,
                MinWidth = FlashTokens.Emoji.CellSize,
                Padding = new Thickness(FlashTokens.RichUi.BadgePaddingH, FlashTokens.Space.S, FlashTokens.RichUi.BadgePaddingH, FlashTokens.Space.S),
                Child = stack,
            };
            _panel.Children.Add(tile);
            _tiles.Add((tile, label, value, icon));
        }
        for (var i = 0; i < _tiles.Count; i++)
        {
            var (tile, label, value, icon) = _tiles[i];
            tile.Visibility = i < items.Count ? Visibility.Visible : Visibility.Collapsed;
            label.Text = i < items.Count ? items[i].Label : "";
            value.Text = i < items.Count ? items[i].Value : "";
            icon.Bind(i < items.Count ? VisualIcons.ForStrip(items[i], theme) : null, selected: false);
            AutomationProperties.SetName(tile, i < items.Count ? $"{items[i].Label}, {items[i].Value}" : "");
        }
    }
}

/// <summary>
/// An image or inline SVG preview over an optional checkerboard, with its caption on the preview's own well.
/// Inline markup is decoded from memory; a reference is opened through the core like a grid image.
/// </summary>
internal sealed class ImagePreviewView
{
    private readonly Grid _root;
    private readonly XamlPath _checker = new() { IsHitTestVisible = false };
    private readonly Image _image = new() { Stretch = Stretch.Uniform };
    private readonly TextBlock _caption = VisualPaint.Text(VisualPaint.Subtitle);
    private readonly PreviewSource _source = new();
    private Size _checkerSize;

    public ImagePreviewView()
    {
        _image.Margin = new Thickness(FlashTokens.Space.M);
        _caption.HorizontalAlignment = HorizontalAlignment.Center;
        _caption.VerticalAlignment = VerticalAlignment.Bottom;
        _caption.Margin = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.Xs);
        _root = new Grid { Height = PluginHero.Height };
        var well = new Border { Style = VisualPaint.Well };
        _root.Children.Add(well);
        _root.Children.Add(_checker);
        _root.Children.Add(_image);
        _root.Children.Add(_caption);
        _root.SizeChanged += (_, e) => LayOutChecker(e.NewSize);
    }

    public FrameworkElement Root => _root;

    /// <summary>The reference shown, empty for inline markup; the host redraws it when the core resolves it.</summary>
    public string ImageRef => _source.Kind == PreviewSourceKind.Reference ? _source.Source : "";

    public void Bind(PluginImagePreview preview, VisualTheme theme, Func<string, ImageSource?> resolve)
    {
        _caption.Text = preview.Caption;
        _caption.Visibility = preview.Caption.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        AutomationProperties.SetName(_root, VisualReadout.ImageName(preview.Caption));
        // A pattern drawn in code colours has nothing to fall back to in high contrast, so it is left out.
        _checker.Visibility = preview.Checkerboard && !theme.HighContrast ? Visibility.Visible : Visibility.Collapsed;
        VisualPaint.Paint(_checker, Shape.FillProperty, VisualPalette.Of(FlashTokens.Color.Fill.Control, theme.Dark));
        var bind = _source.Bind(preview.Src);
        switch (bind.Kind)
        {
            case PreviewSourceKind.Markup when bind.Reload:
                _ = LoadMarkupAsync(bind.Source, bind.Generation);
                break;
            // The same reference keeps its bitmap: asking the cache again on every live update could evict
            // and decode it anew. A file still loading shows once ready, here or through the resolved event.
            case PreviewSourceKind.Reference when bind.Reload || _image.Source is null:
                _image.Source = resolve(bind.Source);
                break;
            case PreviewSourceKind.None:
                _image.Source = null;
                break;
            default:
                break;
        }
    }

    /// <summary>The core resolved <paramref name="imageRef"/>; the image shows it if it is the one bound.</summary>
    public void ImageResolved(string imageRef, Func<string, ImageSource?> resolve)
    {
        if (ImageRef.Length > 0 && string.Equals(imageRef, ImageRef, StringComparison.Ordinal))
        {
            _image.Source = resolve(imageRef);
        }
    }

    public void Unbind()
    {
        _source.Unbind();
        _image.Source = null;
    }

    // Each load decodes into its own source and shows it only when done, so the image on screen stays until
    // the new one is ready; a card rebound to other markup or unbound meanwhile owns a newer generation and
    // the late decode is dropped.
    private async Task LoadMarkupAsync(string markup, int generation)
    {
        var source = new SvgImageSource();
        try
        {
            using var stream = new InMemoryRandomAccessStream();
            using (var writer = new DataWriter(stream) { UnicodeEncoding = UnicodeEncoding.Utf8 })
            {
                _ = writer.WriteString(markup);
                _ = await writer.StoreAsync();
                _ = writer.DetachStream();
            }
            stream.Seek(0);
            var status = await source.SetSourceAsync(stream);
            if (!_source.IsCurrent(generation))
            {
                return;
            }
            if (status == SvgImageSourceLoadStatus.Success)
            {
                _image.Source = source;
            }
            else
            {
                AppLog.Info($"svg preview not decoded status={status}");
                _image.Source = null;
            }
        }
        catch (Exception e) when (e is TaskCanceledException or ArgumentException or System.Runtime.InteropServices.COMException)
        {
            if (_source.IsCurrent(generation))
            {
                AppLog.Info($"svg preview not decoded kind={e.GetType().Name}");
                _image.Source = null;
            }
        }
    }

    private void LayOutChecker(Size size)
    {
        if (size == _checkerSize)
        {
            return;
        }
        _checkerSize = size;
        var square = FlashTokens.Space.S;
        var group = new GeometryGroup();
        for (var y = 0; y * square < size.Height; y++)
        {
            for (var x = y % 2; x * square < size.Width; x += 2)
            {
                group.Children.Add(new RectangleGeometry { Rect = new Rect(x * square, y * square, square, square) });
            }
        }
        _checker.Data = group;
    }
}

/// <summary>A live countdown: its title and LIVE or DONE pill, the time left, and the share of it gone.</summary>
internal sealed class CountdownView
{
    private readonly TextBlock _title;
    private readonly Border _pill;
    private readonly TextBlock _pillText;
    private readonly TextBlock _digits;
    private readonly TextBlock _subtitle;
    private readonly ProgressBar _bar = new() { Minimum = 0, Maximum = 1, IsTabStop = false };
    private VisualTheme _theme;

    public CountdownView()
    {
        _title = Texts.Add(VisualPaint.Title);
        _pillText = Texts.Add(VisualPaint.Subtitle);
        _digits = Texts.Add(VisualPaint.Value);
        _subtitle = Texts.Add(VisualPaint.Subtitle);
        _pill = new Border
        {
            CornerRadius = new CornerRadius(FlashTokens.RichUi.BadgeRadius),
            Padding = new Thickness(FlashTokens.RichUi.BadgePaddingH, 0, FlashTokens.RichUi.BadgePaddingH, 0),
            VerticalAlignment = VerticalAlignment.Center,
            Child = _pillText,
        };
        var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.RichUi.BadgeGap };
        head.Children.Add(_title);
        head.Children.Add(_pill);
        _digits.FontSize = FlashTokens.Font.Size.Heading1;
        _digits.VerticalAlignment = VerticalAlignment.Center;
        var top = new Grid { ColumnSpacing = FlashTokens.Space.M };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var left = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        left.Children.Add(head);
        left.Children.Add(_subtitle);
        Grid.SetColumn(_digits, 1);
        top.Children.Add(left);
        top.Children.Add(_digits);
        var root = new StackPanel { Spacing = FlashTokens.Space.S };
        root.Children.Add(top);
        root.Children.Add(_bar);
        AutomationProperties.SetAutomationId(_digits, "flash.visual.countdown.digits");
        AutomationProperties.SetAccessibilityView(_bar, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        Root = root;
    }

    public FrameworkElement Root { get; }

    public TextParts Texts { get; } = new();

    /// <summary>The countdown shown, or null when the view is not bound.</summary>
    public PluginCountdown? Countdown { get; private set; }

    public void Bind(PluginCountdown countdown, string title, string subtitle, VisualTheme theme, long nowEpochMs)
    {
        Countdown = countdown;
        _theme = theme;
        _title.Text = VisualGeometry.CountdownTitle(countdown, title);
        _subtitle.Text = subtitle;
        _subtitle.Visibility = subtitle.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        _bar.Style = VisualPaint.Bars[VisualPaint.ToneIndex(countdown.Tone)];
        Tick(nowEpochMs);
    }

    public void Unbind() => Countdown = null;

    /// <summary>Shows the time at <paramref name="nowEpochMs"/>.</summary>
    public void Tick(long nowEpochMs)
    {
        if (Countdown is not { } countdown)
        {
            return;
        }
        var tick = countdown.Tick(nowEpochMs);
        _digits.Text = tick.Remaining;
        _pillText.Text = VisualGeometry.CountdownPill(tick.Finished);
        var (fill, label) = VisualPalette.Badge(tick.Finished ? 0 : countdown.Tone);
        VisualPaint.Paint(_pill, Border.BackgroundProperty, _theme.HighContrast ? null : VisualPalette.Of(fill, _theme.Dark));
        VisualPaint.Paint(_pillText, TextBlock.ForegroundProperty, _theme.HighContrast ? null : VisualPalette.Of(label, _theme.Dark));
        _bar.Visibility = tick.ElapsedRatio is null ? Visibility.Collapsed : Visibility.Visible;
        _bar.Value = tick.ElapsedRatio ?? 0;
        AutomationProperties.SetName(Root, $"{_title.Text}, {tick.Remaining}");
    }
}
