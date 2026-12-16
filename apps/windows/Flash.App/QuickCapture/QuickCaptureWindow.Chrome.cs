using Flash.App.Look;
using Flash.Design;
using Flash.Kit.QuickCapture;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;

namespace Flash.App.QuickCapture;

/// <summary>The selection chrome (border, handles, size badge, hint) and the floating tool, action and colour bars.</summary>
internal sealed partial class QuickCaptureWindow
{
    private const double ButtonSize = FlashTokens.QuickCapture.ToolbarButtonSize;
    private const double BarPadding = FlashTokens.QuickCapture.ToolbarPadding;
    private const double BarSpacing = FlashTokens.QuickCapture.ToolbarButtonSpacing;
    private const double HandleSize = FlashTokens.QuickCapture.HandleSize;

    private static readonly QuickCaptureAction[] _actions =
    {
        QuickCaptureAction.Copy, QuickCaptureAction.Save, QuickCaptureAction.Pin, QuickCaptureAction.Ocr, QuickCaptureAction.Close,
    };

    private readonly Dictionary<QuickCaptureTool, Button> _toolButtons = [];
    private readonly Dictionary<QuickCaptureHandle, Rectangle> _handles = [];
    private readonly Dictionary<QuickCaptureInk, Ellipse> _swatchDots = [];
    private Rectangle _selectionBorder = null!;
    private Border _badge = null!;
    private TextBlock _badgeText = null!;
    private Border _hint = null!;
    private TextBlock _hintText = null!;
    private Border _toolsBar = null!;
    private Border _actionsBar = null!;
    private Border _swatchesBar = null!;
    private Ellipse _colorDot = null!;
    private Button _colorButton = null!;
    private Button _undoButton = null!;
    private Button _redoButton = null!;

    private void BuildChrome()
    {
        _selectionBorder = new Rectangle
        {
            Stroke = _brushes.Champagne,
            StrokeThickness = FlashTokens.Launcher.DividerWidth,
            StrokeDashArray = new DoubleCollection { FlashTokens.Space.Xs, FlashTokens.Space.Xs },
            IsHitTestVisible = false,
            Visibility = Visibility.Collapsed,
        };
        _stage.Children.Add(_selectionBorder);
        foreach (var handle in Enum.GetValues<QuickCaptureHandle>())
        {
            var dot = new Rectangle
            {
                Width = HandleSize,
                Height = HandleSize,
                Fill = _brushes.Champagne,
                Stroke = _brushes.Black,
                StrokeThickness = FlashTokens.Launcher.DividerWidth,
                IsHitTestVisible = false,
                Visibility = Visibility.Collapsed,
            };
            _handles[handle] = dot;
            _stage.Children.Add(dot);
        }
        (_badge, _badgeText) = Label(FlashTokens.Font.Size.SectionHeader, FlashTokens.Radius.Row,
            new Thickness(FlashTokens.RichUi.BadgePaddingH, FlashTokens.Space.Xs, FlashTokens.RichUi.BadgePaddingH, FlashTokens.Space.Xs));
        (_hint, _hintText) = Label(FlashTokens.Font.Size.Footer, FlashTokens.RichUi.ToastRadius,
            new Thickness(FlashTokens.RichUi.ToastPaddingH, FlashTokens.Space.S, FlashTokens.RichUi.ToastPaddingH, FlashTokens.Space.S));
        _stage.Children.Add(_badge);
        _stage.Children.Add(_hint);
    }

