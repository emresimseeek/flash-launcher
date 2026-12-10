using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Shared grid, geometry, and Space Black Matte Win32 COLORREF constants for Screen Color Loupe.</summary>
public static class ColorLoupeMetrics
{
    /// <summary>Pixel sample grid dimension (9x9 pixels centered on cursor).</summary>
    public const int GridSize = 9;

    /// <summary>Magnification factor for each sampled pixel cell.</summary>
    public const int ZoomFactor = 8;

    /// <summary>Maximum number of picked colors retained in RAM history.</summary>
    public const int MaxHistory = 8;

    /// <summary>Live sampling timer interval (~60 Hz) while active.</summary>
    public const uint TickIntervalMs = 16;

    /// <summary>Floating loupe overlay width in pixels.</summary>
    public const int LoupeWidthPx = 236;

    /// <summary>Floating loupe overlay height in pixels.</summary>
    public const int LoupeHeightPx = 116;

    /// <summary>Offset from the cursor tip so the loupe never obscures the sampled pixel.</summary>
    public const int CursorOffsetPx = 24;

    /// <summary>Space Black Matte window background COLORREF (RGB 11, 11, 11).</summary>
    public const uint BgColorRef = 0x000B0B0Bu;

    /// <summary>Subtle dark border COLORREF (RGB 42, 42, 42).</summary>
    public const uint BorderColorRef = 0x002A2A2Au;

    /// <summary>Champagne primary text and crosshair COLORREF (RGB 214, 207, 194).</summary>
    public const uint PrimaryTextColorRef = 0x00C2CFD6u;

    /// <summary>Muted secondary text COLORREF (RGB 144, 144, 144).</summary>
    public const uint SecondaryTextColorRef = 0x00909090u;
}

/// <summary>24-bit sRGB color value with formatting and Win32 COLORREF conversion helpers.</summary>
public readonly record struct RgbColor(byte R, byte G, byte B)
{
    /// <summary>Converts to a Win32 COLORREF (<c>0x00BBGGRR</c>).</summary>
    public uint ToColorRef() => (uint)(R | (G << 8) | (B << 16));

    /// <summary>Constructs an <see cref="RgbColor"/> from a Win32 COLORREF (<c>0x00BBGGRR</c>).</summary>
    public static RgbColor FromColorRef(uint colorRef) =>
        new((byte)(colorRef & 0xFFu), (byte)((colorRef >> 8) & 0xFFu), (byte)((colorRef >> 16) & 0xFFu));

    /// <summary>Formats as uppercase hexadecimal (<c>#RRGGBB</c>).</summary>
    public string FormatHex() =>
        string.Create(CultureInfo.InvariantCulture, $"#{R:X2}{G:X2}{B:X2}");

    /// <summary>Formats as CSS <c>rgb(r, g, b)</c>.</summary>
    public string FormatRgb() =>
        string.Create(CultureInfo.InvariantCulture, $"rgb({R}, {G}, {B})");

    /// <summary>Formats as CSS <c>hsl(h, s%, l%)</c>.</summary>
    public string FormatHsl()
    {
        var r = R / 255.0;
        var g = G / 255.0;
        var b = B / 255.0;
        var max = Math.Max(r, Math.Max(g, b));
        var min = Math.Min(r, Math.Min(g, b));
        var delta = max - min;
        var l = (max + min) / 2.0;

        double h = 0.0;
        double s = 0.0;
        if (delta > 1e-9)
        {
            s = l > 0.5 ? delta / (2.0 - max - min) : delta / (max + min);
            if (Math.Abs(max - r) < 1e-9)
            {
                h = ((g - b) / delta) + (g < b ? 6.0 : 0.0);
            }
            else if (Math.Abs(max - g) < 1e-9)
            {
                h = ((b - r) / delta) + 2.0;
            }
            else
            {
                h = ((r - g) / delta) + 4.0;
            }
            h *= 60.0;
        }

        var hInt = (int)Math.Round(h, MidpointRounding.AwayFromZero) % 360;
        if (hInt < 0)
        {
            hInt += 360;
        }
        var sInt = (int)Math.Round(s * 100.0, MidpointRounding.AwayFromZero);
        var lInt = (int)Math.Round(l * 100.0, MidpointRounding.AwayFromZero);
        return string.Create(CultureInfo.InvariantCulture, $"hsl({hInt}, {sInt}%, {lInt}%)");
    }

    /// <summary>Formats as a CSS custom property declaration.</summary>
    public string FormatCssVar(string variableName = "flash-color") =>
        $"--{variableName}: {FormatHex()};";
}

