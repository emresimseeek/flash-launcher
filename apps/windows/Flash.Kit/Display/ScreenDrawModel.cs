using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Drawing tools supported by the Live Screen Annotation overlay.</summary>
public enum DrawTool
{
    /// <summary>Freehand pen path.</summary>
    Freehand = 0,

    /// <summary>Straight directional arrow with computed arrowhead wings.</summary>
    Arrow = 1,

    /// <summary>Axis-aligned outline rectangle.</summary>
    Rectangle = 2,

    /// <summary>Wide marker highlight path.</summary>
    Highlight = 3,
}

/// <summary>Studio ink palette for screen annotations.</summary>
public enum DrawInk
{
    /// <summary>Warm champagne ink.</summary>
    Champagne = 0,

    /// <summary>Studio amber ink.</summary>
    Amber = 1,

    /// <summary>Crimson callout ink.</summary>
    Crimson = 2,

    /// <summary>Emerald confirmation ink.</summary>
    Emerald = 3,
}

/// <summary>Integer point in virtual-screen client coordinates.</summary>
/// <param name="X">Horizontal coordinate in pixels.</param>
/// <param name="Y">Vertical coordinate in pixels.</param>
public readonly record struct DrawPoint(int X, int Y);

/// <summary>Integer rectangle in virtual-screen client coordinates.</summary>
/// <param name="X">Left edge in pixels.</param>
/// <param name="Y">Top edge in pixels.</param>
/// <param name="Width">Width in pixels.</param>
/// <param name="Height">Height in pixels.</param>
public readonly record struct DrawRect(int X, int Y, int Width, int Height)
{
    /// <summary>Right edge in pixels.</summary>
    public int Right => X + Width;

    /// <summary>Bottom edge in pixels.</summary>
    public int Bottom => Y + Height;

    /// <summary>Returns true when (<paramref name="px"/>, <paramref name="py"/>) lies inside this rectangle.</summary>
    public bool Contains(int px, int py) => px >= X && px < Right && py >= Y && py < Bottom;
}

/// <summary>Computed arrowhead tip and left/right wing endpoints.</summary>
/// <param name="Tip">Arrow tip point.</param>
/// <param name="LeftWing">Left wing endpoint.</param>
/// <param name="RightWing">Right wing endpoint.</param>
public readonly record struct ArrowHeadPoints(DrawPoint Tip, DrawPoint LeftWing, DrawPoint RightWing);

/// <summary>Single annotation stroke or shape.</summary>
/// <param name="Tool">Tool used to draw this stroke.</param>
/// <param name="Ink">Studio ink color.</param>
/// <param name="ThicknessPx">Stroke thickness in pixels.</param>
/// <param name="Points">Ordered stroke points (2 endpoints for Arrow/Rectangle, up to 2,000 for Freehand/Highlight).</param>
public sealed record DrawStroke(
    DrawTool Tool,
    DrawInk Ink,
    int ThicknessPx,
    IReadOnlyList<DrawPoint> Points)
{
    /// <summary>First point of the stroke.</summary>
    public DrawPoint Start => Points[0];

    /// <summary>Last point of the stroke.</summary>
    public DrawPoint End => Points[^1];
}

/// <summary>Design tokens, limits, and COLORREF values for Live Screen Annotation.</summary>
public static class ScreenDrawMetrics
{
    /// <summary>Minimum stroke thickness in pixels.</summary>
    public const int MinThicknessPx = 2;

    /// <summary>Default stroke thickness in pixels.</summary>
    public const int DefaultThicknessPx = 4;

    /// <summary>Maximum stroke thickness in pixels.</summary>
    public const int MaxThicknessPx = 12;

    /// <summary>Maximum points recorded per freehand/highlight stroke.</summary>
    public const int MaxPointsPerStroke = 2_000;

    /// <summary>Maximum committed shapes retained on canvas.</summary>
    public const int MaxStrokes = 200;

    /// <summary>Overlay layered alpha byte (translucent scrim over desktop).</summary>
    public const byte OverlayAlphaByte = 216;

    /// <summary>Compact top-center toolbar width in pixels.</summary>
    public const int ToolbarWidth = 656;

    /// <summary>Compact top-center toolbar height in pixels.</summary>
    public const int ToolbarHeight = 46;

    /// <summary>Top margin for the floating toolbar in pixels.</summary>
    public const int ToolbarTopMargin = 16;

