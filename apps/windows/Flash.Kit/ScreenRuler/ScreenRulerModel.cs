using System.Globalization;
using Flash.Core;

namespace Flash.Kit.ScreenRuler;

/// <summary>Shared geometry, tick, and retention constants for Screen Ruler.</summary>
public static class ScreenRulerMetrics
{
    /// <summary>Maximum number of completed measurements retained in memory.</summary>
    public const int MaxMeasurements = 8;

    /// <summary>Default DPI scale factor (@1x).</summary>
    public const double DefaultDpiScale = 1.0;

    /// <summary>Minimum diagonal drag distance in DIPs to record a completed measurement.</summary>
    public const double MinDragDistance = 2.0;

    /// <summary>Spacing in DIPs between minor ruler tick marks.</summary>
    public const int MinorTickInterval = 10;

    /// <summary>Spacing in DIPs between major ruler tick marks.</summary>
    public const int MajorTickInterval = 50;
}

/// <summary>Axis-lock mode applied while Shift is held during a ruler drag.</summary>
public enum ScreenRulerAxisLock
{
    /// <summary>Free 2D measurement.</summary>
    None,

    /// <summary>Locked to horizontal span.</summary>
    Horizontal,

    /// <summary>Locked to vertical span.</summary>
    Vertical,
}

/// <summary>Clipboard output format for a Screen Ruler measurement.</summary>
public enum ScreenRulerCopyFormat
{
    /// <summary>Compact logical dimensions (<c>320×180</c>).</summary>
    CompactDimensions,

    /// <summary>Logical DIP dimensions (<c>320 × 180 dip</c>).</summary>
    DimensionsDip,

    /// <summary>DPI-scaled physical pixel dimensions (<c>640 × 360 px @2x</c>).</summary>
    DimensionsPx,

    /// <summary>CSS size declaration (<c>width: 320px; height: 180px;</c>).</summary>
    Css,

    /// <summary>XAML/C# <c>Size</c> constructor (<c>new Size(320, 180)</c>).</summary>
    XamlSize,
}

/// <summary>Shared identity for the Windows-side Screen Ruler action.</summary>
public static class ScreenRulerAction
{
    /// <summary>Display title in the actions panel.</summary>
    public const string Title = "Screen Ruler";

    private const string SentinelIcon = "flash.screen_ruler";

    /// <summary>Creates the synthetic actions-panel entry for opening Screen Ruler.</summary>
    public static RowAction CreateRowAction() =>
        new(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: new Shortcut('R', Primary: true, Shift: true, Alt: true),
            Title: Title,
            Footer: Title,
            NamesFrontApp: false,
            Icon: SentinelIcon);

    /// <summary>Returns true when <paramref name="action"/> is the synthetic Screen Ruler entry.</summary>
    public static bool IsMatch(RowAction action) =>
        action.Icon == SentinelIcon && action.Title == Title;
}

/// <summary>2D point in logical DIP coordinates.</summary>
public readonly record struct ScreenRulerPoint(double X, double Y);

/// <summary>Immutable snapshot of one measured span between two screen points.</summary>
public sealed record ScreenRulerMeasurement
{
    /// <summary>Unique identifier of this measurement.</summary>
    public Guid Id { get; }

    /// <summary>Starting point in logical DIPs.</summary>
    public ScreenRulerPoint Start { get; }

    /// <summary>Ending point in logical DIPs.</summary>
    public ScreenRulerPoint End { get; }

    /// <summary>Display DPI scale factor (e.g. 1.0, 1.25, 1.5, 2.0).</summary>
    public double DpiScale { get; }

    /// <summary>Axis lock applied while measuring.</summary>
    public ScreenRulerAxisLock AxisLock { get; }

    /// <summary>Creates a measurement between <paramref name="start"/> and <paramref name="end"/>.</summary>
    public ScreenRulerMeasurement(
        ScreenRulerPoint start,
        ScreenRulerPoint end,
        double dpiScale = ScreenRulerMetrics.DefaultDpiScale,
        ScreenRulerAxisLock axisLock = ScreenRulerAxisLock.None,
        Guid? id = null)
    {
        Id = id ?? Guid.NewGuid();
        Start = start;
        End = end;
        DpiScale = double.IsFinite(dpiScale) && dpiScale > 0
            ? dpiScale
            : ScreenRulerMetrics.DefaultDpiScale;
        AxisLock = axisLock;
    }

    /// <summary>Signed horizontal delta in logical DIPs.</summary>
    public double DeltaX => End.X - Start.X;

