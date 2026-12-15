using Flash.Kit.Launcher;

namespace Flash.Kit.QuickCapture;

/// <summary>A point on the capture canvas in effective pixels: origin at the frozen monitor's top-left, y down.</summary>
public readonly record struct CapturePoint(double X, double Y)
{
    /// <summary>The straight-line distance to <paramref name="other"/>.</summary>
    public double DistanceTo(CapturePoint other) => Math.Sqrt(((other.X - X) * (other.X - X)) + ((other.Y - Y) * (other.Y - Y)));
}

/// <summary>A rectangle on the capture canvas in effective pixels, y down.</summary>
public readonly record struct CaptureRect(double X, double Y, double Width, double Height)
{
    /// <summary>The right edge.</summary>
    public double Right => X + Width;

    /// <summary>The bottom edge.</summary>
    public double Bottom => Y + Height;

    /// <summary>The middle point.</summary>
    public CapturePoint Center => new(X + (Width / 2), Y + (Height / 2));

    /// <summary>Whether <paramref name="p"/> lies inside or on the edge.</summary>
    public bool Contains(CapturePoint p) => p.X >= X && p.X <= Right && p.Y >= Y && p.Y <= Bottom;

    /// <summary>The rectangle two drag corners span, whichever way the drag went.</summary>
    public static CaptureRect Between(CapturePoint a, CapturePoint b) =>
        new(Math.Min(a.X, b.X), Math.Min(a.Y, b.Y), Math.Abs(b.X - a.X), Math.Abs(b.Y - a.Y));
}

/// <summary>
/// The monitor a capture froze: its bounds in virtual-screen physical pixels (a monitor left of or above
/// the primary one has a negative origin) and its scale, the monitor's DPI over 96. The canvas the user
/// draws on is that monitor in effective pixels, so one canvas unit is <see cref="Scale"/> image pixels.
/// </summary>
public sealed record QuickCaptureScreen(PixelRect Bounds, double Scale)
{
    /// <summary>The DPI Windows treats as scale 1.</summary>
    public const double DefaultDpi = 96;

    /// <summary>The canvas width in effective pixels.</summary>
    public double CanvasWidth => Bounds.Width / Scale;

    /// <summary>The canvas height in effective pixels.</summary>
    public double CanvasHeight => Bounds.Height / Scale;

    /// <summary>The part of the monitor the taskbar and docked bars leave free, in virtual-screen physical pixels;
    /// empty when it is not known, which counts as the whole monitor.</summary>
    public PixelRect WorkArea { get; init; }

    /// <summary>The work area on the canvas in effective pixels, inside the canvas; the whole canvas when no work
    /// area is known or it does not overlap the monitor.</summary>
    public CaptureRect CanvasWorkArea
    {
        get
        {
            var whole = new CaptureRect(0, 0, CanvasWidth, CanvasHeight);
            if (WorkArea.IsEmpty)
            {
                return whole;
            }
            var left = Math.Max(0, (WorkArea.X - Bounds.X) / Scale);
            var top = Math.Max(0, (WorkArea.Y - Bounds.Y) / Scale);
            var right = Math.Min(CanvasWidth, (WorkArea.Right - Bounds.X) / Scale);
            var bottom = Math.Min(CanvasHeight, (WorkArea.Bottom - Bounds.Y) / Scale);
            return right > left && bottom > top ? new CaptureRect(left, top, right - left, bottom - top) : whole;
        }
    }

    /// <summary>The screen for <paramref name="bounds"/> at <paramref name="dpi"/>; a DPI of 0 (the query failed) reads as 96.</summary>
    public static QuickCaptureScreen ForDpi(PixelRect bounds, uint dpi) => new(bounds, dpi == 0 ? 1 : dpi / DefaultDpi);

    /// <summary>
    /// The image pixels under a canvas rectangle. The origin rounds down and the size rounds to nearest,
    /// as the Mac's crop does, so a selection never loses its first row or column; the result stays
    /// inside the image and is at least one pixel each way.
    /// </summary>
    public PixelRect ToImage(CaptureRect rect)
    {
        var x = Math.Clamp((int)Math.Floor(rect.X * Scale), 0, Math.Max(0, Bounds.Width - 1));
        var y = Math.Clamp((int)Math.Floor(rect.Y * Scale), 0, Math.Max(0, Bounds.Height - 1));
        var width = Math.Clamp((int)Math.Round(rect.Width * Scale), 1, Bounds.Width - x);
        var height = Math.Clamp((int)Math.Round(rect.Height * Scale), 1, Bounds.Height - y);
        return new PixelRect(x, y, width, height);
    }

    /// <summary>
    /// The image pixels a canvas rectangle touches, rounded outward and clipped to <paramref name="within"/>:
    /// a redaction box must cover every pixel it reaches, never leave a half-covered edge readable.
    /// </summary>
    public PixelRect Covering(CaptureRect rect, PixelRect within)
    {
        var left = Math.Max(within.X, (int)Math.Floor(rect.X * Scale));
        var top = Math.Max(within.Y, (int)Math.Floor(rect.Y * Scale));
        var right = Math.Min(within.Right, (int)Math.Ceiling(rect.Right * Scale));
        var bottom = Math.Min(within.Bottom, (int)Math.Ceiling(rect.Bottom * Scale));
        return new PixelRect(left, top, Math.Max(0, right - left), Math.Max(0, bottom - top));
    }
}
