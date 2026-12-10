using System.Globalization;
using System.Text;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Shared layout and DPI constants for Multi-Monitor Display Inspector and Window Teleport.</summary>
public static class DisplayInspectorMetrics
{
    /// <summary>Default HUD window width in effective pixels.</summary>
    public const double HudWidth = 480.0;

    /// <summary>Default HUD window height in effective pixels.</summary>
    public const double HudHeight = 320.0;

    /// <summary>Margin kept inside the monitor work area when docking the HUD.</summary>
    public const double ScreenMargin = 20.0;

    /// <summary>Standard 100% baseline DPI on Windows.</summary>
    public const uint BaselineDpi = 96;
}

/// <summary>Integer screen rectangle (supports negative multi-monitor coordinates).</summary>
public readonly record struct DisplayRect(int X, int Y, int Width, int Height);

/// <summary>Physical monitor orientation.</summary>
public enum DisplayOrientation
{
    /// <summary>Width greater than or equal to height.</summary>
    Landscape,

    /// <summary>Height greater than width.</summary>
    Portrait,
}

/// <summary>Snapshot of one attached display monitor.</summary>
public readonly record struct DisplayInfo(
    int Index,
    string DeviceName,
    string FriendlyName,
    int WidthPx,
    int HeightPx,
    DisplayRect WorkArea,
    DisplayRect Bounds,
    int RefreshHz,
    int DpiScalePercent,
    bool IsPrimary,
    DisplayOrientation Orientation);

/// <summary>Supported launcher actions for Multi-Monitor Display Inspector and Window Teleport.</summary>
public enum DisplayInspectorActionKind
{
    /// <summary>Toggle the Display Inspector HUD window.</summary>
    ToggleHud,

    /// <summary>Teleport the active window to the next attached display.</summary>
    SendToNextDisplay,

    /// <summary>Copy the full multi-monitor technical specification report.</summary>
    CopySpecs,
}

/// <summary>Shared action metadata for Multi-Monitor Display Inspector and Window Teleport.</summary>
public static class DisplayInspectorAction
{
    /// <summary>Display title for toggling Display Inspector HUD.</summary>
    public const string ToggleTitle = "Display Inspector & Teleport";

    private const string ToggleIcon = "flash.display_inspector.toggle";
    private const string NextIcon = "flash.display_inspector.next";
    private const string SpecsIcon = "flash.display_inspector.specs";

    /// <summary>Creates the synthetic actions-panel entries for Display Inspector.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('D', Primary: true, Shift: false, Alt: true),
                Title: ToggleTitle,
                Footer: ToggleTitle,
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Send Active Window to Next Display",
                Footer: "Next Display",
                NamesFrontApp: false,
                Icon: NextIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Copy Display Specs",
                Footer: "Copy Specs",
                NamesFrontApp: false,
                Icon: SpecsIcon),
        };

    /// <summary>Returns the matching action kind when <paramref name="action"/> is a Display Inspector entry.</summary>
    public static DisplayInspectorActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon => DisplayInspectorActionKind.ToggleHud,
            NextIcon => DisplayInspectorActionKind.SendToNextDisplay,
            SpecsIcon => DisplayInspectorActionKind.CopySpecs,
            _ => null,
        };
}

/// <summary>Platform driver seam for enumerating displays and teleporting windows.</summary>
public interface IDisplayInspectorDriver
{
    /// <summary>Enumerates all currently attached monitors.</summary>
    IReadOnlyList<DisplayInfo> EnumerateDisplays();

    /// <summary>Returns the active foreground window handle and bounds, or null if none.</summary>
    (nint Hwnd, DisplayRect Bounds)? GetActiveWindow();

    /// <summary>Moves and resizes <paramref name="hwnd"/> to <paramref name="target"/>.</summary>
    bool MoveWindow(nint hwnd, DisplayRect target);
}

/// <summary>Pure C# multi-monitor inspector, aspect-ratio/DPI calculator, and window teleport planner.</summary>
public sealed class DisplayInspectorModel
{
    /// <summary>Latest sorted snapshot of attached displays.</summary>
    public IReadOnlyList<DisplayInfo> Displays { get; private set; } = Array.Empty<DisplayInfo>();

