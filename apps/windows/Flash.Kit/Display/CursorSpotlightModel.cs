using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Shared limits, colors, and timing constants for Presentation Cursor Spotlight.</summary>
public static class CursorSpotlightMetrics
{
    /// <summary>Minimum spotlight ring radius in pixels.</summary>
    public const int MinRadiusPx = 24;

    /// <summary>Maximum spotlight ring radius in pixels.</summary>
    public const int MaxRadiusPx = 120;

    /// <summary>Default spotlight ring radius in pixels.</summary>
    public const int DefaultRadiusPx = 44;

    /// <summary>Step increment when resizing the spotlight ring.</summary>
    public const int RadiusStepPx = 12;

    /// <summary>Ring stroke width in pixels.</summary>
    public const int RingStrokePx = 4;

    /// <summary>Cursor polling interval (~60 Hz) while active.</summary>
    public const uint TickIntervalMs = 16;

    /// <summary>Layered window alpha opacity for the spotlight ring.</summary>
    public const byte OverlayAlphaByte = 220;

    /// <summary>Reserved Win32 COLORREF (<c>0x00BBGGRR</c>) transparency key for the interior cutout.</summary>
    public const uint ColorKeyRef = 0x00010101u;

    /// <summary>Champagne Ring Win32 COLORREF (RGB 214, 207, 194).</summary>
    public const uint ChampagneColorRef = 0x00C2CFD6u;

    /// <summary>Amber Halo Win32 COLORREF (RGB 245, 166, 35).</summary>
    public const uint AmberColorRef = 0x0023A6F5u;

    /// <summary>Crimson Pointer Win32 COLORREF (RGB 229, 83, 75).</summary>
    public const uint CrimsonColorRef = 0x004B53E5u;
}

/// <summary>Visual ring styles for Presentation Cursor Spotlight.</summary>
public enum CursorSpotlightStyle
{
    /// <summary>Champagne ring highlight.</summary>
    ChampagneRing,

    /// <summary>Amber halo highlight.</summary>
    AmberHalo,

    /// <summary>Crimson pointer highlight.</summary>
    CrimsonPointer,
}

/// <summary>Integer screen rectangle for the spotlight overlay window.</summary>
public readonly record struct CursorSpotlightBounds(int X, int Y, int Width, int Height);

/// <summary>Supported actions for Presentation Cursor Spotlight.</summary>
public enum CursorSpotlightActionKind
{
    /// <summary>Toggle the cursor spotlight on or off.</summary>
    Toggle,

    /// <summary>Cycle to the next spotlight ring style.</summary>
    CycleStyle,

    /// <summary>Increase the spotlight ring radius.</summary>
    IncreaseRadius,

    /// <summary>Decrease the spotlight ring radius.</summary>
    DecreaseRadius,
}

/// <summary>Shared action metadata for Presentation Cursor Spotlight.</summary>
public static class CursorSpotlightAction
{
    /// <summary>Display title for toggling Presentation Cursor Spotlight.</summary>
    public const string ToggleTitle = "Toggle Cursor Spotlight";

    private const string ToggleIcon = "flash.cursor_spotlight.toggle";
    private const string CycleStyleIcon = "flash.cursor_spotlight.style";
    private const string LargerIcon = "flash.cursor_spotlight.larger";
    private const string SmallerIcon = "flash.cursor_spotlight.smaller";

    /// <summary>Creates the synthetic actions-panel entries for Cursor Spotlight.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('H', Primary: true, Shift: false, Alt: true),
                Title: ToggleTitle,
                Footer: ToggleTitle,
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Cursor Spotlight: Next Style",
                Footer: "Next Style",
                NamesFrontApp: false,
                Icon: CycleStyleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Cursor Spotlight: Larger Ring",
                Footer: "Larger Ring",
                NamesFrontApp: false,
                Icon: LargerIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Cursor Spotlight: Smaller Ring",
                Footer: "Smaller Ring",
                NamesFrontApp: false,
                Icon: SmallerIcon),
        };

    /// <summary>Returns the matching action kind when <paramref name="action"/> is a Cursor Spotlight entry.</summary>
    public static CursorSpotlightActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon => CursorSpotlightActionKind.Toggle,
            CycleStyleIcon => CursorSpotlightActionKind.CycleStyle,
            LargerIcon => CursorSpotlightActionKind.IncreaseRadius,
            SmallerIcon => CursorSpotlightActionKind.DecreaseRadius,
            _ => null,
        };
}