    private (Border Box, TextBlock Text) Label(double fontSize, double radius, Thickness padding)
    {
        var text = new TextBlock
        {
            FontSize = fontSize,
            Foreground = _brushes.HudText,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        var box = new Border
        {
            Child = text,
            Background = _brushes.HudBg,
            BorderBrush = _brushes.HudBorder,
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(radius),
            Padding = padding,
            IsHitTestVisible = false,
            Visibility = Visibility.Collapsed,
        };
        return (box, text);
    }

    private void BuildBars()
    {
        var tools = Strip(Orientation.Vertical);
        foreach (var tool in QuickCaptureTitles.DrawingTools)
        {
            var button = IconButton(ToolSymbol(tool), QuickCaptureTitles.Of(tool), () => Apply(new QuickCaptureIntent(QuickCaptureIntentKind.Tool) { Tool = tool }));
            _toolButtons[tool] = button;
            tools.Children.Add(button);
        }
        _colorDot = new Ellipse { Width = FlashTokens.QuickCapture.SwatchDotSize, Height = FlashTokens.QuickCapture.SwatchDotSize };
        _colorButton = Bare(_colorDot, () => _session.ToggleColorPicker());
        tools.Children.Add(_colorButton);
        _undoButton = IconButton(Symbol.Undo, QuickCaptureTitles.Undo, () => Apply(new QuickCaptureIntent(QuickCaptureIntentKind.Undo)));
        _redoButton = IconButton(Symbol.Redo, QuickCaptureTitles.Redo, () => Apply(new QuickCaptureIntent(QuickCaptureIntentKind.Redo)));
        tools.Children.Add(_undoButton);
        tools.Children.Add(_redoButton);
        _toolsBar = Bar(tools);

        var actions = Strip(Orientation.Horizontal);
        foreach (var action in _actions)
        {
            actions.Children.Add(ActionButton(action));
        }
        _actionsBar = Bar(actions);

        var swatches = Strip(Orientation.Vertical);
        foreach (var ink in Enum.GetValues<QuickCaptureInk>())
        {
            var dot = new Ellipse
            {
                Width = FlashTokens.QuickCapture.SwatchDotSize,
                Height = FlashTokens.QuickCapture.SwatchDotSize,
                Fill = _brushes.Ink(ink),
                StrokeThickness = FlashTokens.QuickCapture.SwatchRingWidth,
            };
            _swatchDots[ink] = dot;
            var button = Bare(dot, () => _session.SelectInk(ink));
            ToolTipService.SetToolTip(button, QuickCaptureInks.Title(ink));
            swatches.Children.Add(button);
        }
        _swatchesBar = Bar(swatches);
    }

    private static StackPanel Strip(Orientation orientation) => new() { Orientation = orientation, Spacing = BarSpacing };

    private Border Bar(StackPanel strip)
    {
        var bar = new Border
        {
            Child = strip,
            Background = _brushes.HudBg,
            BorderBrush = _brushes.HudBorder,
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.RichUi.ToastRadius),
            Padding = new Thickness(BarPadding),
            Visibility = Visibility.Collapsed,
        };
        // A press on the bar between its buttons must not start a new selection under it.
        bar.PointerPressed += (_, e) => e.Handled = true;
        bar.DoubleTapped += (_, e) => e.Handled = true;
        _stage.Children.Add(bar);
        return bar;
    }

    private Button IconButton(Symbol symbol, string tooltip, Action click)
    {
        var button = Bare(new SymbolIcon(symbol), click);
        ToolTipService.SetToolTip(button, tooltip);
        return button;
    }

