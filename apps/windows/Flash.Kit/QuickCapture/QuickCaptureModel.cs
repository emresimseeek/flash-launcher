namespace Flash.Kit.QuickCapture;

/// <summary>The editor's behaviour limits, the Mac's numbers, each in effective pixels unless named otherwise.</summary>
public static class QuickCaptureLimits
{
    /// <summary>A drag smaller than this either way is a click, not a selection.</summary>
    public const double SelectionMinSize = 8;

    /// <summary>How far from a handle's centre a press still grabs it, wider than the handle so it is easy to hit.</summary>
    public const double HandleHitRadius = 11;

    /// <summary>The stroke a new capture starts with.</summary>
    public const double DefaultThickness = 3.5;

    /// <summary>The thinnest stroke that still reads on a high-DPI screen.</summary>
    public const double MinThickness = 2;

    /// <summary>The thickest stroke before a line hides what it points at.</summary>
    public const double MaxThickness = 14;

    /// <summary>One bracket key or wheel notch of thickness.</summary>
    public const double ThicknessStep = 1.5;

    /// <summary>The oldest annotation drops past this many, so a long session cannot grow without end.</summary>
    public const int MaxAnnotations = 400;

    /// <summary>A freehand stroke stops taking points past this many, bounding one stroke's memory.</summary>
    public const int MaxPointsPerStroke = 4096;

    /// <summary>One arrow key press moves the selection this far.</summary>
    public const double NudgeSmall = 1;

    /// <summary>Shift with an arrow key moves the selection this far.</summary>
    public const double NudgeLarge = 10;

    /// <summary>A shorter line or arrow is an accidental click.</summary>
    public const double MinLineLength = 2;

    /// <summary>A narrower rectangle or blur box is an accidental click.</summary>
    public const double MinBoxSide = 3;

    /// <summary>The text size at the thinnest stroke.</summary>
    public const double TextBaseFontSize = 15;

    /// <summary>How much the text grows per unit of thickness above the thinnest.</summary>
    public const double TextFontPerThickness = 1.6;

    /// <summary>The text size typed at <paramref name="thickness"/>.</summary>
    public static double TextFontSize(double thickness) => TextBaseFontSize + ((thickness - MinThickness) * TextFontPerThickness);
}

/// <summary>What the overlay draws for one state of the editor.</summary>
public sealed record QuickCaptureSnapshot(
    CaptureRect? Selection,
    QuickCaptureTool Tool,
    QuickCaptureStyle Style,
    QuickCaptureFlags Flags,
    IReadOnlyList<QuickCaptureAnnotation> Annotations)
{
    /// <summary>The annotation being drawn, not yet committed.</summary>
    public QuickCaptureAnnotation? Active { get; init; }

    /// <summary>Counts every change to <see cref="Annotations"/>, so a view redraws them only when it moved.</summary>
    public int Revision { get; init; }
}

/// <summary>The editor's on/off states in one value.</summary>
public readonly record struct QuickCaptureFlags(bool CanUndo, bool CanRedo, bool IsColorPickerShown, bool IsInstantCopy, bool IsInstantText = false);

/// <summary>What a capture does once the selection is released.</summary>
public enum QuickCaptureMode
{
    /// <summary>The selection stays for annotating, then copy, save, pin or read the text.</summary>
    Editor,
    /// <summary>Releasing the selection copies the image at once.</summary>
    InstantCopy,
    /// <summary>Releasing the selection reads its text and copies that (Screen OCR).</summary>
    InstantText,
}

/// <summary>
/// The selection and annotation editor's state, without a window: the selection's geometry, the tool, ink
/// and thickness, the annotations with undo and redo. Canvas coordinates are effective pixels from the
/// frozen monitor's top-left, y down.
/// </summary>
public sealed class QuickCaptureModel
{
    private readonly List<QuickCaptureAnnotation> _annotations = [];
    private readonly List<QuickCaptureAnnotation> _redo = [];
    private CapturePoint? _dragOrigin;
    private CapturePoint? _strokeStart;
    private List<CapturePoint>? _strokePoints;
    private int _revision;

    /// <summary>Whether a capture is open.</summary>
    public bool IsActive { get; private set; }

    /// <summary>Whether releasing a selection copies it at once, with no toolbars.</summary>
    public bool IsInstantCopy { get; private set; }

    /// <summary>Whether that instant copy is the selection's text rather than its image.</summary>
    public bool IsInstantText { get; private set; }

    /// <summary>The canvas width.</summary>
    public double CanvasWidth { get; private set; }

    /// <summary>The canvas height.</summary>
    public double CanvasHeight { get; private set; }

    /// <summary>The selection, or null before one is drawn.</summary>
    public CaptureRect? Selection { get; private set; }

    /// <summary>The active tool.</summary>
    public QuickCaptureTool Tool { get; private set; }

