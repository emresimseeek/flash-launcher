using System.Globalization;
using Flash.Core;
using Placement = Flash.Core.WindowPlacement;

namespace Flash.Kit.Windowing;

/// <summary>One visible top-level window a layout can take, found the way <see cref="CapturedWindow"/> was.</summary>
/// <param name="Handle">The window handle.</param>
/// <param name="AppId">The app id (AUMID, else the lower-case exe name), as the capture named it.</param>
/// <param name="Frame">Its frame in desktop pixels; for a minimized window, the frame it restores to.</param>
/// <param name="IsMinimized">Whether it is minimized now.</param>
public readonly record struct LayoutWindow(nint Handle, string AppId, WindowRect Frame, bool IsMinimized = false);

/// <summary>The windows and displays a layout restore works on (Win32 in the app, a fake in the tests).</summary>
public interface ILayoutWindowDriver
{
    /// <summary>The displays, enumerated the same way the capture enumerated them.</summary>
    IReadOnlyList<WindowScreen> Screens();

    /// <summary>The visible top-level windows in z-order (front first), Flash's own included.</summary>
    IReadOnlyList<LayoutWindow> Windows();

    /// <summary>Restores <paramref name="handle"/> if it is minimized or maximized, moves it to
    /// <paramref name="frame"/> and returns the frame it ended up with, or null when it could not be moved.</summary>
    WindowRect? Move(nint handle, WindowRect frame);

    /// <summary>Minimizes <paramref name="handle"/> without activating anything.</summary>
    bool Minimize(nint handle);
}

/// <summary>What one restore did.</summary>
/// <param name="Placed">The entries whose window now stands where the layout puts it.</param>
/// <param name="Total">The layout's entries.</param>
/// <param name="Minimized">The other windows minimized on the screens the layout uses.</param>
/// <param name="Launched">The apps started because they were not running.</param>
/// <param name="NotStarted">The apps that could not be started (not installed, or the launch failed).</param>
/// <param name="TimedOut">The started apps whose first window did not appear in time.</param>
public readonly record struct LayoutRestoreResult(int Placed, int Total, int Minimized = 0, int Launched = 0, int NotStarted = 0, int TimedOut = 0)
{
    /// <summary>The status line, worded as on the Mac.</summary>
    public string Message => WindowLayoutRestore.PlacedMessage(Placed, Total);
}

/// <summary>
/// Applies a saved layout to the windows open now, as the Mac's LayoutApplier does: the n-th entry of an
/// app takes that app's n-th window (z-order), the core turns the entry's display slot and fractions into
/// a frame on today's work areas, and a window counts as placed only when it reads back there. Apps that
/// are not running are skipped here; <see cref="WindowLayoutLaunch.ApplyAsync"/> starts them first. Pure apart
/// from the driver, so it runs off the UI thread.
/// </summary>
public static class WindowLayoutRestore
{
    /// <summary>The line when the layout id is unknown.</summary>
    public const string NotFoundText = "Layout not found";

    /// <summary>The line when the displays could not be read.</summary>
    public const string NoScreensText = "Could not read display bounds";

    /// <summary>How far a read-back frame may differ from the target, in pixels per edge, before the move
    /// counts as refused. Windows rounds DIP sizes and some apps snap to a character grid.</summary>
    public const double Tolerance = 2.0;

    /// <summary>"Placed X of Y windows".</summary>
    public static string PlacedMessage(int placed, int total) =>
        string.Create(CultureInfo.InvariantCulture, $"Placed {placed} of {total} window{(total == 1 ? "" : "s")}");

    /// <summary>The layout id an action argument names, or null.</summary>
    public static long? ParseId(string argument) =>
        long.TryParse(argument, NumberStyles.Integer, CultureInfo.InvariantCulture, out var id) && id > 0 ? id : null;