/// <summary>Platform seam for rendering and moving the click-through cursor spotlight ring.</summary>
public interface ICursorSpotlightDriver
{
    /// <summary>Creates or updates the topmost click-through ring overlay and activates cursor tracking.</summary>
    bool ShowOrUpdate(CursorSpotlightBounds bounds, uint ringColorRef, int strokePx, byte alphaByte);

    /// <summary>Moves an active overlay window to the specified top-left screen coordinates.</summary>
    bool MoveTo(int x, int y);

    /// <summary>Stops cursor tracking, destroys the overlay window, and releases GDI objects.</summary>
    void DestroyOverlay();
}

/// <summary>Pure C# state machine, style table, and multi-monitor bounds calculator for Cursor Spotlight.</summary>
public sealed class CursorSpotlightModel
{
    /// <summary>True when the spotlight overlay is currently active.</summary>
    public bool IsEnabled { get; private set; }

    /// <summary>Current ring radius clamped to <c>[24, 120]</c> pixels.</summary>
    public int RadiusPx { get; private set; } = CursorSpotlightMetrics.DefaultRadiusPx;

    /// <summary>Current ring visual style.</summary>
    public CursorSpotlightStyle Style { get; private set; } = CursorSpotlightStyle.ChampagneRing;

    /// <summary>Most recently tracked cursor X screen coordinate.</summary>
    public int CursorX { get; private set; }

    /// <summary>Most recently tracked cursor Y screen coordinate.</summary>
    public int CursorY { get; private set; }

    /// <summary>Clamps <paramref name="radiusPx"/> into [<see cref="CursorSpotlightMetrics.MinRadiusPx"/>, <see cref="CursorSpotlightMetrics.MaxRadiusPx"/>].</summary>
    public static int ClampRadius(int radiusPx) =>
        Math.Clamp(radiusPx, CursorSpotlightMetrics.MinRadiusPx, CursorSpotlightMetrics.MaxRadiusPx);

    /// <summary>Returns the Win32 COLORREF (<c>0x00BBGGRR</c>) for <paramref name="style"/>.</summary>
    public static uint ColorRefOf(CursorSpotlightStyle style) =>
        style switch
        {
            CursorSpotlightStyle.AmberHalo => CursorSpotlightMetrics.AmberColorRef,
            CursorSpotlightStyle.CrimsonPointer => CursorSpotlightMetrics.CrimsonColorRef,
            _ => CursorSpotlightMetrics.ChampagneColorRef,
        };

    /// <summary>Returns the concise display label for <paramref name="style"/>.</summary>
    public static string StyleLabelOf(CursorSpotlightStyle style) =>
        style switch
        {
            CursorSpotlightStyle.AmberHalo => "Amber",
            CursorSpotlightStyle.CrimsonPointer => "Crimson",
            _ => "Champagne",
        };

    /// <summary>
    /// Computes the centered overlay rectangle around (<paramref name="cursorX"/>, <paramref name="cursorY"/>),
    /// safely handling negative multi-monitor coordinates and extreme integer bounds.
    /// </summary>
    public static CursorSpotlightBounds ComputeBounds(int cursorX, int cursorY, int radiusPx)
    {
        var r = ClampRadius(radiusPx);
        var diameter = (r * 2) + (CursorSpotlightMetrics.RingStrokePx * 2);
        var half = diameter / 2L;
        var x = Math.Clamp((long)cursorX - half, int.MinValue, (long)int.MaxValue - diameter);
        var y = Math.Clamp((long)cursorY - half, int.MinValue, (long)int.MaxValue - diameter);
        return new CursorSpotlightBounds((int)x, (int)y, diameter, diameter);
    }