    /// <summary>The active ink.</summary>
    public QuickCaptureInk Ink { get; private set; } = QuickCaptureInk.Crimson;

    /// <summary>The active stroke thickness.</summary>
    public double Thickness { get; private set; } = QuickCaptureLimits.DefaultThickness;

    /// <summary>Whether the colour swatches are open.</summary>
    public bool IsColorPickerShown { get; private set; }

    /// <summary>The committed annotations, oldest first.</summary>
    public IReadOnlyList<QuickCaptureAnnotation> Annotations => _annotations;

    /// <summary>The annotation being drawn.</summary>
    public QuickCaptureAnnotation? Active { get; private set; }

    /// <summary>Opens a capture on a canvas of the given size; ink and thickness carry over from the last one.</summary>
    public void Start(double canvasWidth, double canvasHeight, bool isInstantCopy) =>
        Start(canvasWidth, canvasHeight, isInstantCopy ? QuickCaptureMode.InstantCopy : QuickCaptureMode.Editor);

    /// <summary>Opens a capture in <paramref name="mode"/>; both instant modes hide the toolbars.</summary>
    public void Start(double canvasWidth, double canvasHeight, QuickCaptureMode mode)
    {
        IsActive = true;
        IsInstantCopy = mode != QuickCaptureMode.Editor;
        IsInstantText = mode == QuickCaptureMode.InstantText;
        CanvasWidth = canvasWidth;
        CanvasHeight = canvasHeight;
        Tool = QuickCaptureTool.Select;
        ClearWork();
    }

    /// <summary>Closes the capture and drops its selection and annotations.</summary>
    public void Stop()
    {
        IsActive = false;
        IsInstantCopy = false;
        IsInstantText = false;
        ClearWork();
    }

    /// <summary>Starts a new selection drag at <paramref name="point"/>.</summary>
    public void BeginSelection(CapturePoint point)
    {
        var clamped = Clamp(point);
        _dragOrigin = clamped;
        Selection = new CaptureRect(clamped.X, clamped.Y, 0, 0);
        IsColorPickerShown = false;
    }

    /// <summary>Stretches the selection drag to <paramref name="point"/>.</summary>
    public void UpdateSelection(CapturePoint point)
    {
        if (_dragOrigin is { } origin)
        {
            Selection = CaptureRect.Between(origin, Clamp(point));
        }
    }

    /// <summary>Ends the selection drag; one too small to use is dropped.</summary>
    public void EndSelection()
    {
        _dragOrigin = null;
        if (Selection is not { } rect)
        {
            return;
        }
        Selection = rect.Width < QuickCaptureLimits.SelectionMinSize || rect.Height < QuickCaptureLimits.SelectionMinSize
            ? null
            : ClampRect(rect);
    }

    /// <summary>Selects the whole canvas.</summary>
    public void SelectFullScreen()
    {
        if (CanvasWidth <= 0 || CanvasHeight <= 0)
        {
            return;
        }
        Selection = new CaptureRect(0, 0, CanvasWidth, CanvasHeight);
        IsColorPickerShown = false;
    }

    /// <summary>Moves the selection by <paramref name="dx"/>, <paramref name="dy"/>, kept inside the canvas.</summary>
    public void MoveSelection(double dx, double dy)
    {
        if (Selection is not { } rect)
        {
            return;
        }
        var x = Math.Clamp(rect.X + dx, 0, Math.Max(0, CanvasWidth - rect.Width));
        var y = Math.Clamp(rect.Y + dy, 0, Math.Max(0, CanvasHeight - rect.Height));
        Selection = rect with { X = x, Y = y };
    }

    /// <summary>Drags <paramref name="handle"/> to <paramref name="point"/>; the opposite edges stay and the selection keeps its minimum size.</summary>
    public void ResizeSelection(QuickCaptureHandle handle, CapturePoint point)
    {
        if (Selection is not { } rect)
        {
            return;
        }
        var p = Clamp(point);
        const double min = QuickCaptureLimits.SelectionMinSize;
        var left = rect.X;
        var top = rect.Y;
        var right = rect.Right;
        var bottom = rect.Bottom;
        if (handle is QuickCaptureHandle.TopLeft or QuickCaptureHandle.Left or QuickCaptureHandle.BottomLeft)
        {
            left = Math.Min(p.X, right - min);
        }
        if (handle is QuickCaptureHandle.TopRight or QuickCaptureHandle.Right or QuickCaptureHandle.BottomRight)
        {
            right = Math.Max(p.X, left + min);
        }
        if (handle is QuickCaptureHandle.TopLeft or QuickCaptureHandle.Top or QuickCaptureHandle.TopRight)
        {
            top = Math.Min(p.Y, bottom - min);
        }
        if (handle is QuickCaptureHandle.BottomLeft or QuickCaptureHandle.Bottom or QuickCaptureHandle.BottomRight)
        {
            bottom = Math.Max(p.Y, top + min);
        }
        Selection = ClampRect(new CaptureRect(left, top, right - left, bottom - top));
    }

