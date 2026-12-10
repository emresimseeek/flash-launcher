using System.Globalization;
using Flash.Kit.Launcher;

namespace Flash.Kit.Support;

/// <summary>A window's frame as stored: where it was in physical pixels, and the scale of the monitor it was on.</summary>
/// <param name="Frame">The outer frame in physical pixels.</param>
/// <param name="Scale">The monitor's scale when the frame was stored (1 for 100%).</param>
public readonly record struct SavedFrame(PixelRect Frame, double Scale);

/// <summary>
/// A window's frame kept across opens, as the Mac's frame autosave name keeps it: the last frame the user left the
/// window at is stored under the window's name, and a stored frame the screens no longer hold is pulled back inside
/// the work area it is shown on. The size is kept in device-independent units through the stored scale, so a frame
/// shown on a monitor of another scale keeps the size the user saw.
/// </summary>
public static class WindowFrameMemory
{
    /// <summary>The store key of the window named <paramref name="name"/>.</summary>
    public static string KeyOf(string name) => "window.frame." + name;

    /// <summary>Stores <paramref name="frame"/>, taken on a monitor of <paramref name="scale"/>; an empty frame is not kept.</summary>
    public static void Save(IKeyValueStore store, string name, PixelRect frame, double scale)
    {
        if (frame.Width > 0 && frame.Height > 0 && scale > 0)
        {
            store.Set(KeyOf(name), Format(new SavedFrame(frame, scale)));
        }
    }

    /// <summary>The stored frame of the window named <paramref name="name"/>, or null when none was kept or it is unreadable.</summary>
    public static SavedFrame? Load(IKeyValueStore store, string name) => Parse(store.Get(KeyOf(name)));

    /// <summary>The frame as stored: x, y, width and height in physical pixels, then the scale.</summary>
    public static string Format(SavedFrame saved) => string.Join(
        ',',
        saved.Frame.X.ToString(CultureInfo.InvariantCulture),
        saved.Frame.Y.ToString(CultureInfo.InvariantCulture),
        saved.Frame.Width.ToString(CultureInfo.InvariantCulture),
        saved.Frame.Height.ToString(CultureInfo.InvariantCulture),
        saved.Scale.ToString("0.###", CultureInfo.InvariantCulture));

    /// <summary>A stored frame, or null for anything but four whole numbers with a positive size and a positive scale.</summary>
    public static SavedFrame? Parse(string? value)
    {
        var parts = value?.Split(',');
        if (parts is not { Length: 5 }
            || !double.TryParse(parts[4], NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out var scale)
            || scale <= 0)
        {
            return null;
        }
        var numbers = new int[4];
        for (var i = 0; i < 4; i++)
        {
            if (!int.TryParse(parts[i], NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out numbers[i]))
            {
                return null;
            }
        }
        return numbers[2] > 0 && numbers[3] > 0
            ? new SavedFrame(new PixelRect(numbers[0], numbers[1], numbers[2], numbers[3]), scale)
            : null;
    }

    /// <summary>
    /// Where <paramref name="saved"/> shows on <paramref name="target"/>: its size rescaled from the stored scale to
    /// the target's, never under <paramref name="minimum"/> at the target's scale, and wholly inside its work area.
    /// </summary>
    public static PixelRect Place(SavedFrame saved, MonitorArea target, LogicalSize minimum)
    {
        var ratio = target.Scale / saved.Scale;
        var sized = saved.Frame with
        {
            Width = (int)Math.Round(saved.Frame.Width * ratio),
            Height = (int)Math.Round(saved.Frame.Height * ratio),
        };
        return Fit(
            sized,
            target.WorkArea,
            (int)Math.Round(minimum.Width * target.Scale),
            (int)Math.Round(minimum.Height * target.Scale));
    }

    /// <summary>
    /// <paramref name="frame"/> moved and shrunk to lie wholly inside <paramref name="workArea"/>, never smaller than
    /// the window's minimum unless the work area itself is; a frame that already fits is returned as it is.
    /// </summary>
    public static PixelRect Fit(PixelRect frame, PixelRect workArea, int minWidth, int minHeight)
    {
        var width = Math.Min(Math.Max(frame.Width, minWidth), workArea.Width);
        var height = Math.Min(Math.Max(frame.Height, minHeight), workArea.Height);
        var x = Math.Clamp(frame.X, workArea.X, workArea.X + workArea.Width - width);
        var y = Math.Clamp(frame.Y, workArea.Y, workArea.Y + workArea.Height - height);
        return new PixelRect(x, y, width, height);
    }
}