    /// <summary>Space Black Matte backdrop scrim (COLORREF 0x00120F0E).</summary>
    public const uint BackdropColorRef = 0x00120F0Eu;

    /// <summary>Toolbar surface fill (COLORREF 0x001B1817).</summary>
    public const uint ToolbarBgColorRef = 0x001B1817u;

    /// <summary>Button surface fill (COLORREF 0x00262321).</summary>
    public const uint SurfaceColorRef = 0x00262321u;

    /// <summary>Selected button surface fill (COLORREF 0x003B3531).</summary>
    public const uint ActiveSurfaceColorRef = 0x003B3531u;

    /// <summary>Subtle hairline border (COLORREF 0x00443E3A).</summary>
    public const uint BorderColorRef = 0x00443E3Au;

    /// <summary>Primary off-white text (COLORREF 0x00EAECEEu).</summary>
    public const uint PrimaryColorRef = 0x00EAECEEu;

    /// <summary>Champagne studio ink (COLORREF 0x00E4EFF5).</summary>
    public const uint ChampagneColorRef = 0x00E4EFF5u;

    /// <summary>Amber studio ink (COLORREF 0x0049A8E8).</summary>
    public const uint AmberColorRef = 0x0049A8E8u;

    /// <summary>Crimson studio ink (COLORREF 0x005252E0).</summary>
    public const uint CrimsonColorRef = 0x005252E0u;

    /// <summary>Emerald studio ink (COLORREF 0x0071C256).</summary>
    public const uint EmeraldColorRef = 0x0071C256u;

    /// <summary>Maps a <see cref="DrawInk"/> to its Win32 <c>COLORREF</c> value.</summary>
    public static uint InkColorRef(DrawInk ink) =>
        ink switch
        {
            DrawInk.Champagne => ChampagneColorRef,
            DrawInk.Amber => AmberColorRef,
            DrawInk.Crimson => CrimsonColorRef,
            DrawInk.Emerald => EmeraldColorRef,
            _ => ChampagneColorRef,
        };
}

/// <summary>Actions exposed in the Flash Actions Panel for Live Screen Annotation.</summary>
public enum ScreenDrawActionKind
{
    /// <summary>Toggle the Live Screen Annotation overlay.</summary>
    ToggleOverlay = 0,
}

/// <summary>Row actions and shortcut definitions for Live Screen Annotation.</summary>
public static class ScreenDrawAction
{
    private const string ToggleIcon = "flash.screen_draw.toggle";

    /// <summary>Creates the synthetic actions-panel entry for Live Screen Annotation.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('A', Primary: true, Shift: false, Alt: true),
                Title: "Screen Draw Annotation",
                Footer: "Screen Draw",
                NamesFrontApp: false,
                Icon: ToggleIcon),
        };

    /// <summary>Matches a <see cref="RowAction"/> to its <see cref="ScreenDrawActionKind"/>.</summary>
    public static ScreenDrawActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon => ScreenDrawActionKind.ToggleOverlay,
            _ => null,
        };
}

/// <summary>Platform driver seam implemented by the Win32 screen drawing overlay.</summary>
public interface IScreenDrawDriver
{
    /// <summary>Shows the multi-monitor drawing canvas and top-center toolbar.</summary>
    bool ShowOverlay();

    /// <summary>Requests a repaint of the active drawing overlay.</summary>
    void RefreshOverlay();

    /// <summary>Destroys the drawing overlay window and releases all GDI resources.</summary>
    void HideOverlay();
}

/// <summary>
/// Pure, headless annotation engine for Live Screen Annotation &amp; Quick Drawing Overlay.
/// Manages Freehand, Arrow, Rectangle, and Highlight strokes, 4 studio inks, thickness clamping,
/// stroke/point caps, Undo/Clear, arrowhead geometry, and multi-monitor toolbar placement.
/// </summary>
public sealed class ScreenDrawModel
{
    private readonly List<DrawStroke> _strokes = [];
    private List<DrawPoint>? _activePoints;

    /// <summary>True while the annotation overlay is visible.</summary>
    public bool IsActive { get; private set; }

    /// <summary>Active drawing tool.</summary>
    public DrawTool Tool { get; private set; } = DrawTool.Freehand;

    /// <summary>Active studio ink color.</summary>
    public DrawInk Ink { get; private set; } = DrawInk.Champagne;

    /// <summary>Active stroke thickness in pixels (clamped to <c>2..=12</c>).</summary>
    public int ThicknessPx { get; private set; } = ScreenDrawMetrics.DefaultThicknessPx;