    /// <summary>Signed vertical delta in logical DIPs.</summary>
    public double DeltaY => End.Y - Start.Y;

    /// <summary>Absolute width in logical DIPs.</summary>
    public double WidthDip => Math.Abs(DeltaX);

    /// <summary>Absolute height in logical DIPs.</summary>
    public double HeightDip => Math.Abs(DeltaY);

    /// <summary>Euclidean diagonal distance in logical DIPs.</summary>
    public double DiagonalDip => Math.Sqrt((WidthDip * WidthDip) + (HeightDip * HeightDip));

    /// <summary>Rounded integer width in logical DIPs.</summary>
    public int RoundedWidthDip => (int)Math.Round(WidthDip, MidpointRounding.AwayFromZero);

    /// <summary>Rounded integer height in logical DIPs.</summary>
    public int RoundedHeightDip => (int)Math.Round(HeightDip, MidpointRounding.AwayFromZero);

    /// <summary>Rounded integer diagonal in logical DIPs.</summary>
    public int RoundedDiagonalDip => (int)Math.Round(DiagonalDip, MidpointRounding.AwayFromZero);

    /// <summary>Physical pixel width scaled by <see cref="DpiScale"/>.</summary>
    public int WidthPx => (int)Math.Round(WidthDip * DpiScale, MidpointRounding.AwayFromZero);

    /// <summary>Physical pixel height scaled by <see cref="DpiScale"/>.</summary>
    public int HeightPx => (int)Math.Round(HeightDip * DpiScale, MidpointRounding.AwayFromZero);

    /// <summary>Physical pixel diagonal scaled by <see cref="DpiScale"/>.</summary>
    public int DiagonalPx => (int)Math.Round(DiagonalDip * DpiScale, MidpointRounding.AwayFromZero);

    /// <summary>Left edge of the axis-aligned bounding box in DIPs.</summary>
    public double Left => Math.Min(Start.X, End.X);

    /// <summary>Top edge of the axis-aligned bounding box in DIPs.</summary>
    public double Top => Math.Min(Start.Y, End.Y);

    /// <summary>Angle from <see cref="Start"/> to <see cref="End"/> in degrees normalized to <c>[0, 360)</c>.</summary>
    public double AngleDegrees
    {
        get
        {
            if (DeltaX == 0 && DeltaY == 0)
            {
                return 0.0;
            }
            var raw = Math.Atan2(DeltaY, DeltaX) * (180.0 / Math.PI);
            var normalized = raw < 0 ? raw + 360.0 : raw;
            var rounded = Math.Round(normalized, 1, MidpointRounding.AwayFromZero);
            return rounded >= 360.0 ? 0.0 : rounded;
        }
    }

    /// <summary>Simplified integer aspect ratio, or null when either edge is zero.</summary>
    public (int Width, int Height)? AspectRatio
    {
        get
        {
            var w = RoundedWidthDip;
            var h = RoundedHeightDip;
            if (w <= 0 || h <= 0)
            {
                return null;
            }
            var divisor = Gcd(w, h);
            return (w / divisor, h / divisor);
        }
    }

    /// <summary>Formatted aspect ratio (e.g. <c>"16:9"</c>), or null when either edge is zero.</summary>
    public string? AspectRatioText =>
        AspectRatio is { } ratio
            ? $"{ratio.Width.ToString(CultureInfo.InvariantCulture)}:{ratio.Height.ToString(CultureInfo.InvariantCulture)}"
            : null;

    /// <summary>Display scale label (e.g. <c>"1x"</c>, <c>"1.25x"</c>, <c>"1.5x"</c>, <c>"2x"</c>).</summary>
    public string ScaleLabel
    {
        get
        {
            var rounded = Math.Round(DpiScale);
            if (Math.Abs(DpiScale - rounded) < 1e-9)
            {
                return $"{((int)rounded).ToString(CultureInfo.InvariantCulture)}x";
            }
            return $"{DpiScale.ToString("0.##", CultureInfo.InvariantCulture)}x";
        }
    }

    /// <summary>Compact dimension string (<c>"320×180"</c>).</summary>
    public string CompactDimensionsText =>
        $"{RoundedWidthDip.ToString(CultureInfo.InvariantCulture)}\u00D7{RoundedHeightDip.ToString(CultureInfo.InvariantCulture)}";

    /// <summary>Logical DIP dimension summary (<c>"320 × 180 dip"</c>).</summary>
    public string DipSummary =>
        $"{RoundedWidthDip.ToString(CultureInfo.InvariantCulture)} \u00D7 {RoundedHeightDip.ToString(CultureInfo.InvariantCulture)} dip";