    /// <summary>Computes a clean GCD-reduced aspect ratio (e.g. <c>"16:9"</c>, <c>"16:10"</c>, <c>"21:9"</c>, <c>"3:2"</c>).</summary>
    public static string ComputeAspectRatio(int width, int height)
    {
        if (width <= 0 || height <= 0)
        {
            return "0:0";
        }
        // Normalize common ultrawide 2560x1080 / 3440x1440 to crisp "21:9".
        var ratio = (double)width / height;
        if (Math.Abs(ratio - (21.0 / 9.0)) < 0.08)
        {
            return "21:9";
        }
        var g = Gcd(width, height);
        var rw = width / g;
        var rh = height / g;
        if (rw == 8 && rh == 5)
        {
            return "16:10";
        }
        return string.Create(CultureInfo.InvariantCulture, $"{rw}:{rh}");
    }

    /// <summary>Converts raw Win32 monitor DPI to a percentage (e.g. <c>96 -> 100</c>, <c>120 -> 125</c>, <c>144 -> 150</c>).</summary>
    public static int ComputeDpiScalePercent(uint dpi)
    {
        var safe = dpi == 0 ? DisplayInspectorMetrics.BaselineDpi : dpi;
        return (int)Math.Round(safe * 100.0 / DisplayInspectorMetrics.BaselineDpi, MidpointRounding.AwayFromZero);
    }

    /// <summary>Sorts displays with Primary first, then left-to-right and top-to-bottom, assigning 1-based indices.</summary>
    public static IReadOnlyList<DisplayInfo> SortDisplays(IEnumerable<DisplayInfo> raw)
    {
        var sorted = raw
            .OrderByDescending(d => d.IsPrimary)
            .ThenBy(d => d.Bounds.X)
            .ThenBy(d => d.Bounds.Y)
            .ThenBy(d => d.DeviceName, StringComparer.OrdinalIgnoreCase)
            .ToList();
        for (var i = 0; i < sorted.Count; i++)
        {
            sorted[i] = sorted[i] with { Index = i + 1 };
        }
        return sorted;
    }

    /// <summary>Formats one display summary line (e.g. <c>"Display 1 (Primary) · 2560x1440 · 16:9 · 144 Hz · 125%"</c>).</summary>
    public static string FormatDisplayLine(DisplayInfo display)
    {
        var primaryTag = display.IsPrimary ? " (Primary)" : string.Empty;
        var aspect = ComputeAspectRatio(display.WidthPx, display.HeightPx);
        var hz = display.RefreshHz > 0
            ? string.Create(CultureInfo.InvariantCulture, $"{display.RefreshHz} Hz")
            : "-- Hz";
        return string.Create(
            CultureInfo.InvariantCulture,
            $"Display {display.Index}{primaryTag} \u00B7 {display.WidthPx}x{display.HeightPx} \u00B7 {aspect} \u00B7 {hz} \u00B7 {display.DpiScalePercent}%");
    }

    /// <summary>Formats a full multi-monitor technical specification report for clipboard copy.</summary>
    public static string FormatTechnicalReport(IReadOnlyList<DisplayInfo> displays)
    {
        var sb = new StringBuilder();
        sb.AppendLine(string.Create(CultureInfo.InvariantCulture, $"Flash Display Inspector Report ({displays.Count} display(s))"));
        foreach (var d in displays)
        {
            sb.AppendLine(FormatDisplayLine(d));
            sb.AppendLine(string.Create(
                CultureInfo.InvariantCulture,
                $"  Device: {d.DeviceName} | Orientation: {d.Orientation} | Bounds: ({d.Bounds.X}, {d.Bounds.Y}, {d.Bounds.Width}x{d.Bounds.Height}) | WorkArea: ({d.WorkArea.X}, {d.WorkArea.Y}, {d.WorkArea.Width}x{d.WorkArea.Height})"));
        }
        return sb.ToString();
    }

    /// <summary>Refreshes <see cref="Displays"/> from <paramref name="driver"/>.</summary>
    public IReadOnlyList<DisplayInfo> Refresh(IDisplayInspectorDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        Displays = SortDisplays(driver.EnumerateDisplays());
        return Displays;
    }

    /// <summary>Finds the 0-based display index containing the center of <paramref name="windowBounds"/>.</summary>
    public static int FindContainingDisplayIndex(IReadOnlyList<DisplayInfo> displays, DisplayRect windowBounds)
    {
        if (displays.Count == 0)
        {
            return -1;
        }
        var cx = windowBounds.X + (windowBounds.Width / 2);
        var cy = windowBounds.Y + (windowBounds.Height / 2);
        for (var i = 0; i < displays.Count; i++)
        {
            var b = displays[i].Bounds;
            if (cx >= b.X && cx < b.X + b.Width && cy >= b.Y && cy < b.Y + b.Height)
            {
                return i;
            }
        }
        return 0;
    }