    /// <summary>Committed strokes currently on the canvas.</summary>
    public IReadOnlyList<DrawStroke> Strokes => _strokes;

    /// <summary>Number of committed strokes on the canvas.</summary>
    public int StrokeCount => _strokes.Count;

    /// <summary>In-progress stroke while the user is dragging, or <c>null</c>.</summary>
    public DrawStroke? ActiveStroke =>
        _activePoints is { Count: > 0 } pts
            ? new DrawStroke(Tool, Ink, ThicknessPx, pts)
            : null;

    /// <summary>Clamps stroke thickness to <c>2..=12 px</c>.</summary>
    public static int ClampThickness(int thicknessPx) =>
        Math.Clamp(thicknessPx, ScreenDrawMetrics.MinThicknessPx, ScreenDrawMetrics.MaxThicknessPx);

    /// <summary>Returns the display label for a drawing tool.</summary>
    public static string ToolLabel(DrawTool tool) =>
        tool switch
        {
            DrawTool.Freehand => "Pen",
            DrawTool.Arrow => "Arrow",
            DrawTool.Rectangle => "Box",
            DrawTool.Highlight => "Highlight",
            _ => "Pen",
        };

    /// <summary>Returns the display label for a studio ink color.</summary>
    public static string InkLabel(DrawInk ink) =>
        ink switch
        {
            DrawInk.Champagne => "Champagne",
            DrawInk.Amber => "Amber",
            DrawInk.Crimson => "Crimson",
            DrawInk.Emerald => "Emerald",
            _ => "Champagne",
        };

    /// <summary>
    /// Computes arrowhead left and right wing points from <paramref name="start"/> to <paramref name="end"/>.
    /// </summary>
    public static ArrowHeadPoints ComputeArrowHead(
        DrawPoint start,
        DrawPoint end,
        double wingLength = 16.0,
        double wingAngleRad = 0.45)
    {
        var dx = end.X - start.X;
        var dy = end.Y - start.Y;
        if (dx == 0 && dy == 0)
        {
            return new ArrowHeadPoints(end, end, end);
        }
        var angle = Math.Atan2(dy, dx);
        var len = Math.Max(4.0, wingLength);
        var leftAngle = angle + Math.PI - wingAngleRad;
        var rightAngle = angle + Math.PI + wingAngleRad;

        var left = new DrawPoint(
            end.X + (int)Math.Round(Math.Cos(leftAngle) * len),
            end.Y + (int)Math.Round(Math.Sin(leftAngle) * len));
        var right = new DrawPoint(
            end.X + (int)Math.Round(Math.Cos(rightAngle) * len),
            end.Y + (int)Math.Round(Math.Sin(rightAngle) * len));
        return new ArrowHeadPoints(end, left, right);
    }

    /// <summary>Computes a concise status summary (e.g. <c>"Screen Draw · Arrow · Amber · 4px · 3 strokes"</c>).</summary>
    public string FormatSummary()
    {
        var suffix = _strokes.Count == 1 ? "stroke" : "strokes";
        return $"Screen Draw \u00B7 {ToolLabel(Tool)} \u00B7 {InkLabel(Ink)} \u00B7 {ThicknessPx}px \u00B7 {_strokes.Count} {suffix}";
    }

    /// <summary>Activates the drawing overlay.</summary>
    public bool Activate(IScreenDrawDriver driver)
    {
        if (IsActive)
        {
            return true;
        }
        if (!driver.ShowOverlay())
        {
            return false;
        }
        IsActive = true;
        driver.RefreshOverlay();
        return true;
    }

    /// <summary>Clears all strokes and dismisses the drawing overlay immediately.</summary>
    public void Dismiss(IScreenDrawDriver driver)
    {
        _activePoints = null;
        _strokes.Clear();
        if (!IsActive)
        {
            return;
        }
        IsActive = false;
        driver.HideOverlay();
    }

    /// <summary>Toggles the annotation overlay on or off.</summary>
    public bool Toggle(IScreenDrawDriver driver)
    {
        if (IsActive)
        {
            Dismiss(driver);
            return false;
        }
        return Activate(driver);
    }

    /// <summary>Starts a new stroke at <paramref name="start"/>.</summary>
    public void BeginStroke(DrawPoint start, IScreenDrawDriver driver)
    {
        if (!IsActive)
        {
            return;
        }
        _activePoints = [start];
        driver.RefreshOverlay();
    }