    /// <summary>Formats a concise status line (e.g. <c>"Cursor Spotlight · 44px · Champagne"</c> or <c>"Cursor Spotlight · Off"</c>).</summary>
    public string FormatSummary() =>
        IsEnabled
            ? $"Cursor Spotlight \u00B7 {RadiusPx.ToString(CultureInfo.InvariantCulture)}px \u00B7 {StyleLabelOf(Style)}"
            : "Cursor Spotlight \u00B7 Off";

    /// <summary>Toggles the spotlight on or off at (<paramref name="cursorX"/>, <paramref name="cursorY"/>).</summary>
    public bool Toggle(ICursorSpotlightDriver driver, int cursorX, int cursorY)
    {
        ArgumentNullException.ThrowIfNull(driver);
        return IsEnabled ? !Disable(driver) : Enable(driver, cursorX, cursorY);
    }

    /// <summary>Enables the spotlight at (<paramref name="cursorX"/>, <paramref name="cursorY"/>).</summary>
    public bool Enable(ICursorSpotlightDriver driver, int cursorX, int cursorY)
    {
        ArgumentNullException.ThrowIfNull(driver);
        CursorX = cursorX;
        CursorY = cursorY;
        var bounds = ComputeBounds(cursorX, cursorY, RadiusPx);
        if (!driver.ShowOrUpdate(bounds, ColorRefOf(Style), CursorSpotlightMetrics.RingStrokePx, CursorSpotlightMetrics.OverlayAlphaByte))
        {
            IsEnabled = false;
            return false;
        }
        IsEnabled = true;
        return true;
    }

    /// <summary>Disables and destroys the spotlight overlay immediately.</summary>
    public bool Disable(ICursorSpotlightDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        IsEnabled = false;
        driver.DestroyOverlay();
        return true;
    }

    /// <summary>Cycles to the next visual style and enables or refreshes the overlay.</summary>
    public CursorSpotlightStyle CycleStyle(ICursorSpotlightDriver driver, int cursorX, int cursorY)
    {
        ArgumentNullException.ThrowIfNull(driver);
        Style = Style switch
        {
            CursorSpotlightStyle.ChampagneRing => CursorSpotlightStyle.AmberHalo,
            CursorSpotlightStyle.AmberHalo => CursorSpotlightStyle.CrimsonPointer,
            _ => CursorSpotlightStyle.ChampagneRing,
        };
        _ = Enable(driver, cursorX, cursorY);
        return Style;
    }

    /// <summary>Adjusts the spotlight radius by <paramref name="deltaPx"/> and refreshes if active.</summary>
    public int StepRadius(int deltaPx, ICursorSpotlightDriver driver, int cursorX, int cursorY)
    {
        ArgumentNullException.ThrowIfNull(driver);
        RadiusPx = ClampRadius(RadiusPx + deltaPx);
        if (IsEnabled)
        {
            _ = Enable(driver, cursorX, cursorY);
        }
        return RadiusPx;
    }

    /// <summary>Updates the overlay position when the cursor moves while enabled.</summary>
    public bool UpdateCursorPosition(int cursorX, int cursorY, ICursorSpotlightDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (!IsEnabled)
        {
            return false;
        }
        if (cursorX == CursorX && cursorY == CursorY)
        {
            return false;
        }
        CursorX = cursorX;
        CursorY = cursorY;
        var bounds = ComputeBounds(cursorX, cursorY, RadiusPx);
        return driver.MoveTo(bounds.X, bounds.Y);
    }

    /// <summary>Unconditionally destroys the overlay during app shutdown.</summary>
    public void Shutdown(ICursorSpotlightDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        IsEnabled = false;
        driver.DestroyOverlay();
    }
}
