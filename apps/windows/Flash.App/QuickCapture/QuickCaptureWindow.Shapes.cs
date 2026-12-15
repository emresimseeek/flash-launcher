using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Flash.Design;
using Flash.Kit.QuickCapture;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.System;

namespace Flash.App.QuickCapture;

/// <summary>
/// The annotations: the frame with its committed highlights and redaction boxes, the vector shapes and text
/// over it, the mark being dragged, the scrim outside the selection and the inline text field.
/// </summary>
internal sealed partial class QuickCaptureWindow
{
    // Everything drawn is clipped to the selection, as on the Mac; the export crops to it anyway.
    private readonly RectangleGeometry _marksClip = new();
    private Canvas _marks = null!;
    private Image _marked = null!;
    private WriteableBitmap? _markedBitmap;
    // The committed shapes alone: this layer is what the export renders, so it holds nothing else.
    private Canvas _shapes = null!;
    private Canvas _activeShape = null!;
    private Microsoft.UI.Xaml.Shapes.Path _scrim = null!;
    private CaptureRect? _scrimHole;
    // One brush for the field's text in every state, so the template's focused colours never replace the ink.
    private readonly SolidColorBrush _editorInk = new();
    private TextBox _editor = null!;
    private CapturePoint _editorOrigin;
    private int _shapesRevision = -1;

    private bool IsEditingText => _editor.Visibility == Visibility.Visible;

    /// <summary>The committed shapes rendered premultiplied over transparency at the frame's pixel size, or null when the render failed.</summary>
    public async Task<CaptureImage?> RenderShapesAsync()
    {
        if (_isClosed || !IsShown)
        {
            return null;
        }
        try
        {
            var target = new RenderTargetBitmap();
            await target.RenderAsync(_shapes, _frame.Image.Width, _frame.Image.Height);
            var pixels = (await target.GetPixelsAsync()).ToArray();
            if (target.PixelWidth <= 0 || target.PixelHeight <= 0 || pixels.Length != target.PixelWidth * target.PixelHeight * CaptureImage.BytesPerPixel)
            {
                return null;
            }
            return new CaptureImage(target.PixelWidth, target.PixelHeight, pixels);
        }
        catch (COMException e)
        {
            AppLog.Warn($"quick_capture action=render_shapes_failed hr=0x{e.HResult:X8}");
            return null;
        }
    }

    private void BuildShapeLayers()
    {
        _marks = new Canvas { IsHitTestVisible = false, Clip = _marksClip };
        _marked = new Image { Stretch = Stretch.Fill, Visibility = Visibility.Collapsed };
        _shapes = new Canvas();
        _activeShape = new Canvas();
        _marks.Children.Add(_marked);
        _marks.Children.Add(_shapes);
        _marks.Children.Add(_activeShape);
        _stage.Children.Add(_marks);
    }

    // Darkens what is outside the selection, the whole screen before there is one. It is its own element over
    // the frame, never in the shapes layer, so it is not in the export.
    private void BuildScrim()
    {
        _scrim = new Microsoft.UI.Xaml.Shapes.Path
        {
            Fill = _brushes.Black,
            Opacity = FlashTokens.QuickCapture.ScrimOpacity,
            IsHitTestVisible = false,
        };
        _stage.Children.Add(_scrim);
    }

    // Sizes every layer to a newly loaded frame and drops the last capture's marks, shapes and scrim.
    private void ResetLayers(CaptureSize canvas)
    {
        foreach (var layer in new FrameworkElement[] { _marks, _marked, _shapes, _activeShape, _scrim })
        {
            layer.Width = canvas.Width;
            layer.Height = canvas.Height;
        }
        ReleaseMarked();
        _shapes.Children.Clear();
        _activeShape.Children.Clear();
        _shapesRevision = -1;
        _scrim.Data = null;
        _scrimHole = null;
        RenderScrim(null);
    }

    // The marked copy is a second full-screen bitmap; it goes with the capture.
    private void ReleaseMarked()
    {
        _marked.Visibility = Visibility.Collapsed;
        _marked.Source = null;
        _markedBitmap = null;
    }