    /// <summary>Physical pixel dimension summary (<c>"640 × 360 px @2x"</c>).</summary>
    public string PxSummary =>
        $"{WidthPx.ToString(CultureInfo.InvariantCulture)} \u00D7 {HeightPx.ToString(CultureInfo.InvariantCulture)} px @{ScaleLabel}";

    /// <summary>CSS declaration (<c>"width: 320px; height: 180px;"</c>).</summary>
    public string CssSummary =>
        $"width: {RoundedWidthDip.ToString(CultureInfo.InvariantCulture)}px; height: {RoundedHeightDip.ToString(CultureInfo.InvariantCulture)}px;";

    /// <summary>XAML/C# Size initializer (<c>"new Size(320, 180)"</c>).</summary>
    public string XamlSizeSummary =>
        $"new Size({RoundedWidthDip.ToString(CultureInfo.InvariantCulture)}, {RoundedHeightDip.ToString(CultureInfo.InvariantCulture)})";

    /// <summary>Formatted angle label (e.g. <c>"45°"</c> or <c>"29.4°"</c>).</summary>
    public string AngleText
    {
        get
        {
            var angle = AngleDegrees;
            var whole = Math.Round(angle);
            if (Math.Abs(angle - whole) < 1e-9)
            {
                return $"{((int)whole).ToString(CultureInfo.InvariantCulture)}\u00B0";
            }
            return $"{angle.ToString("0.0", CultureInfo.InvariantCulture)}\u00B0";
        }
    }

    /// <summary>Compact HUD detail line combining diagonal, angle, aspect ratio, and axis lock.</summary>
    public string DetailSummary
    {
        get
        {
            var parts = new List<string>(4)
            {
                $"Diag {RoundedDiagonalDip.ToString(CultureInfo.InvariantCulture)} dip",
                AngleText,
            };
            if (AspectRatioText is { } ratio)
            {
                parts.Add(ratio);
            }
            if (AxisLock == ScreenRulerAxisLock.Horizontal)
            {
                parts.Add("H-lock");
            }
            else if (AxisLock == ScreenRulerAxisLock.Vertical)
            {
                parts.Add("V-lock");
            }
            return string.Join(" \u00B7 ", parts);
        }
    }

    /// <summary>Formats this measurement according to <paramref name="format"/>.</summary>
    public string Format(ScreenRulerCopyFormat format) =>
        format switch
        {
            ScreenRulerCopyFormat.CompactDimensions => CompactDimensionsText,
            ScreenRulerCopyFormat.DimensionsDip => DipSummary,
            ScreenRulerCopyFormat.DimensionsPx => PxSummary,
            ScreenRulerCopyFormat.Css => CssSummary,
            ScreenRulerCopyFormat.XamlSize => XamlSizeSummary,
            _ => CompactDimensionsText,
        };

    /// <summary>Greatest common divisor for positive integers.</summary>
    public static int Gcd(int a, int b)
    {
        var x = Math.Abs(a);
        var y = Math.Abs(b);
        while (y != 0)
        {
            var rem = x % y;
            x = y;
            y = rem;
        }
        return Math.Max(x, 1);
    }

    /// <summary>Constrains <paramref name="rawEnd"/> horizontally or vertically relative to <paramref name="start"/> when Shift is held.</summary>
    public static (ScreenRulerPoint Point, ScreenRulerAxisLock Lock) ApplyAxisLock(
        ScreenRulerPoint start,
        ScreenRulerPoint rawEnd,
        bool shiftHeld)
    {
        if (!shiftHeld)
        {
            return (rawEnd, ScreenRulerAxisLock.None);
        }
        var dx = Math.Abs(rawEnd.X - start.X);
        var dy = Math.Abs(rawEnd.Y - start.Y);
        return dx >= dy
            ? (new ScreenRulerPoint(rawEnd.X, start.Y), ScreenRulerAxisLock.Horizontal)
            : (new ScreenRulerPoint(start.X, rawEnd.Y), ScreenRulerAxisLock.Vertical);
    }
}

/// <summary>Pure C# state machine for the interactive Screen Ruler overlay.</summary>
public sealed class ScreenRulerModel
{
    private readonly List<ScreenRulerMeasurement> _saved = [];
    private ScreenRulerPoint? _activeStart;
    private ScreenRulerPoint? _activeRawEnd;

