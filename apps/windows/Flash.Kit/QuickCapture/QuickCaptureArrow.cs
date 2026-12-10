namespace Flash.Kit.QuickCapture;

/// <summary>An arrow's parts: the shaft runs from the start to <see cref="ShaftEnd"/>, the head is the triangle of the tip and the two wings.</summary>
public readonly record struct QuickCaptureArrowParts(CapturePoint ShaftEnd, CapturePoint Tip, CapturePoint LeftWing, CapturePoint RightWing);

/// <summary>The arrow head the Mac draws, so an arrow looks the same on both.</summary>
public static class QuickCaptureArrow
{
    /// <summary>The head never gets shorter than this, so a thin arrow still reads as one.</summary>
    public const double MinHeadLength = 13;

    /// <summary>The head grows with the stroke by this much per unit of width.</summary>
    public const double HeadLengthPerWidth = 4.2;

    /// <summary>The head takes at most this share of a short arrow, so the shaft never vanishes.</summary>
    public const double MaxHeadShare = 0.65;

    /// <summary>The shaft stops this far into the head, so its square end hides under the triangle.</summary>
    public const double ShaftInset = 0.72;

    /// <summary>The angle of each wing off the shaft.</summary>
    public const double WingAngle = Math.PI / 6.5;

    /// <summary>An arrow shorter than this has no direction to draw.</summary>
    public const double MinLength = 0.5;

    /// <summary>The parts of an arrow from <paramref name="start"/> to <paramref name="end"/> stroked <paramref name="width"/> wide, or null when it is too short to point anywhere.</summary>
    public static QuickCaptureArrowParts? Parts(CapturePoint start, CapturePoint end, double width)
    {
        var length = start.DistanceTo(end);
        if (length <= MinLength)
        {
            return null;
        }
        var angle = Math.Atan2(end.Y - start.Y, end.X - start.X);
        var head = Math.Min(Math.Max(MinHeadLength, width * HeadLengthPerWidth), length * MaxHeadShare);
        var shaftEnd = new CapturePoint(end.X - (Math.Cos(angle) * head * ShaftInset), end.Y - (Math.Sin(angle) * head * ShaftInset));
        var left = new CapturePoint(end.X - (head * Math.Cos(angle - WingAngle)), end.Y - (head * Math.Sin(angle - WingAngle)));
        var right = new CapturePoint(end.X - (head * Math.Cos(angle + WingAngle)), end.Y - (head * Math.Sin(angle + WingAngle)));
        return new QuickCaptureArrowParts(shaftEnd, end, left, right);
    }
}