    // The geometry is built again only when the selection changed; an even-odd fill of the screen and the
    // selection leaves the selection clear.
    private void RenderScrim(CaptureRect? selection)
    {
        var hole = selection is { Width: >= 1, Height: >= 1 } rect ? rect : (CaptureRect?)null;
        if (_scrim.Data is not null && hole == _scrimHole)
        {
            return;
        }
        _scrimHole = hole;
        var canvas = CanvasSize();
        var outline = new GeometryGroup { FillRule = FillRule.EvenOdd };
        outline.Children.Add(new RectangleGeometry { Rect = new Rect(0, 0, canvas.Width, canvas.Height) });
        if (hole is { } cut)
        {
            outline.Children.Add(new RectangleGeometry { Rect = new Rect(cut.X, cut.Y, cut.Width, cut.Height) });
        }
        _scrim.Data = outline;
        _marksClip.Rect = hole is { } clip ? new Rect(clip.X, clip.Y, clip.Width, clip.Height) : default;
    }

    // The frame with the committed highlights and redaction boxes, over the bare frame and clipped like the
    // shapes; with none left it is hidden and the bare frame shows.
    private void ShowMarked(CaptureImage preview)
    {
        if (ReferenceEquals(preview, _frame.Image))
        {
            _marked.Visibility = Visibility.Collapsed;
            return;
        }
        if (_markedBitmap is null)
        {
            _markedBitmap = new WriteableBitmap(preview.Width, preview.Height);
            _marked.Source = _markedBitmap;
        }
        if (preview.Width != _markedBitmap.PixelWidth || preview.Height != _markedBitmap.PixelHeight)
        {
            return;
        }
        preview.Pixels.CopyTo(_markedBitmap.PixelBuffer);
        _markedBitmap.Invalidate();
        _marked.Visibility = Visibility.Visible;
    }

    private void RenderShapes(QuickCaptureSnapshot snapshot)
    {
        if (snapshot.Revision != _shapesRevision)
        {
            _shapesRevision = snapshot.Revision;
            _shapes.Children.Clear();
            foreach (var annotation in snapshot.Annotations)
            {
                AddVisual(_shapes, annotation);
            }
        }
        _activeShape.Children.Clear();
        if (snapshot.Active is { } active)
        {
            AddActiveVisual(active);
        }
    }

    // While dragged, a highlight is a see-through vector stroke and a redaction box a dashed outline, as on the
    // Mac; they become pixels only once committed, so a move never touches the frame.
    private void AddActiveVisual(QuickCaptureAnnotation annotation)
    {
        switch (annotation.Mark)
        {
            case QuickCaptureMark.Marker:
                var width = annotation.Style.Thickness * QuickCapturePixels.MarkerWidthPerThickness;
                var stroke = Stroke(annotation.Points, _brushes.Ink(annotation.Style.Ink), width);
                stroke.Opacity = FlashTokens.QuickCapture.MarkerOpacity;
                _activeShape.Children.Add(stroke);
                break;
            case QuickCaptureMark.Blur:
                var box = annotation.Box;
                var outline = new Rectangle
                {
                    Width = box.Width,
                    Height = box.Height,
                    Stroke = _brushes.Champagne,
                    StrokeThickness = FlashTokens.Launcher.DividerWidth,
                    StrokeDashArray = new DoubleCollection { FlashTokens.Space.Xs, FlashTokens.Space.Xs },
                };
                Canvas.SetLeft(outline, box.X);
                Canvas.SetTop(outline, box.Y);
                _activeShape.Children.Add(outline);
                break;
            default:
                AddVisual(_activeShape, annotation);
                break;
        }
    }