    /// <summary>
    /// Centers <paramref name="windowBounds"/> inside <paramref name="targetWorkArea"/>,
    /// clamping width/height so it never overflows the target work area and safely handling negative coordinates.
    /// </summary>
    public static DisplayRect ComputeCenteredBounds(DisplayRect windowBounds, DisplayRect targetWorkArea)
    {
        var maxW = Math.Max(100, targetWorkArea.Width);
        var maxH = Math.Max(80, targetWorkArea.Height);
        var w = Math.Clamp(windowBounds.Width > 0 ? windowBounds.Width : maxW / 2, 100, maxW);
        var h = Math.Clamp(windowBounds.Height > 0 ? windowBounds.Height : maxH / 2, 80, maxH);
        var x = targetWorkArea.X + ((targetWorkArea.Width - w) / 2);
        var y = targetWorkArea.Y + ((targetWorkArea.Height - h) / 2);
        x = Math.Clamp(x, targetWorkArea.X, Math.Max(targetWorkArea.X, targetWorkArea.X + targetWorkArea.Width - w));
        y = Math.Clamp(y, targetWorkArea.Y, Math.Max(targetWorkArea.Y, targetWorkArea.Y + targetWorkArea.Height - h));
        return new DisplayRect(x, y, w, h);
    }

    /// <summary>Computes the wrap-around next display and centered target bounds for <paramref name="windowBounds"/>.</summary>
    public static (DisplayInfo TargetDisplay, DisplayRect TargetBounds)? ComputeNextDisplayTarget(
        IReadOnlyList<DisplayInfo> displays,
        DisplayRect windowBounds)
    {
        if (displays.Count == 0)
        {
            return null;
        }
        var current = FindContainingDisplayIndex(displays, windowBounds);
        var nextIdx = (current + 1) % displays.Count;
        var target = displays[nextIdx];
        return (target, ComputeCenteredBounds(windowBounds, target.WorkArea));
    }

    /// <summary>Teleports the active foreground window to the next display in wrap-around order.</summary>
    public string TeleportActiveToNext(IDisplayInspectorDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        var displays = Refresh(driver);
        if (displays.Count == 0)
        {
            return "No displays detected";
        }
        if (driver.GetActiveWindow() is not { } active)
        {
            return "No active window to teleport";
        }
        if (ComputeNextDisplayTarget(displays, active.Bounds) is not { } plan)
        {
            return "No target display available";
        }
        return driver.MoveWindow(active.Hwnd, plan.TargetBounds)
            ? $"Moved window to Display {plan.TargetDisplay.Index}"
            : "Could not move active window";
    }

    /// <summary>Centers the active foreground window on the specified 1-based display index.</summary>
    public string CenterActiveOnDisplay(int displayIndex, IDisplayInspectorDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        var displays = Refresh(driver);
        var target = displays.FirstOrDefault(d => d.Index == displayIndex);
        if (target.Index == 0)
        {
            return $"Display {displayIndex} not found";
        }
        if (driver.GetActiveWindow() is not { } active)
        {
            return "No active window to center";
        }
        var bounds = ComputeCenteredBounds(active.Bounds, target.WorkArea);
        return driver.MoveWindow(active.Hwnd, bounds)
            ? $"Centered window on Display {target.Index}"
            : "Could not move active window";
    }

    /// <summary>Computes centered HUD bounds inside <paramref name="workArea"/>.</summary>
    public static DisplayRect HudBounds(DisplayRect workArea, double scale = 1.0)
    {
        var s = double.IsFinite(scale) && scale > 0 ? scale : 1.0;
        var margin = DisplayInspectorMetrics.ScreenMargin * s;
        var w = Math.Min(DisplayInspectorMetrics.HudWidth * s, Math.Max(workArea.Width - margin, 320.0));
        var h = Math.Min(DisplayInspectorMetrics.HudHeight * s, Math.Max(workArea.Height - margin, 220.0));
        var x = workArea.X + ((workArea.Width - w) / 2.0);
        var y = workArea.Y + ((workArea.Height - h) / 2.0);
        return new DisplayRect((int)Math.Round(x), (int)Math.Round(y), (int)Math.Round(w), (int)Math.Round(h));
    }

    private static int Gcd(int a, int b)
    {
        while (b != 0)
        {
            var t = a % b;
            a = b;
            b = t;
        }
        return Math.Max(1, a);
    }
}