    /// <summary>The handle within reach of <paramref name="point"/>, or null.</summary>
    public QuickCaptureHandle? HitHandle(CapturePoint point)
    {
        if (Selection is not { } rect)
        {
            return null;
        }
        foreach (var handle in Enum.GetValues<QuickCaptureHandle>())
        {
            if (HandlePosition(handle, rect).DistanceTo(point) <= QuickCaptureLimits.HandleHitRadius)
            {
                return handle;
            }
        }
        return null;
    }

    /// <summary>Where <paramref name="handle"/> sits on <paramref name="rect"/>.</summary>
    public static CapturePoint HandlePosition(QuickCaptureHandle handle, CaptureRect rect) => handle switch
    {
        QuickCaptureHandle.TopLeft => new(rect.X, rect.Y),
        QuickCaptureHandle.Top => new(rect.Center.X, rect.Y),
        QuickCaptureHandle.TopRight => new(rect.Right, rect.Y),
        QuickCaptureHandle.Right => new(rect.Right, rect.Center.Y),
        QuickCaptureHandle.BottomRight => new(rect.Right, rect.Bottom),
        QuickCaptureHandle.Bottom => new(rect.Center.X, rect.Bottom),
        QuickCaptureHandle.BottomLeft => new(rect.X, rect.Bottom),
        _ => new(rect.X, rect.Center.Y),
    };

    /// <summary>Picks <paramref name="tool"/>; picking the active drawing tool again goes back to Select.</summary>
    public void SelectTool(QuickCaptureTool tool)
    {
        Tool = Tool == tool && tool != QuickCaptureTool.Select ? QuickCaptureTool.Select : tool;
        IsColorPickerShown = false;
    }

    /// <summary>Picks <paramref name="ink"/> and closes the swatches.</summary>
    public void SelectInk(QuickCaptureInk ink)
    {
        Ink = ink;
        IsColorPickerShown = false;
    }

    /// <summary>Opens or closes the swatches.</summary>
    public void ToggleColorPicker() => IsColorPickerShown = !IsColorPickerShown;

    /// <summary>Changes the thickness by <paramref name="delta"/> within its limits and returns the new value.</summary>
    public double AdjustThickness(double delta)
    {
        Thickness = Math.Clamp(Thickness + delta, QuickCaptureLimits.MinThickness, QuickCaptureLimits.MaxThickness);
        return Thickness;
    }

    /// <summary>Starts drawing with the active tool at <paramref name="point"/>; Select and Text draw nothing here.</summary>
    public void BeginAnnotation(CapturePoint point)
    {
        if (Tool is QuickCaptureTool.Select or QuickCaptureTool.Text)
        {
            return;
        }
        var p = Clamp(point);
        _strokeStart = p;
        IsColorPickerShown = false;
        var mark = Tool switch
        {
            QuickCaptureTool.Pen => QuickCaptureMark.Pen,
            QuickCaptureTool.Marker => QuickCaptureMark.Marker,
            QuickCaptureTool.Line => QuickCaptureMark.Line,
            QuickCaptureTool.Arrow => QuickCaptureMark.Arrow,
            QuickCaptureTool.Rectangle => QuickCaptureMark.Rectangle,
            _ => QuickCaptureMark.Blur,
        };
        _strokePoints = mark is QuickCaptureMark.Pen or QuickCaptureMark.Marker ? [p] : null;
        IReadOnlyList<CapturePoint> points = _strokePoints is null ? new[] { p, p } : _strokePoints.AsReadOnly();
        Active = new QuickCaptureAnnotation(mark, points, new QuickCaptureStyle(Ink, Thickness));
    }

    /// <summary>Extends the drawing to <paramref name="point"/>; <paramref name="isSnapped"/> (Shift) holds a line or arrow to 45° steps.</summary>
    public void ContinueAnnotation(CapturePoint point, bool isSnapped)
    {
        if (Active is not { } active || _strokeStart is not { } start)
        {
            return;
        }
        var end = Clamp(point);
        switch (active.Mark)
        {
            case QuickCaptureMark.Pen or QuickCaptureMark.Marker:
                // The stroke grows in place: copying every point on every move made a long stroke quadratic.
                if (_strokePoints is { Count: < QuickCaptureLimits.MaxPointsPerStroke } stroke)
                {
                    stroke.Add(end);
                }
                break;
            case QuickCaptureMark.Line or QuickCaptureMark.Arrow:
                Active = active with { Points = new[] { start, isSnapped ? Snap45(start, end) : end } };
                break;
            default:
                Active = active with { Points = new[] { start, end } };
                break;
        }
    }