    // Highlights and redaction boxes are pixels in the frame under this layer, so they draw nothing here.
    private void AddVisual(Canvas layer, QuickCaptureAnnotation annotation)
    {
        var ink = _brushes.Ink(annotation.Style.Ink);
        var width = annotation.Style.Thickness;
        switch (annotation.Mark)
        {
            case QuickCaptureMark.Pen:
                layer.Children.Add(Stroke(annotation.Points, ink, width));
                break;
            case QuickCaptureMark.Line:
                layer.Children.Add(Segment(annotation.Points[0], annotation.Points[^1], ink, width));
                break;
            case QuickCaptureMark.Arrow:
                if (QuickCaptureArrow.Parts(annotation.Points[0], annotation.Points[^1], width) is { } arrow)
                {
                    layer.Children.Add(Segment(annotation.Points[0], arrow.ShaftEnd, ink, width));
                    var head = new PointCollection
                    {
                        new Point(arrow.Tip.X, arrow.Tip.Y),
                        new Point(arrow.LeftWing.X, arrow.LeftWing.Y),
                        new Point(arrow.RightWing.X, arrow.RightWing.Y),
                    };
                    layer.Children.Add(new Polygon { Points = head, Fill = ink });
                }
                break;
            case QuickCaptureMark.Rectangle:
                var box = annotation.Box;
                var rectangle = new Rectangle
                {
                    Width = box.Width,
                    Height = box.Height,
                    RadiusX = FlashTokens.Radius.Control,
                    RadiusY = FlashTokens.Radius.Control,
                    Stroke = ink,
                    StrokeThickness = width,
                };
                Canvas.SetLeft(rectangle, box.X);
                Canvas.SetTop(rectangle, box.Y);
                layer.Children.Add(rectangle);
                break;
            case QuickCaptureMark.Text:
                var text = new TextBlock
                {
                    Text = annotation.Text,
                    FontSize = annotation.FontSize,
                    FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Match),
                    Foreground = ink,
                };
                Canvas.SetLeft(text, annotation.Points[0].X);
                Canvas.SetTop(text, annotation.Points[0].Y);
                layer.Children.Add(text);
                break;
            default:
                break;
        }
    }

    private static Polyline Stroke(IReadOnlyList<CapturePoint> path, Brush ink, double width)
    {
        var points = new PointCollection();
        foreach (var p in path)
        {
            points.Add(new Point(p.X, p.Y));
        }
        return Rounded(new Polyline { Points = points }, ink, width);
    }

    private static Line Segment(CapturePoint from, CapturePoint to, Brush ink, double width) =>
        Rounded(new Line { X1 = from.X, Y1 = from.Y, X2 = to.X, Y2 = to.Y }, ink, width);

    private static T Rounded<T>(T shape, Brush ink, double width)
        where T : Shape
    {
        shape.Stroke = ink;
        shape.StrokeThickness = width;
        shape.StrokeStartLineCap = PenLineCap.Round;
        shape.StrokeEndLineCap = PenLineCap.Round;
        shape.StrokeLineJoin = PenLineJoin.Round;
        return shape;
    }

    private void BuildTextEditor()
    {
        _editor = new TextBox
        {
            MinWidth = FlashTokens.Form.LabelWidth,
            Padding = new Thickness(0),
            BorderThickness = new Thickness(0),
            Background = _brushes.HudBg,
            Foreground = _editorInk,
            Visibility = Visibility.Collapsed,
            IsSpellCheckEnabled = false,
        };
        // The default template swaps in its own colours on focus and hover, which turned the ink white and the
        // field light; its lightweight-styling keys are pointed back at the field's own brushes.
        foreach (var key in new[] { "TextControlForegroundFocused", "TextControlForegroundPointerOver" })
        {
            _editor.Resources[key] = _editorInk;
        }
        foreach (var key in new[] { "TextControlBackgroundFocused", "TextControlBackgroundPointerOver" })
        {
            _editor.Resources[key] = _brushes.HudBg;
        }
        _editor.Resources["TextControlBorderThemeThicknessFocused"] = new Thickness(0);
        _editor.KeyDown += OnEditorKeyDown;
        _editor.LostFocus += (_, _) => CommitTextEditor();
        _stage.Children.Add(_editor);
    }

    private void OpenTextEditor(CapturePoint at)
    {
        var model = _session.Model;
        _editorOrigin = at;
        _editor.Text = "";
        _editor.FontSize = QuickCaptureLimits.TextFontSize(model.Thickness);
        _editorInk.Color = _brushes.Ink(model.Ink).Color;
        Canvas.SetLeft(_editor, at.X);
        Canvas.SetTop(_editor, at.Y);
        _editor.Visibility = Visibility.Visible;
        // A collapsed field has no template yet, so a focus call made now is lost; the queued one runs after
        // the field is laid out. The press that opened it is still being handled, which would take focus back.
        _editor.UpdateLayout();
        if (!DispatcherQueue.TryEnqueue(() => _ = IsEditingText && _editor.Focus(FocusState.Programmatic)))
        {
            AppLog.Warn("quick_capture action=editor_focus_not_queued");
        }
    }

    private void CommitTextEditor()
    {
        if (!IsEditingText)
        {
            return;
        }
        // Hidden first: the focus moving away raises LostFocus, which comes back here.
        _editor.Visibility = Visibility.Collapsed;
        _session.CommitText(_editor.Text, _editorOrigin);
        _ = _surface.Focus(FocusState.Programmatic);
    }

    private void CancelTextEditor()
    {
        _editor.Visibility = Visibility.Collapsed;
        _ = _surface.Focus(FocusState.Programmatic);
    }

    private void OnEditorKeyDown(object sender, KeyRoutedEventArgs e)
    {
        switch (e.Key)
        {
            case VirtualKey.Enter:
                e.Handled = true;
                CommitTextEditor();
                break;
            case VirtualKey.Escape:
                e.Handled = true;
                CancelTextEditor();
                break;
            default:
                break;
        }
    }
}