/// <summary>Output text format for sampled colors.</summary>
public enum LoupeFormat
{
    /// <summary>Uppercase hex (<c>#RRGGBB</c>).</summary>
    Hex,

    /// <summary>CSS RGB (<c>rgb(r, g, b)</c>).</summary>
    Rgb,

    /// <summary>CSS HSL (<c>hsl(h, s%, l%)</c>).</summary>
    Hsl,
}

/// <summary>WCAG 2.1 contrast conformance grade.</summary>
public enum WcagLevel
{
    /// <summary>Contrast ratio below 3.0:1.</summary>
    Fail,

    /// <summary>Contrast ratio at least 3.0:1 (AA Large text).</summary>
    AaLarge,

    /// <summary>Contrast ratio at least 4.5:1 (AA normal text).</summary>
    Aa,

    /// <summary>Contrast ratio at least 7.0:1 (AAA enhanced).</summary>
    Aaa,
}

/// <summary>Computed WCAG 2.1 contrast ratio and conformance badge.</summary>
public readonly record struct WcagContrastResult(double Ratio, WcagLevel Level)
{
    /// <summary>Short human-readable WCAG conformance badge.</summary>
    public string BadgeText =>
        Level switch
        {
            WcagLevel.Aaa => "AAA",
            WcagLevel.Aa => "AA",
            WcagLevel.AaLarge => "AA Large",
            _ => "Fail",
        };

    /// <summary>Formats as <c>"21.00:1 AAA"</c>.</summary>
    public string FormatLine() =>
        string.Create(CultureInfo.InvariantCulture, $"{Ratio:F2}:1 {BadgeText}");
}

/// <summary>Integer pixel bounds for positioning the floating color loupe.</summary>
public readonly record struct ColorLoupeBounds(int X, int Y, int Width, int Height);

/// <summary>Supported actions for Screen Color Loupe and Contrast Checker.</summary>
public enum ColorLoupeActionKind
{
    /// <summary>Toggle the live color loupe on or off.</summary>
    Toggle,

    /// <summary>Cycle output format between HEX, RGB, and HSL.</summary>
    CycleFormat,

    /// <summary>Swap the pinned foreground and background contrast colors.</summary>
    SwapPinned,
}

/// <summary>Shared action metadata for Screen Color Loupe.</summary>
public static class ColorLoupeAction
{
    /// <summary>Display title for toggling the color loupe.</summary>
    public const string ToggleTitle = "Color Loupe & Contrast";

    private const string ToggleIcon = "flash.color_loupe.toggle";
    private const string FormatIcon = "flash.color_loupe.format";
    private const string SwapIcon = "flash.color_loupe.swap";

    /// <summary>Creates the synthetic actions-panel entries for Color Loupe.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('C', Primary: true, Shift: false, Alt: true),
                Title: ToggleTitle,
                Footer: ToggleTitle,
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Color Loupe: Next Format",
                Footer: "Next Format",
                NamesFrontApp: false,
                Icon: FormatIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Color Loupe: Swap Contrast Pair",
                Footer: "Swap Pair",
                NamesFrontApp: false,
                Icon: SwapIcon),
        };

    /// <summary>Returns the matching action kind when <paramref name="action"/> is a Color Loupe entry.</summary>
    public static ColorLoupeActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon => ColorLoupeActionKind.Toggle,
            FormatIcon => ColorLoupeActionKind.CycleFormat,
            SwapIcon => ColorLoupeActionKind.SwapPinned,
            _ => null,
        };
}

