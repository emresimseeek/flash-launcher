namespace Flash.Kit.Plugins;

/// <summary>
/// The shapes the visual primitives draw, in view coordinates (y grows down, angles in degrees clockwise
/// from the positive x axis), so the views only copy points into their shapes.
/// </summary>
public static class VisualGeometry
{
    /// <summary>Where a gauge's arc starts: lower left.</summary>
    public const double GaugeStartDegrees = 150;

    /// <summary>How far a gauge's arc sweeps, through the top to lower right.</summary>
    public const double GaugeSweepDegrees = 240;

    /// <summary>The coloured pieces a gauge's arc is cut into; there is no conic brush to sweep a ramp.</summary>
    public const int GaugeSegments = 48;

    /// <summary>The pieces of a UV arc's spectrum.</summary>
    public const int ArcSegments = 48;

    /// <summary>A compass's ticks around the dial, one every ten degrees.</summary>
    public const int CompassTicks = 36;

    /// <summary>Every this many ticks is a long one (the cardinal points).</summary>
    public const int CompassMajorStep = 9;

    /// <summary>The points a circle is drawn with: the arc's dot.</summary>
    public const int DotSteps = 16;

    // A point every few degrees keeps an arc smooth at the sizes the cards draw it.
    private const double DegreesPerStep = 5;

    /// <summary>A point at <paramref name="degrees"/> on the circle around (<paramref name="cx"/>, <paramref name="cy"/>).</summary>
    public static (double X, double Y) OnCircle(double cx, double cy, double radius, double degrees)
    {
        var rad = degrees * Math.PI / 180.0;
        return (cx + (Math.Cos(rad) * radius), cy + (Math.Sin(rad) * radius));
    }

    /// <summary>The points of an arc from <paramref name="fromDegrees"/> to <paramref name="toDegrees"/>, both ends included.</summary>
    public static IReadOnlyList<(double X, double Y)> Arc(double cx, double cy, double radius, double fromDegrees, double toDegrees)
    {
        var steps = Math.Max((int)Math.Ceiling(Math.Abs(toDegrees - fromDegrees) / DegreesPerStep), 1);
        var points = new (double, double)[steps + 1];
        for (var i = 0; i <= steps; i++)
        {
            points[i] = OnCircle(cx, cy, radius, fromDegrees + ((toDegrees - fromDegrees) * i / steps));
        }
        return points;
    }

    /// <summary>A closed circle of <paramref name="radius"/>, for a dot drawn as a filled line.</summary>
    public static IReadOnlyList<(double X, double Y)> Circle(double cx, double cy, double radius)
    {
        var points = new (double, double)[DotSteps + 1];
        for (var i = 0; i <= DotSteps; i++)
        {
            points[i] = OnCircle(cx, cy, radius, 360.0 * i / DotSteps);
        }
        return points;
    }

    /// <summary>The view angle of a compass bearing (degrees clockwise from north).</summary>
    public static double FromBearing(double bearing) => bearing - 90;

    /// <summary>The angle of gauge segment <paramref name="index"/>'s start.</summary>
    public static double GaugeSegmentStart(int index) => GaugeStartDegrees + (index * GaugeSweepDegrees / GaugeSegments);

    /// <summary>The segments a gauge at <paramref name="permille"/> lights.</summary>
    public static int GaugeLit(ushort permille) => (int)Math.Round(GaugeSegments * Math.Clamp(permille / 1000.0, 0, 1));

    /// <summary>The angle of a gauge's needle: the core sends it in tenths of a degree from the arc's start.</summary>
    public static double GaugeNeedle(ushort angleDecideg) => GaugeStartDegrees + (angleDecideg / 10.0);

    /// <summary>The angle of UV arc segment <paramref name="index"/>'s start: left (180) over the top to right (360).</summary>
    public static double ArcSegmentStart(int index) => 180 + (index * 180.0 / ArcSegments);

    /// <summary>Where on the UV arc the value at <paramref name="permille"/> sits.</summary>
    public static double ArcValue(ushort permille) => 180 + (180 * Math.Clamp(permille / 1000.0, 0, 1));

    /// <summary>Whether UV arc segment <paramref name="index"/> is at or below the value (lit) or only track.</summary>
    public static bool ArcLit(int index, ushort permille) =>
        (double)index / Math.Max(ArcSegments - 1, 1) <= Math.Clamp(permille / 1000.0, 0, 1);

    /// <summary>
    /// The closed triangle pointing at <paramref name="bearing"/>: its tip <paramref name="tipRadius"/> from
    /// the centre, its base <paramref name="size"/> nearer and as wide.
    /// </summary>
    public static IReadOnlyList<(double X, double Y)> Pointer(double cx, double cy, double tipRadius, double size, double bearing)
    {
        var angle = FromBearing(bearing);
        var tip = OnCircle(cx, cy, tipRadius, angle);
        var (bx, by) = OnCircle(cx, cy, tipRadius - size, angle);
        var (px, py) = OnCircle(0, 0, size / 2, angle + 90);
        return [tip, (bx + px, by + py), (bx - px, by - py), tip];
    }

    /// <summary>
    /// The star weights of a range bar's three parts in permille: empty before the fill, the fill, empty
    /// after. An end before the start fills nothing rather than running backwards.
    /// </summary>
    public static (int Before, int Fill, int After) RangeWeights(ushort startPermille, ushort endPermille)
    {
        var start = Math.Min((int)startPermille, 1000);
        var end = Math.Clamp((int)endPermille, start, 1000);
        return (start, end - start, 1000 - end);
    }

    /// <summary>A telemetry cell's label: the title up to a colon (<c>"Ping: 12 ms"</c> reads <c>Ping</c>).</summary>
    public static string TelemetryLabel(string title)
    {
        var colon = title.IndexOf(':', StringComparison.Ordinal);
        var prefix = colon < 0 ? "" : title[..colon].Trim();
        return prefix.Length > 0 ? prefix : title;
    }

    /// <summary>
    /// A plain row's pill: its first badge's text and tone, else its accessory with the neutral tone; empty
    /// for none.
    /// </summary>
    public static (string Text, uint Tone) Pill(IReadOnlyList<PluginRowBadge>? badges, string accessory) =>
        badges is { Count: > 0 } ? (badges[0].Text, badges[0].Tone) : (accessory, 0);

    /// <summary>A countdown's title: its own label, else its row's title.</summary>
    public static string CountdownTitle(PluginCountdown countdown, string title) =>
        countdown.Label.Length > 0 ? countdown.Label : title;

    /// <summary>The live pill of a countdown, as the Mac app words it.</summary>
    public static string CountdownPill(bool finished) => finished ? "DONE" : "LIVE";
}