    private Button ActionButton(QuickCaptureAction action)
    {
        var isPrimary = action == QuickCaptureAction.Copy;
        var label = QuickCaptureTitles.Of(action);
        UIElement content = new SymbolIcon(ActionSymbol(action));
        if (label.Length > 0)
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            row.Children.Add(content);
            row.Children.Add(new TextBlock { Text = label, FontSize = FlashTokens.Font.Size.SectionHeader, VerticalAlignment = VerticalAlignment.Center });
            content = row;
        }
        var button = Bare(content, () => Forget(_session.RunAsync(action)));
        ToolTipService.SetToolTip(button, QuickCaptureTitles.Tooltip(action));
        if (label.Length > 0)
        {
            button.Width = double.NaN;
            button.Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, 0);
        }
        if (isPrimary)
        {
            button.Background = _brushes.Champagne;
            button.Foreground = _brushes.Black;
        }
        return button;
    }

    // Buttons never take the keyboard: it stays on the editor so its shortcuts keep working after a click.
    private Button Bare(UIElement content, Action click)
    {
        var button = new Button
        {
            Content = content,
            Width = ButtonSize,
            Height = ButtonSize,
            Padding = new Thickness(0),
            BorderThickness = new Thickness(0),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Background = _brushes.HudBg,
            Foreground = _brushes.HudText,
            HorizontalContentAlignment = HorizontalAlignment.Center,
            VerticalContentAlignment = VerticalAlignment.Center,
            IsTabStop = false,
            AllowFocusOnInteraction = false,
        };
        // The buttons never take the keyboard, so an open text field does not lose focus; commit it here.
        button.Click += (_, _) =>
        {
            CommitTextEditor();
            click();
        };
        return button;
    }

    private void Apply(QuickCaptureIntent intent) => Forget(_session.ApplyAsync(intent));

    private static Symbol ToolSymbol(QuickCaptureTool tool) => tool switch
    {
        QuickCaptureTool.Pen => Symbol.Edit,
        QuickCaptureTool.Line => Symbol.Remove,
        QuickCaptureTool.Arrow => Symbol.Forward,
        QuickCaptureTool.Rectangle => Symbol.Stop,
        QuickCaptureTool.Marker => Symbol.Highlight,
        QuickCaptureTool.Text => Symbol.Font,
        QuickCaptureTool.Blur => Symbol.ViewAll,
        _ => Symbol.TouchPointer,
    };

    private static Symbol ActionSymbol(QuickCaptureAction action) => action switch
    {
        QuickCaptureAction.Copy => Symbol.Copy,
        QuickCaptureAction.Save => Symbol.Save,
        QuickCaptureAction.Pin => Symbol.Pin,
        QuickCaptureAction.Ocr => Symbol.Scan,
        _ => Symbol.Cancel,
    };

    private void RenderChrome(QuickCaptureSnapshot snapshot)
    {
        // Everything floats inside the work area, so nothing lands under the taskbar.
        var area = _frame.Screen.CanvasWorkArea;
        var flags = snapshot.Flags;
        var selection = snapshot.Selection;
        Show(_hint, selection is null);
        if (selection is null)
        {
            _hintText.Text = QuickCaptureLayout.HintText(flags);
            var hint = Measured(_hint);
            var at = QuickCaptureLayout.PlaceHint(area, hint);
            Canvas.SetLeft(_hint, at.X);
            Canvas.SetTop(_hint, at.Y);
        }
        var hasSelection = selection is not null;
        Show(_selectionBorder, hasSelection);
        Show(_badge, hasSelection);
        var hasHandles = hasSelection && !flags.IsInstantCopy && !_session.IsSelecting;
        foreach (var dot in _handles.Values)
        {
            Show(dot, hasHandles);
        }
        var hasBars = hasHandles;
        Show(_toolsBar, hasBars);
        Show(_actionsBar, hasBars);
        Show(_swatchesBar, hasBars && flags.IsColorPickerShown);
        if (selection is not { } rect)
        {
            return;
        }
        _selectionBorder.Width = rect.Width;
        _selectionBorder.Height = rect.Height;
        Canvas.SetLeft(_selectionBorder, rect.X);
        Canvas.SetTop(_selectionBorder, rect.Y);
        foreach (var (handle, dot) in _handles)
        {
            var center = QuickCaptureModel.HandlePosition(handle, rect);
            Canvas.SetLeft(dot, center.X - (HandleSize / 2));
            Canvas.SetTop(dot, center.Y - (HandleSize / 2));
        }
        _badgeText.Text = QuickCaptureLayout.BadgeText(snapshot, _frame.Screen.ToImage(rect), _session.IsSelecting);
        var badge = QuickCaptureLayout.PlaceBadge(rect, area, Measured(_badge));
        Canvas.SetLeft(_badge, badge.X);
        Canvas.SetTop(_badge, badge.Y);
        if (hasBars)
        {
            RenderBars(snapshot, rect, area);
        }
    }

    private void RenderBars(QuickCaptureSnapshot snapshot, CaptureRect rect, CaptureRect area)
    {
        foreach (var (tool, button) in _toolButtons)
        {
            button.Background = tool == snapshot.Tool ? _brushes.HudBorder : _brushes.HudBg;
        }
        _colorDot.Fill = _brushes.Ink(snapshot.Style.Ink);
        ToolTipService.SetToolTip(_colorButton, QuickCaptureTitles.InkTooltip(snapshot.Style.Ink, snapshot.Style.Thickness));
        foreach (var (ink, dot) in _swatchDots)
        {
            dot.Stroke = ink == snapshot.Style.Ink ? _brushes.HudText : null;
        }
        _undoButton.IsEnabled = snapshot.Flags.CanUndo;
        _redoButton.IsEnabled = snapshot.Flags.CanRedo;
        var colorIndex = QuickCaptureTitles.DrawingTools.Count;
        var colorCenterY = FlashTokens.Launcher.DividerWidth + BarPadding + (colorIndex * (ButtonSize + BarSpacing)) + (ButtonSize / 2);
        var bars = new QuickCaptureBars(
            Measured(_toolsBar),
            Measured(_actionsBar),
            snapshot.Flags.IsColorPickerShown ? Measured(_swatchesBar) : null,
            colorCenterY);
        var placement = QuickCaptureLayout.Place(rect, area, bars);
        Canvas.SetLeft(_toolsBar, placement.Tools.X);
        Canvas.SetTop(_toolsBar, placement.Tools.Y);
        Canvas.SetLeft(_actionsBar, placement.Actions.X);
        Canvas.SetTop(_actionsBar, placement.Actions.Y);
        if (placement.Swatches is { } swatches)
        {
            Canvas.SetLeft(_swatchesBar, swatches.X);
            Canvas.SetTop(_swatchesBar, swatches.Y);
        }
    }

    private static CaptureSize Measured(FrameworkElement element)
    {
        element.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        return new CaptureSize(element.DesiredSize.Width, element.DesiredSize.Height);
    }

    private static void Show(UIElement element, bool isShown) =>
        element.Visibility = isShown ? Visibility.Visible : Visibility.Collapsed;
}