    /// <summary>Extends the active stroke to <paramref name="point"/>, enforcing the 2,000-point cap.</summary>
    public void ExtendStroke(DrawPoint point, IScreenDrawDriver driver)
    {
        if (!IsActive || _activePoints is null || _activePoints.Count == 0)
        {
            return;
        }
        if (Tool is DrawTool.Arrow or DrawTool.Rectangle)
        {
            if (_activePoints.Count == 1)
            {
                _activePoints.Add(point);
            }
            else
            {
                _activePoints[1] = point;
            }
        }
        else if (_activePoints.Count < ScreenDrawMetrics.MaxPointsPerStroke)
        {
            if (_activePoints[^1] != point)
            {
                _activePoints.Add(point);
            }
        }
        driver.RefreshOverlay();
    }

    /// <summary>Commits the active stroke to the canvas, enforcing the 200-shape cap.</summary>
    public void EndStroke(IScreenDrawDriver driver)
    {
        if (!IsActive || _activePoints is null)
        {
            return;
        }
        var points = _activePoints;
        _activePoints = null;
        if (points.Count > 0)
        {
            if (_strokes.Count >= ScreenDrawMetrics.MaxStrokes)
            {
                _strokes.RemoveAt(0);
            }
            _strokes.Add(new DrawStroke(Tool, Ink, ThicknessPx, points.ToArray()));
        }
        driver.RefreshOverlay();
    }

    /// <summary>Removes the most recent committed stroke.</summary>
    public bool Undo(IScreenDrawDriver driver)
    {
        _activePoints = null;
        if (_strokes.Count == 0)
        {
            return false;
        }
        _strokes.RemoveAt(_strokes.Count - 1);
        driver.RefreshOverlay();
        return true;
    }

    /// <summary>Clears all committed and in-progress strokes.</summary>
    public void Clear(IScreenDrawDriver driver)
    {
        _activePoints = null;
        _strokes.Clear();
        driver.RefreshOverlay();
    }

    /// <summary>Selects a specific drawing tool.</summary>
    public void SelectTool(DrawTool tool, IScreenDrawDriver driver)
    {
        Tool = tool;
        driver.RefreshOverlay();
    }

    /// <summary>Cycles to the next drawing tool.</summary>
    public DrawTool CycleTool(IScreenDrawDriver driver)
    {
        Tool = (DrawTool)(((int)Tool + 1) % 4);
        driver.RefreshOverlay();
        return Tool;
    }

    /// <summary>Selects a specific studio ink color.</summary>
    public void SelectInk(DrawInk ink, IScreenDrawDriver driver)
    {
        Ink = ink;
        driver.RefreshOverlay();
    }

    /// <summary>Cycles to the next studio ink color.</summary>
    public DrawInk CycleInk(IScreenDrawDriver driver)
    {
        Ink = (DrawInk)(((int)Ink + 1) % 4);
        driver.RefreshOverlay();
        return Ink;
    }

    /// <summary>Adjusts stroke thickness within <c>2..=12 px</c>.</summary>
    public int AdjustThickness(int delta, IScreenDrawDriver driver)
    {
        ThicknessPx = ClampThickness(ThicknessPx + delta);
        driver.RefreshOverlay();
        return ThicknessPx;
    }

    /// <summary>Forces overlay teardown during application shutdown.</summary>
    public void Shutdown(IScreenDrawDriver driver)
    {
        _activePoints = null;
        _strokes.Clear();
        IsActive = false;
        driver.HideOverlay();
    }

    /// <summary>
    /// Computes top-center toolbar bounds on the primary display in virtual-screen client coordinates.
    /// Safe for negative multi-monitor virtual-screen origins.
    /// </summary>
    public static DrawRect ToolbarBounds(DrawRect virtualScreen, DrawRect primaryScreen)
    {
        var w = Math.Min(ScreenDrawMetrics.ToolbarWidth, Math.Max(320, primaryScreen.Width - 32));
        var h = ScreenDrawMetrics.ToolbarHeight;
        var primaryLocalX = primaryScreen.X - virtualScreen.X;
        var primaryLocalY = primaryScreen.Y - virtualScreen.Y;
        var x = primaryLocalX + ((primaryScreen.Width - w) / 2);
        var y = primaryLocalY + ScreenDrawMetrics.ToolbarTopMargin;
        return new DrawRect(x, y, w, h);
    }
}