/// <summary>What the loupe's windows report to <see cref="ColorLoupeModel.Handle"/>.</summary>
public enum ColorLoupeInput
{
    /// <summary>The primary mouse button went down anywhere on screen.</summary>
    PrimaryPress,

    /// <summary>The primary mouse button came back up.</summary>
    PrimaryRelease,

    /// <summary>The secondary mouse button went down anywhere on screen.</summary>
    SecondaryPress,

    /// <summary>The secondary mouse button came back up.</summary>
    SecondaryRelease,

    /// <summary>Enter or C.</summary>
    PickKey,

    /// <summary>P.</summary>
    PinKey,

    /// <summary>Tab.</summary>
    FormatKey,

    /// <summary>Esc.</summary>
    CancelKey,

    /// <summary>The mouse capture taken for a press went to another window.</summary>
    CaptureLost,

    /// <summary>A window other than the loupe's own took the activation.</summary>
    Deactivated,
}

/// <summary>What the loupe's window procedure does after <see cref="ColorLoupeModel.Handle"/>.</summary>
public enum ColorLoupeOutcome
{
    /// <summary>Nothing.</summary>
    None,

    /// <summary>Capture the mouse so the release comes back to the loupe, not the app underneath.</summary>
    HoldPointer,

    /// <summary>A colour was picked and the loupe closed; copy <see cref="ColorLoupeResponse.PickedText"/>.</summary>
    Picked,

    /// <summary>The loupe closed without a pick.</summary>
    Cancelled,

    /// <summary>The active colour was pinned for contrast.</summary>
    Pinned,

    /// <summary>The output format moved on.</summary>
    FormatChanged,
}

/// <summary>The model's answer to one loupe input.</summary>
public readonly record struct ColorLoupeResponse(ColorLoupeOutcome Outcome, string? PickedText = null);

/// <summary>Platform seam for driving the live pixel magnifier overlay.</summary>
public interface IColorLoupeDriver
{
    /// <summary>
    /// Shows the loupe overlay and begins live cursor sampling. On false the model calls
    /// <see cref="StopLoupe"/>, which releases whatever the failed start had already created.
    /// </summary>
    bool StartLoupe();

    /// <summary>Requests a redraw after model state changes.</summary>
    void RefreshDisplay();

    /// <summary>Stops live sampling, destroys the loupe window, and releases GDI objects.</summary>
    void StopLoupe();
}

/// <summary>Pure C# color formatter, WCAG 2.1 contrast calculator, history buffer, and loupe state machine.</summary>
public sealed class ColorLoupeModel
{
    private const uint VkTab = 0x09u;
    private const uint VkReturn = 0x0Du;
    private const uint VkEscape = 0x1Bu;
    private const uint VkC = 0x43u;
    private const uint VkP = 0x50u;

    private readonly List<RgbColor> _history = new(ColorLoupeMetrics.MaxHistory);
    private ColorLoupeInput? _heldPress;

    /// <summary>True while the live color loupe is open and sampling.</summary>
    public bool IsActive { get; private set; }

    /// <summary>
    /// True while the loupe follows the cursor. A held press freezes it, so the release picks the pixel
    /// that was under the press even if the hand drifted.
    /// </summary>
    public bool SamplesLive => IsActive && _heldPress is null;

    /// <summary>Current copy/display format.</summary>
    public LoupeFormat Format { get; private set; } = LoupeFormat.Hex;

    /// <summary>Most recently sampled center pixel color.</summary>
    public RgbColor ActiveColor { get; private set; }

    /// <summary>Pinned foreground color for live WCAG contrast comparison, if any.</summary>
    public RgbColor? PinnedForeground { get; private set; }

    /// <summary>Pinned background color for live WCAG contrast comparison, if any.</summary>
    public RgbColor? PinnedBackground { get; private set; }