    /// <summary>Commits the drawing, unless it is too small to be anything but a click.</summary>
    public void EndAnnotation()
    {
        var active = Active;
        Active = null;
        _strokeStart = null;
        // A committed stroke keeps its own copy, so nothing can grow it after it is in the undo list.
        if (active is not null && _strokePoints is not null)
        {
            active = active with { Points = _strokePoints.ToArray() };
        }
        _strokePoints = null;
        if (active is not null && IsMeaningful(active))
        {
            Commit(active);
        }
    }

    /// <summary>Adds a text note at <paramref name="origin"/>; blank text adds nothing.</summary>
    public void AddText(string text, CapturePoint origin)
    {
        var trimmed = text.Trim();
        if (trimmed.Length == 0)
        {
            return;
        }
        Commit(new QuickCaptureAnnotation(QuickCaptureMark.Text, new[] { Clamp(origin) }, new QuickCaptureStyle(Ink, Thickness), trimmed));
    }

    /// <summary>Drops the drawing in progress, or else moves the newest annotation to the redo list.</summary>
    public bool Undo()
    {
        if (Active is not null)
        {
            Active = null;
            _strokeStart = null;
            _strokePoints = null;
            return true;
        }
        if (_annotations.Count == 0)
        {
            return false;
        }
        _redo.Add(_annotations[^1]);
        _annotations.RemoveAt(_annotations.Count - 1);
        _revision++;
        return true;
    }

    /// <summary>Brings back the last undone annotation.</summary>
    public bool Redo()
    {
        if (_redo.Count == 0)
        {
            return false;
        }
        _annotations.Add(_redo[^1]);
        _redo.RemoveAt(_redo.Count - 1);
        _revision++;
        return true;
    }

    /// <summary>The state for the overlay.</summary>
    public QuickCaptureSnapshot Snapshot() =>
        new(Selection, Tool, new QuickCaptureStyle(Ink, Thickness),
            new QuickCaptureFlags(_annotations.Count > 0 || Active is not null, _redo.Count > 0, IsColorPickerShown, IsInstantCopy, IsInstantText),
            _annotations.ToArray())
        {
            Active = Active,
            Revision = _revision,
        };

    /// <summary>The point at <paramref name="end"/>'s distance from <paramref name="start"/> on the nearest 45° ray.</summary>
    public static CapturePoint Snap45(CapturePoint start, CapturePoint end)
    {
        var dx = end.X - start.X;
        var dy = end.Y - start.Y;
        var length = Math.Sqrt((dx * dx) + (dy * dy));
        if (length <= 0)
        {
            return end;
        }
        const double step = Math.PI / 4;
        var angle = Math.Round(Math.Atan2(dy, dx) / step) * step;
        return new CapturePoint(start.X + (Math.Cos(angle) * length), start.Y + (Math.Sin(angle) * length));
    }

    private void ClearWork()
    {
        Selection = null;
        _annotations.Clear();
        _redo.Clear();
        Active = null;
        IsColorPickerShown = false;
        _dragOrigin = null;
        _strokeStart = null;
        _strokePoints = null;
        _revision++;
    }

    private void Commit(QuickCaptureAnnotation annotation)
    {
        if (_annotations.Count >= QuickCaptureLimits.MaxAnnotations)
        {
            _annotations.RemoveAt(0);
        }
        _annotations.Add(annotation);
        _redo.Clear();
        _revision++;
    }

    private static bool IsMeaningful(QuickCaptureAnnotation annotation) => annotation.Mark switch
    {
        QuickCaptureMark.Pen or QuickCaptureMark.Marker => annotation.Points.Count > 0,
        QuickCaptureMark.Line or QuickCaptureMark.Arrow => annotation.Points[0].DistanceTo(annotation.Points[^1]) >= QuickCaptureLimits.MinLineLength,
        QuickCaptureMark.Text => annotation.Text.Length > 0,
        _ => annotation.Box.Width >= QuickCaptureLimits.MinBoxSide && annotation.Box.Height >= QuickCaptureLimits.MinBoxSide,
    };

    private CapturePoint Clamp(CapturePoint p) => new(Math.Clamp(p.X, 0, CanvasWidth), Math.Clamp(p.Y, 0, CanvasHeight));

    private CaptureRect ClampRect(CaptureRect r)
    {
        var x0 = Math.Clamp(r.X, 0, CanvasWidth);
        var y0 = Math.Clamp(r.Y, 0, CanvasHeight);
        var x1 = Math.Clamp(r.Right, x0, CanvasWidth);
        var y1 = Math.Clamp(r.Bottom, y0, CanvasHeight);
        return new CaptureRect(x0, y0, x1 - x0, y1 - y0);
    }
}
