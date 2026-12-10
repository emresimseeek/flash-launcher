using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.ScreenRuler;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Graphics;
using Windows.System;
using Windows.UI.Core;

namespace Flash.App.ScreenRuler;

/// <summary>Always-on-top Screen Ruler overlay window with drag measurement, tick marks, and HUD readout.</summary>
internal sealed partial class ScreenRulerWindow : Window
{
    private const double MajorTickLength = 10.0;
    private const double MinorTickLength = 5.0;
    private const double RulerLineWidth = 1.5;
    private const double TickLineWidth = 1.0;

    private readonly ScreenRulerModel _model;
    private readonly Action<string> _copyText;
    private readonly OverlappedPresenter _presenter;
    private bool _disposed;

    /// <summary>Raised once when the Screen Ruler window closes.</summary>
    public event Action? Gone;

    public ScreenRulerWindow(string? appearance, Action<string> copyText)
    {
        _copyText = copyText;
        InitializeComponent();

        WindowGlue.ApplyAppearance(Root, appearance);
        ExtendsContentIntoTitleBar = true;
        AppWindow.SetIcon(System.IO.Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = false;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        _presenter.SetBorderAndTitleBar(hasBorder: false, hasTitleBar: false);
        AppWindow.SetPresenter(_presenter);

        HudPill.Margin = new Thickness(FlashTokens.Space.S);
        HudPill.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        HudContent.Spacing = FlashTokens.Space.Xs;

        var (area, scale) = WindowGlue.CursorMonitor();
        _model = new ScreenRulerModel(dpiScale: scale);
        AppWindow.MoveAndResize(new RectInt32(area.X, area.Y, area.Width, area.Height));

        RulerCanvas.PointerPressed += OnPointerPressed;
        RulerCanvas.PointerMoved += OnPointerMoved;
        RulerCanvas.PointerReleased += OnPointerReleased;
        Root.KeyDown += OnRootKeyDown;
        Root.KeyUp += OnRootKeyUp;
        Closed += OnWindowClosed;
    }

    /// <summary>Applies updated appearance theme.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_disposed)
        {
            WindowGlue.ApplyAppearance(Root, appearance);
        }
    }

    private void OnPointerPressed(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(RulerCanvas).Position;
        RulerCanvas.CapturePointer(e.Pointer);
        _model.BeginDrag(new ScreenRulerPoint(pt.X, pt.Y), IsShiftDown());
        Redraw();
    }

    private void OnPointerMoved(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(RulerCanvas).Position;
        if (_model.IsDragging)
        {
            _model.UpdateDrag(new ScreenRulerPoint(pt.X, pt.Y), IsShiftDown());
            Redraw();
        }
        else
        {
            _model.UpdateCursor(new ScreenRulerPoint(pt.X, pt.Y), IsShiftDown());
        }
    }

    private void OnPointerReleased(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(RulerCanvas).Position;
        RulerCanvas.ReleasePointerCapture(e.Pointer);
        _ = _model.EndDrag(new ScreenRulerPoint(pt.X, pt.Y), IsShiftDown());
        Redraw();
    }

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Shift)
        {
            _model.SetShiftHeld(true);
            Redraw();
            return;
        }
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            Close();
            return;
        }
        if (e.Key is VirtualKey.Delete or VirtualKey.Back)
        {
            e.Handled = true;
            _model.ClearSaved();
            Redraw();
            return;
        }
        if (e.Key == VirtualKey.C && _model.CurrentMeasurement is { } current)
        {
            var ctrl = IsCtrlDown();
            var shift = IsShiftDown();
            var format = ctrl && shift
                ? ScreenRulerCopyFormat.XamlSize
                : ctrl
                    ? ScreenRulerCopyFormat.Css
                    : ScreenRulerCopyFormat.CompactDimensions;
            var text = current.Format(format);
            _copyText(text);
            DetailMetricsText.Text = $"Copied {text}";
            e.Handled = true;
        }
    }

    private void OnRootKeyUp(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Shift)
        {
            _model.SetShiftHeld(false);
            Redraw();
        }
    }

    private void Redraw()
    {
        if (_disposed)
        {
            return;
        }

        RulerCanvas.Children.Clear();
        var primaryBrush = PrimaryMetricsText.Foreground;
        var secondaryBrush = DetailMetricsText.Foreground;

        foreach (var saved in _model.SavedMeasurements)
        {
            DrawMeasurement(saved, secondaryBrush, drawTicks: false);
        }

        if (_model.ActiveMeasurement is { } active)
        {
            DrawMeasurement(active, primaryBrush, drawTicks: true);
        }
        else if (_model.CurrentMeasurement is { } latest)
        {
            DrawMeasurement(latest, primaryBrush, drawTicks: true);
        }

        if (_model.CurrentMeasurement is { } current)
        {
            PrimaryMetricsText.Text = $"{current.CompactDimensionsText}  ·  {current.PxSummary}";
            DetailMetricsText.Text = current.DetailSummary;
        }
        else
        {
            PrimaryMetricsText.Text = "Drag to measure · Shift locks axis · C copies W×H · Ctrl+C CSS · Esc closes";
            DetailMetricsText.Text = string.Empty;
        }
    }

    private void DrawMeasurement(ScreenRulerMeasurement m, Brush stroke, bool drawTicks)
    {
        var rect = new Rectangle
        {
            Width = Math.Max(1.0, m.WidthDip),
            Height = Math.Max(1.0, m.HeightDip),
            Stroke = stroke,
            StrokeThickness = RulerLineWidth,
        };
        Canvas.SetLeft(rect, m.Left);
        Canvas.SetTop(rect, m.Top);
        RulerCanvas.Children.Add(rect);

        var diag = new Line
        {
            X1 = m.Start.X,
            Y1 = m.Start.Y,
            X2 = m.End.X,
            Y2 = m.End.Y,
            Stroke = stroke,
            StrokeThickness = TickLineWidth,
        };
        RulerCanvas.Children.Add(diag);

        if (!drawTicks)
        {
            return;
        }

        var w = m.RoundedWidthDip;
        for (var dx = ScreenRulerMetrics.MinorTickInterval; dx < w; dx += ScreenRulerMetrics.MinorTickInterval)
        {
            var len = dx % ScreenRulerMetrics.MajorTickInterval == 0 ? MajorTickLength : MinorTickLength;
            RulerCanvas.Children.Add(new Line
            {
                X1 = m.Left + dx,
                Y1 = m.Top,
                X2 = m.Left + dx,
                Y2 = m.Top + len,
                Stroke = stroke,
                StrokeThickness = TickLineWidth,
            });
        }

        var h = m.RoundedHeightDip;
        for (var dy = ScreenRulerMetrics.MinorTickInterval; dy < h; dy += ScreenRulerMetrics.MinorTickInterval)
        {
            var len = dy % ScreenRulerMetrics.MajorTickInterval == 0 ? MajorTickLength : MinorTickLength;
            RulerCanvas.Children.Add(new Line
            {
                X1 = m.Left,
                Y1 = m.Top + dy,
                X2 = m.Left + len,
                Y2 = m.Top + dy,
                Stroke = stroke,
                StrokeThickness = TickLineWidth,
            });
        }
    }

    private static bool IsShiftDown() =>
        InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift)
            .HasFlag(CoreVirtualKeyStates.Down);

    private static bool IsCtrlDown() =>
        InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
            .HasFlag(CoreVirtualKeyStates.Down);

    private void OnWindowClosed(object sender, WindowEventArgs args)
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        RulerCanvas.Children.Clear();
        Gone?.Invoke();
    }
}