    /// <summary>RAM-only deduplicated history of the last 8 picked colors (newest first).</summary>
    public IReadOnlyList<RgbColor> History => _history;

    /// <summary>Computes WCAG 2.1 relative luminance (<c>0.0..=1.0</c>) for an sRGB color.</summary>
    public static double RelativeLuminance(RgbColor color)
    {
        static double Linearize(byte channel)
        {
            var s = channel / 255.0;
            return s <= 0.03928 ? s / 12.92 : Math.Pow((s + 0.055) / 1.055, 2.4);
        }

        return (0.2126 * Linearize(color.R))
            + (0.7152 * Linearize(color.G))
            + (0.0722 * Linearize(color.B));
    }

    /// <summary>Computes WCAG 2.1 contrast ratio (<c>1.00..=21.00</c>) between two sRGB colors.</summary>
    public static double ContrastRatio(RgbColor foreground, RgbColor background)
    {
        var l1 = RelativeLuminance(foreground);
        var l2 = RelativeLuminance(background);
        var lighter = Math.Max(l1, l2);
        var darker = Math.Min(l1, l2);
        return (lighter + 0.05) / (darker + 0.05);
    }

    /// <summary>Evaluates WCAG 2.1 conformance (<c>AAA</c>, <c>AA</c>, <c>AA Large</c>, <c>Fail</c>) between two colors.</summary>
    public static WcagContrastResult EvaluateWcag(RgbColor foreground, RgbColor background)
    {
        var ratio = ContrastRatio(foreground, background);
        var level = ratio >= 7.0
            ? WcagLevel.Aaa
            : ratio >= 4.5
                ? WcagLevel.Aa
                : ratio >= 3.0
                    ? WcagLevel.AaLarge
                    : WcagLevel.Fail;
        return new WcagContrastResult(ratio, level);
    }

    /// <summary>Formats <paramref name="color"/> according to <paramref name="format"/>.</summary>
    public static string FormatColor(RgbColor color, LoupeFormat format) =>
        format switch
        {
            LoupeFormat.Rgb => color.FormatRgb(),
            LoupeFormat.Hsl => color.FormatHsl(),
            _ => color.FormatHex(),
        };

    /// <summary>Formats <see cref="ActiveColor"/> using <see cref="Format"/>.</summary>
    public string FormatActiveColor() => FormatColor(ActiveColor, Format);

    /// <summary>
    /// Returns live WCAG contrast between <see cref="PinnedForeground"/> and <see cref="PinnedBackground"/>
    /// (or live <see cref="ActiveColor"/> when only the foreground is pinned).
    /// </summary>
    public WcagContrastResult? CurrentContrast()
    {
        if (PinnedForeground is not { } fg)
        {
            return null;
        }
        var bg = PinnedBackground ?? ActiveColor;
        return EvaluateWcag(fg, bg);
    }

    /// <summary>Formats a concise status summary line.</summary>
    public string FormatSummary()
    {
        var colorText = FormatActiveColor();
        if (CurrentContrast() is { } wcag)
        {
            return $"Color Loupe \u00B7 {colorText} \u00B7 {wcag.FormatLine()}";
        }
        return IsActive
            ? $"Color Loupe \u00B7 {colorText}"
            : $"Color Loupe \u00B7 {colorText} \u00B7 Idle";
    }

    /// <summary>Toggles the live color loupe on or off.</summary>
    public bool Toggle(IColorLoupeDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (IsActive)
        {
            Cancel(driver);
            return false;
        }
        return Start(driver);
    }

    /// <summary>Starts the live color loupe.</summary>
    public bool Start(IColorLoupeDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        _heldPress = null;
        if (!driver.StartLoupe())
        {
            IsActive = false;
            // A start that failed part way (window made, timer refused) must not keep its window or
            // GDI objects until the next toggle.
            driver.StopLoupe();
            return false;
        }
        IsActive = true;
        return true;
    }