/// <summary>The editor's brushes, all from tokens: the HUD surface, the champagne chrome and the inks.</summary>
internal sealed class QuickCaptureBrushes
{
    private readonly Dictionary<QuickCaptureInk, SolidColorBrush> _inks = [];

    /// <summary>The bars' and labels' surface.</summary>
    public SolidColorBrush HudBg { get; } = TokenColor.Brush(FlashTokens.Color.Hud.Bg.Dark);

    /// <summary>The bars' hairline, also the active tool's background.</summary>
    public SolidColorBrush HudBorder { get; } = TokenColor.Brush(FlashTokens.Color.Hud.Border.Dark);

    /// <summary>The bars' icons and labels.</summary>
    public SolidColorBrush HudText { get; } = TokenColor.Brush(FlashTokens.Color.Hud.Text.Dark);

    /// <summary>The selection border, the handles and the primary button, the Mac's champagne.</summary>
    public SolidColorBrush Champagne { get; } = TokenColor.Brush(QuickCaptureInks.Rgb(QuickCaptureInk.Champagne));

    /// <summary>The handles' outline and the primary button's label.</summary>
    public SolidColorBrush Black { get; } = TokenColor.Brush(QuickCaptureInks.Rgb(QuickCaptureInk.Black));

    /// <summary>The brush of <paramref name="ink"/>.</summary>
    public SolidColorBrush Ink(QuickCaptureInk ink)
    {
        if (!_inks.TryGetValue(ink, out var brush))
        {
            brush = TokenColor.Brush(QuickCaptureInks.Rgb(ink));
            _inks[ink] = brush;
        }
        return brush;
    }
}