    /// <summary>Creates a Screen Ruler state model with the given DPI scale and retention cap.</summary>
    public ScreenRulerModel(
        double dpiScale = ScreenRulerMetrics.DefaultDpiScale,
        int maxMeasurements = ScreenRulerMetrics.MaxMeasurements)
    {
        DpiScale = double.IsFinite(dpiScale) && dpiScale > 0
            ? dpiScale
            : ScreenRulerMetrics.DefaultDpiScale;
        MaxMeasurements = Math.Max(maxMeasurements, 0);
    }

    /// <summary>Maximum number of completed measurements retained.</summary>
    public int MaxMeasurements { get; }

    /// <summary>Current display DPI scale factor.</summary>
    public double DpiScale { get; set; }

    /// <summary>Last known cursor position in DIPs.</summary>
    public ScreenRulerPoint CursorPoint { get; private set; }

    /// <summary>Whether Shift axis-lock is currently held.</summary>
    public bool IsShiftHeld { get; private set; }

    /// <summary>Whether the user is actively dragging a span.</summary>
    public bool IsDragging { get; private set; }

    /// <summary>Completed measurements in newest-first order (capped at <see cref="MaxMeasurements"/>).</summary>
    public IReadOnlyList<ScreenRulerMeasurement> SavedMeasurements => _saved;

    /// <summary>In-progress measurement while dragging, or null when idle.</summary>
    public ScreenRulerMeasurement? ActiveMeasurement
    {
        get
        {
            if (!IsDragging || _activeStart is not { } start || _activeRawEnd is not { } rawEnd)
            {
                return null;
            }
            var (point, axisLock) = ScreenRulerMeasurement.ApplyAxisLock(start, rawEnd, IsShiftHeld);
            return new ScreenRulerMeasurement(start, point, DpiScale, axisLock);
        }
    }

    /// <summary>Active drag measurement if dragging, otherwise the most recently completed measurement.</summary>
    public ScreenRulerMeasurement? CurrentMeasurement =>
        ActiveMeasurement ?? (_saved.Count > 0 ? _saved[0] : null);

    /// <summary>Updates idle cursor position and Shift state.</summary>
    public void UpdateCursor(ScreenRulerPoint point, bool shiftHeld)
    {
        CursorPoint = point;
        IsShiftHeld = shiftHeld;
    }

    /// <summary>Starts a new measurement drag at <paramref name="point"/>.</summary>
    public void BeginDrag(ScreenRulerPoint point, bool shiftHeld)
    {
        CursorPoint = point;
        IsShiftHeld = shiftHeld;
        IsDragging = true;
        _activeStart = point;
        _activeRawEnd = point;
    }

    /// <summary>Updates the active drag endpoint.</summary>
    public void UpdateDrag(ScreenRulerPoint point, bool shiftHeld)
    {
        CursorPoint = point;
        IsShiftHeld = shiftHeld;
        if (!IsDragging)
        {
            IsDragging = true;
            _activeStart = point;
        }
        _activeRawEnd = point;
    }

    /// <summary>Updates the Shift axis-lock state mid-drag.</summary>
    public void SetShiftHeld(bool shiftHeld) => IsShiftHeld = shiftHeld;

    /// <summary>Completes the current drag and stores the measurement if it exceeds <see cref="ScreenRulerMetrics.MinDragDistance"/>.</summary>
    public ScreenRulerMeasurement? EndDrag(ScreenRulerPoint point, bool shiftHeld)
    {
        CursorPoint = point;
        IsShiftHeld = shiftHeld;
        if (!IsDragging || _activeStart is not { } start)
        {
            IsDragging = false;
            _activeStart = null;
            _activeRawEnd = null;
            return null;
        }

        var (resolved, axisLock) = ScreenRulerMeasurement.ApplyAxisLock(start, point, shiftHeld);
        var measurement = new ScreenRulerMeasurement(start, resolved, DpiScale, axisLock);

        IsDragging = false;
        _activeStart = null;
        _activeRawEnd = null;

        if (measurement.DiagonalDip < ScreenRulerMetrics.MinDragDistance)
        {
            return null;
        }
        if (MaxMeasurements > 0)
        {
            _saved.Insert(0, measurement);
            if (_saved.Count > MaxMeasurements)
            {
                _saved.RemoveRange(MaxMeasurements, _saved.Count - MaxMeasurements);
            }
        }
        return measurement;
    }

    /// <summary>Clears all saved measurements.</summary>
    public void ClearSaved() => _saved.Clear();

    /// <summary>Resets drag state and clears all saved measurements.</summary>
    public void Reset()
    {
        IsDragging = false;
        _activeStart = null;
        _activeRawEnd = null;
        IsShiftHeld = false;
        _saved.Clear();
    }
}