    /// <summary>Cancels and closes the live color loupe without recording a pick.</summary>
    public void Cancel(IColorLoupeDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        IsActive = false;
        _heldPress = null;
        driver.StopLoupe();
    }

    /// <summary>Updates the live sampled center pixel color; ignored while a press is held.</summary>
    public void UpdateSample(RgbColor centerColor)
    {
        if (_heldPress is null)
        {
            ActiveColor = centerColor;
        }
    }

    /// <summary>Records <see cref="ActiveColor"/> in history, closes the loupe, and returns its formatted text.</summary>
    public string PickActiveColor(IColorLoupeDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        RecordHistory(ActiveColor);
        IsActive = false;
        _heldPress = null;
        driver.StopLoupe();
        return FormatActiveColor();
    }

    /// <summary>Maps a virtual-key code from the loupe window to its input, or null for keys it ignores.</summary>
    public static ColorLoupeInput? InputForKey(uint virtualKey) =>
        virtualKey switch
        {
            VkReturn or VkC => ColorLoupeInput.PickKey,
            VkP => ColorLoupeInput.PinKey,
            VkTab => ColorLoupeInput.FormatKey,
            VkEscape => ColorLoupeInput.CancelKey,
            _ => null,
        };

    /// <summary>
    /// True when the window taking the activation from the loupe's surface is not one of the loupe's own
    /// windows: the user moved on, so the loupe ends instead of staying on screen without the keyboard.
    /// </summary>
    public static bool IsLostActivation(nint gainingWindow, nint surfaceWindow, nint loupeWindow) =>
        gainingWindow == 0 || (gainingWindow != surfaceWindow && gainingWindow != loupeWindow);

    /// <summary>
    /// Applies one input from the loupe's windows. Every path that ends the loupe is a no-op once it is
    /// closed, because closing it sends capture and activation messages back into the same procedure.
    /// </summary>
    public ColorLoupeResponse Handle(ColorLoupeInput input, IColorLoupeDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (!IsActive)
        {
            return new ColorLoupeResponse(ColorLoupeOutcome.None);
        }
        switch (input)
        {
            case ColorLoupeInput.PrimaryPress:
            case ColorLoupeInput.SecondaryPress:
                if (_heldPress is not null)
                {
                    return new ColorLoupeResponse(ColorLoupeOutcome.None);
                }
                _heldPress = input;
                return new ColorLoupeResponse(ColorLoupeOutcome.HoldPointer);
            case ColorLoupeInput.PrimaryRelease:
                // A release without its press (the click that opened the loupe) is not a pick.
                return _heldPress == ColorLoupeInput.PrimaryPress
                    ? new ColorLoupeResponse(ColorLoupeOutcome.Picked, PickActiveColor(driver))
                    : new ColorLoupeResponse(ColorLoupeOutcome.None);
            case ColorLoupeInput.SecondaryRelease:
                // Cancelling on the release keeps it from reaching the app underneath as a context-menu click.
                if (_heldPress != ColorLoupeInput.SecondaryPress)
                {
                    return new ColorLoupeResponse(ColorLoupeOutcome.None);
                }
                Cancel(driver);
                return new ColorLoupeResponse(ColorLoupeOutcome.Cancelled);
            case ColorLoupeInput.PickKey:
                return new ColorLoupeResponse(ColorLoupeOutcome.Picked, PickActiveColor(driver));
            case ColorLoupeInput.PinKey:
                PinActiveColor(driver);
                return new ColorLoupeResponse(ColorLoupeOutcome.Pinned);
            case ColorLoupeInput.FormatKey:
                _ = CycleFormat(driver);
                return new ColorLoupeResponse(ColorLoupeOutcome.FormatChanged);
            case ColorLoupeInput.CaptureLost:
                // The capture is only held between a press and its release; losing it there means another
                // window took the mouse, and the release will never come back.
                if (_heldPress is null)
                {
                    return new ColorLoupeResponse(ColorLoupeOutcome.None);
                }
                Cancel(driver);
                return new ColorLoupeResponse(ColorLoupeOutcome.Cancelled);
            case ColorLoupeInput.CancelKey:
            case ColorLoupeInput.Deactivated:
                Cancel(driver);
                return new ColorLoupeResponse(ColorLoupeOutcome.Cancelled);
            default:
                return new ColorLoupeResponse(ColorLoupeOutcome.None);
        }
    }