    /// <summary>Restores <paramref name="layout"/>. <paramref name="place"/> is the core's placement for one entry
    /// (it throws <see cref="FlashException"/> for an entry it refuses); <paramref name="ownAppId"/> is Flash's
    /// own app id, whose windows are never moved or minimized.</summary>
    public static LayoutRestoreResult Apply(WindowLayout layout, ILayoutWindowDriver driver, Func<WindowRequest, Placement> place, string? ownAppId)
    {
        ArgumentNullException.ThrowIfNull(layout);
        ArgumentNullException.ThrowIfNull(driver);
        ArgumentNullException.ThrowIfNull(place);
        var total = layout.Entries.Count;
        var screens = driver.Screens();
        if (screens.Count == 0 || total == 0)
        {
            return new(0, total);
        }
        var windows = driver.Windows()
            .Where(w => w.AppId.Length > 0 && (ownAppId is null || !string.Equals(w.AppId, ownAppId, StringComparison.OrdinalIgnoreCase)))
            .ToList();
        var byApp = windows
            .GroupBy(w => w.AppId, StringComparer.OrdinalIgnoreCase)
            .ToDictionary(g => g.Key, g => g.ToList(), StringComparer.OrdinalIgnoreCase);
        var consumed = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        var usedScreens = new HashSet<uint>();
        var placedHandles = new HashSet<nint>();
        var placed = 0;
        for (var i = 0; i < total; i++)
        {
            var entry = layout.Entries[i];
            var nth = consumed.GetValueOrDefault(entry.App);
            consumed[entry.App] = nth + 1;
            if (!byApp.TryGetValue(entry.App, out var own) || nth >= own.Count)
            {
                continue;
            }
            var window = own[nth];
            if (PlaceOne(layout.Id, (uint)i, window, screens, driver, place) is { } screen)
            {
                placed++;
                _ = usedScreens.Add(screen);
                _ = placedHandles.Add(window.Handle);
            }
        }
        var minimized = 0;
        if (layout.Others == WindowLayoutOthers.Minimize && usedScreens.Count > 0)
        {
            foreach (var other in windows)
            {
                if (!other.IsMinimized && !placedHandles.Contains(other.Handle)
                    && usedScreens.Contains(ScreenIndex(other.Frame, screens)) && driver.Minimize(other.Handle))
                {
                    minimized++;
                }
            }
        }
        return new(placed, total, minimized);
    }

    /// <summary>The index of the screen <paramref name="frame"/> overlaps most (the core's choose_screen).</summary>
    public static uint ScreenIndex(WindowRect frame, IReadOnlyList<WindowScreen> screens)
    {
        ArgumentNullException.ThrowIfNull(screens);
        var best = 0;
        var bestArea = 0.0;
        for (var i = 0; i < screens.Count; i++)
        {
            var s = screens[i].Frame;
            var w = Math.Min(frame.X + frame.Width, s.X + s.Width) - Math.Max(frame.X, s.X);
            var h = Math.Min(frame.Y + frame.Height, s.Y + s.Height) - Math.Max(frame.Y, s.Y);
            var area = w > 0 && h > 0 ? w * h : 0;
            if (area > bestArea)
            {
                bestArea = area;
                best = i;
            }
        }
        return (uint)best;
    }

    /// <summary>Whether <paramref name="actual"/> is <paramref name="target"/> within <see cref="Tolerance"/>.</summary>
    public static bool Matches(WindowRect target, WindowRect actual) =>
        Math.Abs(target.X - actual.X) <= Tolerance && Math.Abs(target.Y - actual.Y) <= Tolerance
        && Math.Abs(target.Width - actual.Width) <= Tolerance && Math.Abs(target.Height - actual.Height) <= Tolerance;

    private static uint? PlaceOne(long layoutId, uint entry, LayoutWindow window, IReadOnlyList<WindowScreen> screens,
        ILayoutWindowDriver driver, Func<WindowRequest, Placement> place)
    {
        Placement placement;
        try
        {
            placement = place(new WindowRequest(screens, window.Frame, (ulong)window.Handle, "", layoutId, entry));
        }
        catch (FlashException)
        {
            return null;
        }
        // A minimized window is never where the layout puts it, whatever frame it restores to.
        if ((placement.Flags & WindowPlacementFlags.Unchanged) != 0 && !window.IsMinimized)
        {
            return placement.Screen;
        }
        return driver.Move(window.Handle, placement.Frame) is { } actual && Matches(placement.Frame, actual) ? placement.Screen : null;
    }
}