    /// <summary>Pins <see cref="ActiveColor"/> into the foreground/background WCAG comparison pair.</summary>
    public void PinActiveColor(IColorLoupeDriver? driver = null)
    {
        if (PinnedForeground is null)
        {
            PinnedForeground = ActiveColor;
        }
        else if (PinnedBackground is null)
        {
            PinnedBackground = ActiveColor;
        }
        else
        {
            PinnedForeground = PinnedBackground;
            PinnedBackground = ActiveColor;
        }
        driver?.RefreshDisplay();
    }

    /// <summary>Swaps <see cref="PinnedForeground"/> and <see cref="PinnedBackground"/> when at least one is pinned.</summary>
    public void SwapPinned(IColorLoupeDriver? driver = null)
    {
        if (PinnedForeground is null && PinnedBackground is null)
        {
            return;
        }
        (PinnedForeground, PinnedBackground) = (PinnedBackground ?? ActiveColor, PinnedForeground ?? ActiveColor);
        driver?.RefreshDisplay();
    }

    /// <summary>Clears any pinned contrast comparison colors.</summary>
    public void ClearPinned(IColorLoupeDriver? driver = null)
    {
        PinnedForeground = null;
        PinnedBackground = null;
        driver?.RefreshDisplay();
    }

    /// <summary>Cycles output format (<c>Hex -> Rgb -> Hsl -> Hex</c>).</summary>
    public LoupeFormat CycleFormat(IColorLoupeDriver? driver = null)
    {
        Format = Format switch
        {
            LoupeFormat.Hex => LoupeFormat.Rgb,
            LoupeFormat.Rgb => LoupeFormat.Hsl,
            _ => LoupeFormat.Hex,
        };
        driver?.RefreshDisplay();
        return Format;
    }

    /// <summary>Computes non-obscuring loupe bounds anchored near the cursor inside <paramref name="workArea"/>.</summary>
    public static ColorLoupeBounds ComputeLoupeBounds(int cursorX, int cursorY, ColorLoupeBounds workArea)
    {
        var w = ColorLoupeMetrics.LoupeWidthPx;
        var h = ColorLoupeMetrics.LoupeHeightPx;
        var x = cursorX + ColorLoupeMetrics.CursorOffsetPx;
        var y = cursorY + ColorLoupeMetrics.CursorOffsetPx;

        if (x + w > workArea.X + workArea.Width)
        {
            x = cursorX - ColorLoupeMetrics.CursorOffsetPx - w;
        }
        if (y + h > workArea.Y + workArea.Height)
        {
            y = cursorY - ColorLoupeMetrics.CursorOffsetPx - h;
        }

        x = Math.Clamp(x, workArea.X, Math.Max(workArea.X, workArea.X + workArea.Width - w));
        y = Math.Clamp(y, workArea.Y, Math.Max(workArea.Y, workArea.Y + workArea.Height - h));
        return new ColorLoupeBounds(x, y, w, h);
    }

    /// <summary>Unconditionally tears down the loupe during app shutdown.</summary>
    public void Shutdown(IColorLoupeDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        IsActive = false;
        _heldPress = null;
        driver.StopLoupe();
    }

    private void RecordHistory(RgbColor color)
    {
        _history.Remove(color);
        _history.Insert(0, color);
        if (_history.Count > ColorLoupeMetrics.MaxHistory)
        {
            _history.RemoveRange(ColorLoupeMetrics.MaxHistory, _history.Count - ColorLoupeMetrics.MaxHistory);
        }
    }
}
